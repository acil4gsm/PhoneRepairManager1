//! Applies posted supplier-credit assets to later supplier bills atomically.
use serde::Deserialize;
use sqlx::Row;
use tauri::State;
use zeroize::Zeroizing;

use crate::{
    app_error::AppError,
    auth_service,
    finance::{post_journal, JournalLine},
    startup::AppStartupState,
};

fn new_id() -> Result<String, AppError> {
    let mut bytes = [0_u8; 16];
    getrandom::fill(&mut bytes).map_err(|_| AppError::internal())?;
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    Ok(format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
        bytes[8], bytes[9], bytes[10], bytes[11], bytes[12], bytes[13], bytes[14], bytes[15]
    ))
}

#[derive(Debug, Clone, Deserialize)]
pub struct ApplySupplierCreditInput {
    pub operation_uuid: String,
    pub supplier_credit_note_id: String,
    pub supplier_bill_id: String,
    pub amount_base_minor: i64,
}

/// Apply a previously recognized supplier-credit asset to an open bill.
/// Historical payment allocations and the source credit note remain immutable.
#[tauri::command]
pub async fn apply_supplier_credit_to_bill(
    startup: State<'_, AppStartupState>,
    token: String,
    input: ApplySupplierCreditInput,
) -> Result<String, AppError> {
    let token = Zeroizing::new(token);
    if input.operation_uuid.len() < 16
        || input.operation_uuid.len() > 80
        || input.supplier_credit_note_id.len() != 36
        || input.supplier_bill_id.len() != 36
        || input.amount_base_minor <= 0
    {
        return Err(AppError::invalid_input());
    }

    let database = startup.database().ok_or_else(AppError::database_unavailable)?;
    let mut operation = database.acquire_operation().await?;
    let session = auth_service::require_permission(
        operation.connection(),
        &token,
        "supplier_payables.manage",
    )
    .await
    .map_err(AppError::from_auth)?;
    let mut tx = operation.connection().begin().await?;

    if let Some(existing) = sqlx::query(
        "SELECT id,supplier_credit_note_id,supplier_bill_id,amount_base_minor
         FROM supplier_credit_allocations WHERE operation_uuid=?",
    )
    .bind(&input.operation_uuid)
    .fetch_optional(&mut *tx)
    .await?
    {
        let id: String = existing.try_get("id")?;
        let note_id: String = existing.try_get("supplier_credit_note_id")?;
        let bill_id: String = existing.try_get("supplier_bill_id")?;
        let amount: i64 = existing.try_get("amount_base_minor")?;
        if note_id != input.supplier_credit_note_id
            || bill_id != input.supplier_bill_id
            || amount != input.amount_base_minor
        {
            tx.rollback().await?;
            return Err(AppError::invalid_input());
        }
        tx.commit().await?;
        return Ok(id);
    }

    let note = sqlx::query(
        "SELECT supplier_id,status FROM supplier_credit_notes WHERE id=?",
    )
    .bind(&input.supplier_credit_note_id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(AppError::invalid_input)?;
    let supplier_id: String = note.try_get("supplier_id")?;
    let note_status: String = note.try_get("status")?;
    if note_status != "posted" {
        tx.rollback().await?;
        return Err(AppError::invalid_input());
    }

    let bill = sqlx::query(
        "SELECT supplier_id,base_total_minor,status FROM supplier_bills WHERE id=?",
    )
    .bind(&input.supplier_bill_id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(AppError::invalid_input)?;
    let bill_supplier: String = bill.try_get("supplier_id")?;
    let bill_total: i64 = bill.try_get("base_total_minor")?;
    let bill_status: String = bill.try_get("status")?;
    if bill_supplier != supplier_id
        || !matches!(bill_status.as_str(), "issued" | "partially_paid" | "paid")
        || bill_total <= 0
    {
        tx.rollback().await?;
        return Err(AppError::invalid_input());
    }

    // Only the debit posted to account 1300 by this exact source credit note
    // is an available supplier-credit asset. The AP portion is not reusable.
    let source_asset: i64 = sqlx::query_scalar(
        "SELECT COALESCE(SUM(jl.debit_minor-jl.credit_minor),0)
         FROM journal_entries je
         JOIN journal_lines jl ON jl.journal_entry_id=je.id
         JOIN financial_accounts fa ON fa.id=jl.account_id
         WHERE je.source_type='supplier_credit_note'
           AND je.source_id=? AND je.status='posted' AND fa.code='1300'",
    )
    .bind(&input.supplier_credit_note_id)
    .fetch_one(&mut *tx)
    .await?;
    let source_allocated: i64 = sqlx::query_scalar(
        "SELECT COALESCE(SUM(amount_base_minor),0)
         FROM supplier_credit_allocations WHERE supplier_credit_note_id=?",
    )
    .bind(&input.supplier_credit_note_id)
    .fetch_one(&mut *tx)
    .await?;
    let source_available = source_asset
        .checked_sub(source_allocated)
        .ok_or_else(AppError::invalid_input)?;

    let paid: i64 = sqlx::query_scalar(
        "SELECT COALESCE(SUM(amount_base_minor),0)
         FROM supplier_payment_allocations WHERE supplier_bill_id=?",
    )
    .bind(&input.supplier_bill_id)
    .fetch_one(&mut *tx)
    .await?;
    let credited: i64 = sqlx::query_scalar(
        "SELECT COALESCE(SUM(base_total_minor),0)
         FROM supplier_credit_notes
         WHERE supplier_bill_id=? AND status='posted'",
    )
    .bind(&input.supplier_bill_id)
    .fetch_one(&mut *tx)
    .await?;
    let already_applied: i64 = sqlx::query_scalar(
        "SELECT COALESCE(SUM(amount_base_minor),0)
         FROM supplier_credit_allocations WHERE supplier_bill_id=?",
    )
    .bind(&input.supplier_bill_id)
    .fetch_one(&mut *tx)
    .await?;
    let bill_due = bill_total
        .checked_sub(paid)
        .and_then(|value| value.checked_sub(credited))
        .and_then(|value| value.checked_sub(already_applied))
        .ok_or_else(AppError::invalid_input)?;

    if input.amount_base_minor > source_available
        || input.amount_base_minor > bill_due
    {
        tx.rollback().await?;
        return Err(AppError::invalid_input());
    }

    let allocation_id = new_id()?;
    sqlx::query(
        "INSERT INTO supplier_credit_allocations
         (id,operation_uuid,supplier_credit_note_id,supplier_bill_id,amount_base_minor,created_by_user_id)
         VALUES(?,?,?,?,?,?)",
    )
    .bind(&allocation_id)
    .bind(&input.operation_uuid)
    .bind(&input.supplier_credit_note_id)
    .bind(&input.supplier_bill_id)
    .bind(input.amount_base_minor)
    .bind(&session.user.id)
    .execute(&mut *tx)
    .await?;

    post_journal(
        &mut tx,
        &format!("J-SUPPLIER-CREDIT-ALLOC-{allocation_id}"),
        "supplier_credit_allocation",
        &allocation_id,
        "Apply supplier credit to supplier bill",
        &session.user.id,
        &[
            JournalLine {
                code: "2000",
                debit: input.amount_base_minor,
                credit: 0,
                memo: "Settle supplier payable using supplier credit",
            },
            JournalLine {
                code: "1300",
                debit: 0,
                credit: input.amount_base_minor,
                memo: "Consume supplier-credit asset",
            },
        ],
    )
    .await?;

    let remaining_due = bill_due
        .checked_sub(input.amount_base_minor)
        .ok_or_else(AppError::invalid_input)?;
    let next_status = if remaining_due == 0 {
        "paid"
    } else if paid > 0 || credited > 0 || already_applied > 0 || input.amount_base_minor > 0 {
        "partially_paid"
    } else {
        "issued"
    };
    sqlx::query(
        "UPDATE supplier_bills SET status=? WHERE id=? AND status IN ('issued','partially_paid','paid')",
    )
    .bind(next_status)
    .bind(&input.supplier_bill_id)
    .execute(&mut *tx)
    .await?;

    auth_service::insert_audit(
        &mut tx,
        Some(&session.user.id),
        None,
        "supplier_payables.credit.allocate",
        "supplier_credit_allocation",
        Some(&allocation_id),
        "success",
        None,
    )
    .await?;
    tx.commit().await?;
    Ok(allocation_id)
}
