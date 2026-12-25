//! Applies posted supplier-credit assets to later supplier bills atomically.
use serde::Deserialize;
use sqlx::{Connection, Row};
use tauri::State;
use zeroize::Zeroizing;

use crate::{
    app_error::AppError,
    auth_service,
    finance::{JournalLine, post_journal},
    startup::AppStartupState,
};

fn new_id() -> Result<String, AppError> {
    let mut bytes = [0_u8; 16];
    getrandom::fill(&mut bytes).map_err(|_| AppError::internal())?;
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    Ok(format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        bytes[0],
        bytes[1],
        bytes[2],
        bytes[3],
        bytes[4],
        bytes[5],
        bytes[6],
        bytes[7],
        bytes[8],
        bytes[9],
        bytes[10],
        bytes[11],
        bytes[12],
        bytes[13],
        bytes[14],
        bytes[15]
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

    let database = startup
        .database()
        .ok_or_else(AppError::database_unavailable)?;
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

    let note = sqlx::query("SELECT supplier_id,status FROM supplier_credit_notes WHERE id=?")
        .bind(&input.supplier_credit_note_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| AppError::invalid_input())?;
    let supplier_id: String = note.try_get("supplier_id")?;
    let note_status: String = note.try_get("status")?;
    if note_status != "posted" {
        tx.rollback().await?;
        return Err(AppError::invalid_input());
    }

    let bill =
        sqlx::query("SELECT supplier_id,base_total_minor,status FROM supplier_bills WHERE id=?")
            .bind(&input.supplier_bill_id)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or_else(|| AppError::invalid_input())?;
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
        .ok_or_else(|| AppError::invalid_input())?;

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
        .ok_or_else(|| AppError::invalid_input())?;

    if input.amount_base_minor > source_available || input.amount_base_minor > bill_due {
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
        .ok_or_else(|| AppError::invalid_input())?;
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

#[derive(Debug, Clone, serde::Serialize)]
pub struct SupplierCreditBalanceRecord {
    pub id: String,
    pub credit_note_number: String,
    pub source_bill_number: String,
    pub supplier_id: String,
    pub supplier_name: String,
    pub available_base_minor: i64,
}

#[tauri::command]
pub async fn list_supplier_credit_balances(
    startup: State<'_, AppStartupState>,
    token: String,
    limit: i64,
    offset: i64,
) -> Result<Vec<SupplierCreditBalanceRecord>, AppError> {
    let token = Zeroizing::new(token);
    if !(1..=100).contains(&limit) || offset < 0 {
        return Err(AppError::invalid_input());
    }
    let database = startup
        .database()
        .ok_or_else(AppError::database_unavailable)?;
    let mut operation = database.acquire_operation().await?;
    auth_service::require_permission(operation.connection(), &token, "supplier_payables.read")
        .await
        .map_err(AppError::from_auth)?;
    let rows = sqlx::query(
        "SELECT n.id,n.credit_note_number,b.bill_number AS source_bill_number,
                n.supplier_id,s.name AS supplier_name,
                COALESCE(SUM(CASE WHEN fa.code='1300'
                    THEN jl.debit_minor-jl.credit_minor ELSE 0 END),0)
                - COALESCE((SELECT SUM(ca.amount_base_minor)
                            FROM supplier_credit_allocations ca
                            WHERE ca.supplier_credit_note_id=n.id),0)
                    AS available_base_minor
         FROM supplier_credit_notes n
         JOIN supplier_bills b ON b.id=n.supplier_bill_id
         JOIN suppliers s ON s.id=n.supplier_id
         LEFT JOIN journal_entries je
           ON je.source_type='supplier_credit_note'
          AND je.source_id=n.id AND je.status='posted'
         LEFT JOIN journal_lines jl ON jl.journal_entry_id=je.id
         LEFT JOIN financial_accounts fa ON fa.id=jl.account_id
         WHERE n.status='posted'
         GROUP BY n.id
         HAVING available_base_minor>0
         ORDER BY n.posted_at_utc DESC,n.id
         LIMIT ? OFFSET ?",
    )
    .bind(limit)
    .bind(offset)
    .fetch_all(operation.connection())
    .await?;
    rows.into_iter()
        .map(|row| {
            Ok(SupplierCreditBalanceRecord {
                id: row.try_get("id")?,
                credit_note_number: row.try_get("credit_note_number")?,
                source_bill_number: row.try_get("source_bill_number")?,
                supplier_id: row.try_get("supplier_id")?,
                supplier_name: row.try_get("supplier_name")?,
                available_base_minor: row.try_get("available_base_minor")?,
            })
        })
        .collect::<Result<Vec<_>, sqlx::Error>>()
        .map_err(AppError::from)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        commands::bootstrap_super_admin,
        database::DatabaseState,
        supplier_credit_notes::{
            CreateSupplierCreditNoteInput, SupplierCreditNoteLineInput,
            create_supplier_credit_note, post_supplier_credit_note,
        },
    };
    use sqlx::{migrate::Migrator, sqlite::SqlitePoolOptions};
    use tauri::Manager;

    static MIGRATOR: Migrator = sqlx::migrate!("./migrations");

    #[tokio::test]
    async fn applies_only_available_same_supplier_credit_and_is_idempotent() {
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        MIGRATOR.run(&pool).await.unwrap();
        let app = tauri::test::mock_app();
        assert!(app.manage(AppStartupState::ready(DatabaseState::from_test_pool(pool))));
        let startup = app.state::<AppStartupState>();
        let admin = bootstrap_super_admin(
            startup.clone(),
            "supplier-credit-allocation-admin".into(),
            "Supplier Credit Allocation Admin".into(),
            "test-only-password-long-enough".into(),
            Some("supplier-credit-allocation-test".into()),
        )
        .await
        .unwrap();

        let supplier = "00000000-0000-4000-8000-000000009101";
        let source_bill = "00000000-0000-4000-8000-000000009102";
        let target_bill = "00000000-0000-4000-8000-000000009103";
        let item = "00000000-0000-4000-8000-000000009104";
        let bill_line = "00000000-0000-4000-8000-000000009105";
        let payment = "00000000-0000-4000-8000-000000009106";
        let allocation = "00000000-0000-4000-8000-000000009107";
        let pool = startup.database().unwrap().test_pool();

        sqlx::query("INSERT INTO suppliers(id,supplier_code,name) VALUES(?,?,?)")
            .bind(supplier)
            .bind("SUP-CREDIT-ALLOC")
            .bind("Credit Allocation Supplier")
            .execute(pool)
            .await
            .unwrap();
        sqlx::query("INSERT INTO inventory_items(id,sku,name,category,quantity_on_hand,cost_minor,sale_price_minor) VALUES(?,?,?,'accessories',10,1000,1500)")
            .bind(item).bind("SKU-CREDIT-ALLOC").bind("Credit Allocation Item")
            .execute(pool).await.unwrap();
        sqlx::query("INSERT INTO supplier_bills(id,bill_number,supplier_id,currency_code,fx_rate_micros,total_minor,base_total_minor,status,created_by_user_id) VALUES(?,?,?,'DZD',1000000,10000,10000,'paid',?)")
            .bind(source_bill).bind("BILL-CREDIT-SOURCE").bind(supplier).bind(&admin.user.id)
            .execute(pool).await.unwrap();
        sqlx::query("INSERT INTO supplier_bill_lines(id,bill_id,description,amount_minor,inventory_item_id,invoiced_quantity,unit_cost_minor,base_amount_minor) VALUES(?,?,?,10000,?,10,1000,10000)")
            .bind(bill_line).bind(source_bill).bind("Fully paid source line").bind(item)
            .execute(pool).await.unwrap();
        sqlx::query("INSERT INTO supplier_payments(id,operation_uuid,payment_number,supplier_id,amount_base_minor,method,created_by_user_id) VALUES(?,?,?, ?,10000,'bank_transfer',?)")
            .bind(payment).bind("supplier-credit-payment-op-0001").bind("PAY-CREDIT-SOURCE").bind(supplier).bind(&admin.user.id)
            .execute(pool).await.unwrap();
        sqlx::query("INSERT INTO supplier_payment_allocations(id,supplier_payment_id,supplier_bill_id,amount_base_minor) VALUES(?,?,?,10000)")
            .bind(allocation).bind(payment).bind(source_bill).execute(pool).await.unwrap();
        sqlx::query("INSERT INTO supplier_bills(id,bill_number,supplier_id,currency_code,fx_rate_micros,total_minor,base_total_minor,status,created_by_user_id) VALUES(?,?,?,'DZD',1000000,5000,5000,'issued',?)")
            .bind(target_bill).bind("BILL-CREDIT-TARGET").bind(supplier).bind(&admin.user.id)
            .execute(pool).await.unwrap();

        let note = create_supplier_credit_note(
            startup.clone(),
            admin.token.clone(),
            CreateSupplierCreditNoteInput {
                credit_note_number: "CN-CREDIT-ALLOC-SOURCE".into(),
                supplier_bill_id: source_bill.into(),
                reason: "Return from fully paid supplier bill".into(),
                lines: vec![SupplierCreditNoteLineInput {
                    supplier_bill_line_id: bill_line.into(),
                    credited_quantity: 10,
                }],
            },
        )
        .await
        .unwrap();
        post_supplier_credit_note(
            startup.clone(),
            admin.token.clone(),
            note.id.clone(),
            note.version,
        )
        .await
        .unwrap();

        let same_source_bill = apply_supplier_credit_to_bill(
            startup.clone(),
            admin.token.clone(),
            ApplySupplierCreditInput {
                operation_uuid: "supplier-credit-same-source-operation-01".into(),
                supplier_credit_note_id: note.id.clone(),
                supplier_bill_id: source_bill.into(),
                amount_base_minor: 1_000,
            },
        )
        .await;
        assert!(
            same_source_bill.is_err(),
            "a credit note cannot be reapplied to its own source bill"
        );

        let input = ApplySupplierCreditInput {
            operation_uuid: "supplier-credit-apply-operation-0001".into(),
            supplier_credit_note_id: note.id.clone(),
            supplier_bill_id: target_bill.into(),
            amount_base_minor: 4_000,
        };
        let first =
            apply_supplier_credit_to_bill(startup.clone(), admin.token.clone(), input.clone())
                .await
                .unwrap();
        let retry = apply_supplier_credit_to_bill(startup.clone(), admin.token.clone(), input)
            .await
            .unwrap();
        assert_eq!(first, retry, "retry must return the original allocation");

        let excessive = apply_supplier_credit_to_bill(
            startup.clone(),
            admin.token.clone(),
            ApplySupplierCreditInput {
                operation_uuid: "supplier-credit-apply-operation-0002".into(),
                supplier_credit_note_id: note.id.clone(),
                supplier_bill_id: target_bill.into(),
                amount_base_minor: 2_000,
            },
        )
        .await;
        assert!(
            excessive.is_err(),
            "allocation cannot exceed remaining target bill balance"
        );

        let allocations: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM supplier_credit_allocations WHERE supplier_credit_note_id=?",
        )
        .bind(&note.id)
        .fetch_one(pool)
        .await
        .unwrap();
        let journals: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM journal_entries WHERE source_type='supplier_credit_allocation' AND source_id=? AND status='posted'",
        ).bind(&first).fetch_one(pool).await.unwrap();
        let remaining_asset: i64 = sqlx::query_scalar(
            "SELECT COALESCE(SUM(jl.debit_minor-jl.credit_minor),0) FROM journal_lines jl JOIN journal_entries je ON je.id=jl.journal_entry_id JOIN financial_accounts fa ON fa.id=jl.account_id WHERE fa.code='1300' AND je.status='posted' AND (je.source_id=? OR je.source_id=?)",
        ).bind(&note.id).bind(&first).fetch_one(pool).await.unwrap();
        assert_eq!(allocations, 1);
        assert_eq!(journals, 1);
        assert_eq!(remaining_asset, 6_000);

        if let Some(database) = startup.database() {
            database.shutdown().await;
        }
    }
}
