//! Supplier credit notes: immutable bill-line provenance, atomic AP/inventory posting.
use serde::{Deserialize, Serialize};
use sqlx::{Connection, Row};
use tauri::State;
use zeroize::Zeroizing;

use crate::{
    app_error::AppError,
    auth_service,
    finance::{post_journal, JournalLine},
    startup::AppStartupState,
};

const AP_ACCOUNT: &str = "2000";
const INVENTORY_ACCOUNT: &str = "1200";
const SUPPLIER_CREDIT_ACCOUNT: &str = "1300";

fn new_id() -> Result<String, AppError> {
    let mut b = [0_u8; 16];
    getrandom::fill(&mut b).map_err(|_| AppError::internal())?;
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    Ok(format!("{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        b[0],b[1],b[2],b[3],b[4],b[5],b[6],b[7],b[8],b[9],b[10],b[11],b[12],b[13],b[14],b[15]))
}
fn valid_id(v: &str) -> bool { v.len() == 36 && v.bytes().filter(|b| *b == b'-').count() == 4 }
fn valid_number(v: &str) -> bool { !v.trim().is_empty() && v.trim().len() <= 48 }

#[derive(Debug, Clone, Deserialize)]
pub struct SupplierCreditNoteLineInput {
    pub supplier_bill_line_id: String,
    pub credited_quantity: i64,
}
#[derive(Debug, Clone, Deserialize)]
pub struct CreateSupplierCreditNoteInput {
    pub credit_note_number: String,
    pub supplier_bill_id: String,
    pub reason: String,
    pub lines: Vec<SupplierCreditNoteLineInput>,
}
#[derive(Debug, Clone, Serialize)]
pub struct SupplierCreditNoteRecord {
    pub id: String,
    pub credit_note_number: String,
    pub supplier_bill_id: String,
    pub bill_number: String,
    pub supplier_id: String,
    pub supplier_name: String,
    pub currency_code: String,
    pub total_minor: i64,
    pub base_total_minor: i64,
    pub status: String,
    pub reason: String,
    pub created_at_utc: String,
    pub posted_at_utc: Option<String>,
    pub version: i64,
}
#[derive(Debug, Clone, Serialize)]
pub struct SupplierCreditNoteBillLineRecord {
    pub supplier_bill_line_id: String,
    pub purchase_receipt_line_id: Option<String>,
    pub inventory_item_id: String,
    pub sku_snapshot: String,
    pub name_snapshot: String,
    pub invoiced_quantity: i64,
    pub credited_quantity: i64,
    pub remaining_quantity: i64,
    pub unit_cost_minor: i64,
    pub amount_minor: i64,
    pub base_amount_minor: i64,
}
async fn load_note(c: &mut sqlx::SqliteConnection, id: &str) -> Result<SupplierCreditNoteRecord, AppError> {
    let r = sqlx::query("SELECT n.id,n.credit_note_number,n.supplier_bill_id,b.bill_number,n.supplier_id,s.name AS supplier_name,n.currency_code,n.total_minor,n.base_total_minor,n.status,n.reason,n.created_at_utc,n.posted_at_utc,n.version FROM supplier_credit_notes n JOIN supplier_bills b ON b.id=n.supplier_bill_id JOIN suppliers s ON s.id=n.supplier_id WHERE n.id=?")
        .bind(id).fetch_one(&mut *c).await?;
    Ok(SupplierCreditNoteRecord {
        id:r.try_get("id")?, credit_note_number:r.try_get("credit_note_number")?,
        supplier_bill_id:r.try_get("supplier_bill_id")?, bill_number:r.try_get("bill_number")?,
        supplier_id:r.try_get("supplier_id")?, supplier_name:r.try_get("supplier_name")?,
        currency_code:r.try_get("currency_code")?, total_minor:r.try_get("total_minor")?,
        base_total_minor:r.try_get("base_total_minor")?, status:r.try_get("status")?,
        reason:r.try_get("reason")?, created_at_utc:r.try_get("created_at_utc")?,
        posted_at_utc:r.try_get("posted_at_utc")?, version:r.try_get("version")?,
    })
}

#[tauri::command]
pub async fn list_supplier_credit_notes(
    startup: State<'_, AppStartupState>, token: String, limit: i64, offset: i64,
) -> Result<Vec<SupplierCreditNoteRecord>, AppError> {
    let token=Zeroizing::new(token);
    if !(1..=100).contains(&limit) || offset<0 { return Err(AppError::invalid_input()); }
    let db=startup.database().ok_or_else(AppError::database_unavailable)?;
    let mut op=db.acquire_operation().await?;
    auth_service::require_permission(op.connection(),&token,"supplier_payables.read").await.map_err(AppError::from_auth)?;
    let ids:Vec<String>=sqlx::query_scalar("SELECT id FROM supplier_credit_notes ORDER BY created_at_utc DESC,id LIMIT ? OFFSET ?")
        .bind(limit).bind(offset).fetch_all(op.connection()).await?;
    let mut out=Vec::with_capacity(ids.len());
    for id in ids { out.push(load_note(op.connection(),&id).await?); }
    Ok(out)
}

#[tauri::command]
pub async fn list_supplier_credit_note_bill_lines(
    startup: State<'_, AppStartupState>, token: String, supplier_bill_id: String,
) -> Result<Vec<SupplierCreditNoteBillLineRecord>, AppError> {
    let token=Zeroizing::new(token);
    if !valid_id(&supplier_bill_id) { return Err(AppError::invalid_input()); }
    let db=startup.database().ok_or_else(AppError::database_unavailable)?;
    let mut op=db.acquire_operation().await?;
    auth_service::require_permission(op.connection(),&token,"supplier_payables.read").await.map_err(AppError::from_auth)?;
    let rows=sqlx::query("SELECT l.id AS supplier_bill_line_id,l.purchase_receipt_line_id,l.inventory_item_id,i.sku AS sku_snapshot,i.name AS name_snapshot,l.invoiced_quantity,l.unit_cost_minor,l.amount_minor,l.base_amount_minor,COALESCE((SELECT SUM(cnl.credited_quantity) FROM supplier_credit_note_lines cnl JOIN supplier_credit_notes cn ON cn.id=cnl.supplier_credit_note_id WHERE cnl.supplier_bill_line_id=l.id AND cn.status='posted'),0) AS credited_quantity FROM supplier_bill_lines l JOIN supplier_bills b ON b.id=l.bill_id JOIN inventory_items i ON i.id=l.inventory_item_id WHERE l.bill_id=? AND b.status IN ('issued','partially_paid','paid') AND l.inventory_item_id IS NOT NULL AND l.invoiced_quantity IS NOT NULL AND l.unit_cost_minor IS NOT NULL AND l.base_amount_minor IS NOT NULL AND l.invoiced_quantity > COALESCE((SELECT SUM(prior.credited_quantity) FROM supplier_credit_note_lines prior JOIN supplier_credit_notes prior_note ON prior_note.id=prior.supplier_credit_note_id WHERE prior.supplier_bill_line_id=l.id AND prior_note.status='posted'),0) ORDER BY l.id")
        .bind(&supplier_bill_id).fetch_all(op.connection()).await?;
    rows.into_iter().map(|r| {
        let qty:i64=r.try_get("invoiced_quantity")?;
        let credited:i64=r.try_get("credited_quantity")?;
        Ok(SupplierCreditNoteBillLineRecord {
            supplier_bill_line_id:r.try_get("supplier_bill_line_id")?,
            purchase_receipt_line_id:r.try_get("purchase_receipt_line_id")?,
            inventory_item_id:r.try_get("inventory_item_id")?,
            sku_snapshot:r.try_get("sku_snapshot")?, name_snapshot:r.try_get("name_snapshot")?,
            invoiced_quantity:qty, credited_quantity:credited, remaining_quantity:qty.saturating_sub(credited),
            unit_cost_minor:r.try_get("unit_cost_minor")?, amount_minor:r.try_get("amount_minor")?,
            base_amount_minor:r.try_get("base_amount_minor")?,
        })
    }).collect::<Result<Vec<_>,sqlx::Error>>().map_err(AppError::from)
}

#[tauri::command]
pub async fn create_supplier_credit_note(
    startup: State<'_, AppStartupState>, token: String, input: CreateSupplierCreditNoteInput,
) -> Result<SupplierCreditNoteRecord, AppError> {
    let token=Zeroizing::new(token);
    if !valid_number(&input.credit_note_number) || !valid_id(&input.supplier_bill_id)
        || input.reason.trim().is_empty() || input.reason.chars().count()>500
        || input.lines.is_empty() || input.lines.len()>200 { return Err(AppError::invalid_input()); }
    let db=startup.database().ok_or_else(AppError::database_unavailable)?;
    let mut op=db.acquire_operation().await?;
    let session=auth_service::require_permission(op.connection(),&token,"supplier_payables.manage").await.map_err(AppError::from_auth)?;
    let mut tx=op.connection().begin().await?;
    let bill=sqlx::query("SELECT supplier_id,currency_code,fx_rate_micros,status FROM supplier_bills WHERE id=?")
        .bind(&input.supplier_bill_id).fetch_optional(&mut *tx).await?.ok_or_else(AppError::invalid_input)?;
    let supplier_id:String=bill.try_get("supplier_id")?;
    let currency:String=bill.try_get("currency_code")?;
    let rate:i64=bill.try_get("fx_rate_micros")?;
    let status:String=bill.try_get("status")?;
    if !matches!(status.as_str(),"issued"|"partially_paid"|"paid") { tx.rollback().await?; return Err(AppError::invalid_input()); }
    let mut seen=std::collections::HashSet::new();
    let mut total=0_i64; let mut base_total=0_i64;
    let mut prepared=Vec::with_capacity(input.lines.len());
    for line in &input.lines {
        if !valid_id(&line.supplier_bill_line_id) || line.credited_quantity<=0 || !seen.insert(line.supplier_bill_line_id.clone()) {
            tx.rollback().await?; return Err(AppError::invalid_input());
        }
        let src=sqlx::query("SELECT l.id,l.inventory_item_id,l.purchase_receipt_line_id,i.sku AS sku_snapshot,i.name AS name_snapshot,l.invoiced_quantity,l.unit_cost_minor,l.amount_minor,l.base_amount_minor FROM supplier_bill_lines l JOIN inventory_items i ON i.id=l.inventory_item_id WHERE l.id=? AND l.bill_id=?")
            .bind(&line.supplier_bill_line_id).bind(&input.supplier_bill_id).fetch_optional(&mut *tx).await?.ok_or_else(AppError::invalid_input)?;
        let item:Option<String>=src.try_get("inventory_item_id")?;
        let qty:Option<i64>=src.try_get("invoiced_quantity")?;
        let cost:Option<i64>=src.try_get("unit_cost_minor")?;
        let amount:i64=src.try_get("amount_minor")?;
        let base:Option<i64>=src.try_get("base_amount_minor")?;
        let (Some(item),Some(invoiced),Some(cost),Some(base))=(item,qty,cost,base) else { tx.rollback().await?; return Err(AppError::invalid_input()); };
        let prior_row=sqlx::query("SELECT COALESCE(SUM(cnl.credited_quantity),0) AS qty,COALESCE(SUM(cnl.amount_minor),0) AS amount,COALESCE(SUM(cnl.base_amount_minor),0) AS base FROM supplier_credit_note_lines cnl JOIN supplier_credit_notes cn ON cn.id=cnl.supplier_credit_note_id WHERE cnl.supplier_bill_line_id=? AND cn.status='posted'")
            .bind(&line.supplier_bill_line_id).fetch_one(&mut *tx).await?;
        let prior:i64=prior_row.try_get("qty")?;
        let prior_amount:i64=prior_row.try_get("amount")?;
        let prior_base:i64=prior_row.try_get("base")?;
        if line.credited_quantity>invoiced.saturating_sub(prior) || invoiced<=0 || cost<0 || amount<=0 || base<=0 {
            tx.rollback().await?; return Err(AppError::invalid_input());
        }
        let remaining_qty=invoiced-prior;
        let remaining_amount=amount.checked_sub(prior_amount).ok_or_else(AppError::invalid_input)?;
        let remaining_base=base.checked_sub(prior_base).ok_or_else(AppError::invalid_input)?;
        let line_amount=if line.credited_quantity==remaining_qty { remaining_amount } else {
            i64::try_from((amount as i128 * line.credited_quantity as i128)/(invoiced as i128)).map_err(|_|AppError::invalid_input())?
        };
        let line_base=if line.credited_quantity==remaining_qty { remaining_base } else {
            i64::try_from((base as i128 * line.credited_quantity as i128)/(invoiced as i128)).map_err(|_|AppError::invalid_input())?
        };
        if line_amount<=0 || line_base<=0 { tx.rollback().await?; return Err(AppError::invalid_input()); }
        total=total.checked_add(line_amount).ok_or_else(AppError::invalid_input)?;
        base_total=base_total.checked_add(line_base).ok_or_else(AppError::invalid_input)?;
        prepared.push((line.supplier_bill_line_id.clone(),src.try_get::<Option<String>,_>("purchase_receipt_line_id")?,item,src.try_get::<String,_>("sku_snapshot")?,src.try_get::<String,_>("name_snapshot")?,line.credited_quantity,cost,line_amount,line_base));
    }
    let id=new_id()?;
    sqlx::query("INSERT INTO supplier_credit_notes(id,credit_note_number,supplier_bill_id,supplier_id,currency_code,fx_rate_micros,total_minor,base_total_minor,reason,created_by_user_id) VALUES(?,?,?,?,?,?,?,?,?,?)")
        .bind(&id).bind(input.credit_note_number.trim()).bind(&input.supplier_bill_id).bind(&supplier_id).bind(&currency).bind(rate).bind(total).bind(base_total).bind(input.reason.trim()).bind(&session.user.id).execute(&mut *tx).await?;
    for (bill_line,receipt,item,sku,name,qty,cost,amount,base) in prepared {
        sqlx::query("INSERT INTO supplier_credit_note_lines(id,supplier_credit_note_id,supplier_bill_line_id,purchase_receipt_line_id,inventory_item_id,sku_snapshot,name_snapshot,credited_quantity,unit_cost_minor,amount_minor,base_amount_minor) VALUES(?,?,?,?,?,?,?,?,?,?,?)")
            .bind(new_id()?).bind(&id).bind(bill_line).bind(receipt).bind(item).bind(sku).bind(name).bind(qty).bind(cost).bind(amount).bind(base).execute(&mut *tx).await?;
    }
    auth_service::insert_audit(&mut tx,Some(&session.user.id),None,"supplier_payables.credit_note.create","supplier_credit_note",Some(&id),"success",None).await?;
    tx.commit().await?;
    load_note(op.connection(),&id).await
}

#[tauri::command]
pub async fn post_supplier_credit_note(
    startup: State<'_, AppStartupState>, token: String, credit_note_id: String, expected_version: i64,
) -> Result<SupplierCreditNoteRecord, AppError> {
    let token=Zeroizing::new(token);
    if !valid_id(&credit_note_id) || expected_version<1 { return Err(AppError::invalid_input()); }
    let db=startup.database().ok_or_else(AppError::database_unavailable)?;
    let mut op=db.acquire_operation().await?;
    let session=auth_service::require_permission(op.connection(),&token,"supplier_payables.manage").await.map_err(AppError::from_auth)?;
    let mut tx=op.connection().begin().await?;
    let note=sqlx::query("SELECT supplier_bill_id,supplier_id,total_minor,base_total_minor,status,version FROM supplier_credit_notes WHERE id=?")
        .bind(&credit_note_id).fetch_optional(&mut *tx).await?.ok_or_else(AppError::invalid_input)?;
    let bill_id:String=note.try_get("supplier_bill_id")?;
    let supplier_id:String=note.try_get("supplier_id")?;
    let total:i64=note.try_get("total_minor")?;
    let base_total:i64=note.try_get("base_total_minor")?;
    let status:String=note.try_get("status")?;
    let version:i64=note.try_get("version")?;
    if status!="draft" || version!=expected_version { tx.rollback().await?; return Err(AppError::invalid_input()); }
    let bill=sqlx::query("SELECT base_total_minor,status,supplier_id FROM supplier_bills WHERE id=?")
        .bind(&bill_id).fetch_one(&mut *tx).await?;
    let bill_total:i64=bill.try_get("base_total_minor")?;
    let bill_status:String=bill.try_get("status")?;
    let bill_supplier:String=bill.try_get("supplier_id")?;
    if bill_supplier!=supplier_id || !matches!(bill_status.as_str(),"issued"|"partially_paid"|"paid") { tx.rollback().await?; return Err(AppError::invalid_input()); }
    let paid:i64=sqlx::query_scalar("SELECT COALESCE(SUM(amount_base_minor),0) FROM supplier_payment_allocations WHERE supplier_bill_id=?")
        .bind(&bill_id).fetch_one(&mut *tx).await?;
    let credited_before:i64=sqlx::query_scalar("SELECT COALESCE(SUM(base_total_minor),0) FROM supplier_credit_notes WHERE supplier_bill_id=? AND status='posted'")
        .bind(&bill_id).fetch_one(&mut *tx).await?;
    let applied_before:i64=sqlx::query_scalar("SELECT COALESCE(SUM(amount_base_minor),0) FROM supplier_credit_allocations WHERE supplier_bill_id=?")
        .bind(&bill_id).fetch_one(&mut *tx).await?;
    // Existing payment and supplier-credit allocations are retained; any new
    // credit beyond the remaining payable is recognized in supplier-credit asset.
    let due=bill_total.saturating_sub(paid).saturating_sub(credited_before).saturating_sub(applied_before);
    let ap_debit=base_total.min(due);
    let supplier_credit=base_total.checked_sub(ap_debit).ok_or_else(AppError::invalid_input)?;
    let lines=sqlx::query("SELECT id,supplier_bill_line_id,inventory_item_id,credited_quantity,unit_cost_minor,base_amount_minor FROM supplier_credit_note_lines WHERE supplier_credit_note_id=? ORDER BY supplier_bill_line_id")
        .bind(&credit_note_id).fetch_all(&mut *tx).await?;
    if lines.is_empty() || total<=0 || base_total<=0 { tx.rollback().await?; return Err(AppError::invalid_input()); }
    let mut journal=Vec::new();
    if ap_debit>0 { journal.push(JournalLine{code:AP_ACCOUNT,debit:ap_debit,credit:0,memo:"Supplier payable reduced by credit note"}); }
    if supplier_credit>0 { journal.push(JournalLine{code:SUPPLIER_CREDIT_ACCOUNT,debit:supplier_credit,credit:0,memo:"Supplier credit for amounts already paid"}); }
    let mut inventory_credit=0_i64;
    for row in &lines {
        let credit_line_id:String=row.try_get("id")?;
        let item:String=row.try_get("inventory_item_id")?;
        let qty:i64=row.try_get("credited_quantity")?;
        let cost:i64=row.try_get("unit_cost_minor")?;
        let base:i64=row.try_get("base_amount_minor")?;
        let stock:i64=sqlx::query_scalar("SELECT quantity_on_hand FROM inventory_items WHERE id=?")
            .bind(&item).fetch_optional(&mut *tx).await?.ok_or_else(AppError::invalid_input)?;
        if qty<=0 || cost<0 || base<=0 || stock<qty { tx.rollback().await?; return Err(AppError::invalid_input()); }
        inventory_credit=inventory_credit.checked_add(base).ok_or_else(AppError::invalid_input)?;
        sqlx::query("INSERT INTO inventory_movements(id,inventory_item_id,quantity_delta,movement_type,reference_type,reference_id,unit_cost_minor,note,created_by_user_id) VALUES(?,?,?,'return','supplier_credit_note_line',?,?,'Supplier credit note stock return',?)")
            .bind(new_id()?).bind(&item).bind(-qty).bind(&credit_line_id).bind(cost).bind(&session.user.id).execute(&mut *tx).await?;
    }
    if inventory_credit!=base_total { tx.rollback().await?; return Err(AppError::invalid_input()); }
    journal.push(JournalLine{code:INVENTORY_ACCOUNT,debit:0,credit:inventory_credit,memo:"Inventory returned to supplier"});
    post_journal(&mut tx,&format!("J-SUPPLIER-CN-{}",credit_note_id),"supplier_credit_note",&credit_note_id,"Supplier credit note posting",&session.user.id,&journal).await?;
    let updated=sqlx::query("UPDATE supplier_credit_notes SET status='posted',posted_by_user_id=?,posted_at_utc=strftime('%Y-%m-%dT%H:%M:%fZ','now'),version=version+1 WHERE id=? AND status='draft' AND version=?")
        .bind(&session.user.id).bind(&credit_note_id).bind(expected_version).execute(&mut *tx).await?;
    if updated.rows_affected()!=1 { tx.rollback().await?; return Err(AppError::invalid_input()); }
    let remaining_due=bill_total.saturating_sub(paid).saturating_sub(credited_before).saturating_sub(ap_debit);
    let new_status=if remaining_due==0 { "paid" } else if paid>0 { "partially_paid" } else { "issued" };
    sqlx::query("UPDATE supplier_bills SET status=? WHERE id=?").bind(new_status).bind(&bill_id).execute(&mut *tx).await?;
    auth_service::insert_audit(&mut tx,Some(&session.user.id),None,"supplier_payables.credit_note.post","supplier_credit_note",Some(&credit_note_id),"success",None).await?;
    tx.commit().await?;
    load_note(op.connection(),&credit_note_id).await
}

#[tauri::command]
pub async fn cancel_supplier_credit_note(
    startup: State<'_, AppStartupState>, token: String, credit_note_id: String, expected_version: i64,
) -> Result<SupplierCreditNoteRecord, AppError> {
    let token=Zeroizing::new(token);
    if !valid_id(&credit_note_id) || expected_version<1 { return Err(AppError::invalid_input()); }
    let db=startup.database().ok_or_else(AppError::database_unavailable)?;
    let mut op=db.acquire_operation().await?;
    let session=auth_service::require_permission(op.connection(),&token,"supplier_payables.manage").await.map_err(AppError::from_auth)?;
    let mut tx=op.connection().begin().await?;
    let result=sqlx::query("UPDATE supplier_credit_notes SET status='cancelled',version=version+1 WHERE id=? AND status='draft' AND version=?")
        .bind(&credit_note_id).bind(expected_version).execute(&mut *tx).await?;
    if result.rows_affected()!=1 { tx.rollback().await?; return Err(AppError::invalid_input()); }
    auth_service::insert_audit(&mut tx,Some(&session.user.id),None,"supplier_payables.credit_note.cancel","supplier_credit_note",Some(&credit_note_id),"success",None).await?;
    tx.commit().await?;
    load_note(op.connection(),&credit_note_id).await
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::{commands::{bootstrap_super_admin,create_employee,login},database::DatabaseState};
    use sqlx::{migrate::Migrator,sqlite::SqlitePoolOptions};
    use std::{future::Future,task::Poll};
    use tauri::Manager;

    static MIGRATOR:Migrator=sqlx::migrate!("./migrations");

    fn run<F>(future:F) where F:std::future::Future<Output=()>+Send+'static {
        tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap().block_on(future);
    }

    async fn join_two<A:Future,B:Future>(a:A,b:B)->(A::Output,B::Output) {
        let mut a=Box::pin(a);let mut b=Box::pin(b);
        let mut a_result=None;let mut b_result=None;
        std::future::poll_fn(move |cx| {
            if a_result.is_none() && let Poll::Ready(value)=a.as_mut().poll(cx) { a_result=Some(value); }
            if b_result.is_none() && let Poll::Ready(value)=b.as_mut().poll(cx) { b_result=Some(value); }
            if a_result.is_some() && b_result.is_some() {
                Poll::Ready((a_result.take().unwrap(),b_result.take().unwrap()))
            } else { Poll::Pending }
        }).await
    }

    async fn test_app()->tauri::App<tauri::test::MockRuntime> {
        let pool=SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
        MIGRATOR.run(&pool).await.expect("isolated migrations should apply");
        let app=tauri::test::mock_app();
        assert!(app.manage(AppStartupState::ready(DatabaseState::from_test_pool(pool))));
        app
    }

    async fn seed_bill(startup:tauri::State<'_,AppStartupState>,user_id:&str,suffix:&str,paid:Option<i64>)->(String,Vec<String>,Vec<String>) {
        let supplier=format!("00000000-0000-4000-8000-00000000{}01",suffix);
        let bill=format!("00000000-0000-4000-8000-00000000{}02",suffix);
        let pool=startup.database().unwrap().test_pool();
        sqlx::query("INSERT INTO suppliers(id,supplier_code,name) VALUES(?,?,?)")
            .bind(&supplier).bind(format!("SUP-{suffix}")).bind("Credit Supplier").execute(pool).await.unwrap();
        sqlx::query("INSERT INTO supplier_bills(id,bill_number,supplier_id,currency_code,fx_rate_micros,total_minor,base_total_minor,status,created_by_user_id) VALUES(?,?,?,'DZD',1000000,20000,20000,?,?)")
            .bind(&bill).bind(format!("BILL-{suffix}")).bind(&supplier)
            .bind(if paid.unwrap_or(0)>=20000{"paid"}else if paid.unwrap_or(0)>0{"partially_paid"}else{"issued"}).bind(user_id).execute(pool).await.unwrap();
        let mut items=Vec::new();let mut lines=Vec::new();
        for n in 1..=2 {
            let item=format!("00000000-0000-4000-8000-00000000{}0{}",suffix,n+2);
            let line=format!("00000000-0000-4000-8000-00000000{}0{}",suffix,n+4);
            sqlx::query("INSERT INTO inventory_items(id,sku,name,category,quantity_on_hand,cost_minor,sale_price_minor) VALUES(?,?,?,?,10,1000,1500)")
                .bind(&item).bind(format!("SKU-{suffix}-{n}")).bind(format!("Item {n}")).bind("accessories").execute(pool).await.unwrap();
            sqlx::query("INSERT INTO supplier_bill_lines(id,bill_id,description,amount_minor,inventory_item_id,invoiced_quantity,unit_cost_minor,base_amount_minor) VALUES(?,?,?,10000,?,10,1000,10000)")
                .bind(&line).bind(&bill).bind(format!("Line {n}")).bind(&item).execute(pool).await.unwrap();
            items.push(item);lines.push(line);
        }
        if let Some(amount)=paid {
            let payment=format!("00000000-0000-4000-8000-00000000{}07",suffix);
            let allocation=format!("00000000-0000-4000-8000-00000000{}08",suffix);
            sqlx::query("INSERT INTO supplier_payments(id,operation_uuid,payment_number,supplier_id,amount_base_minor,method,created_by_user_id) VALUES(?,?,?, ?,?,'bank_transfer',?)")
                .bind(&payment).bind(format!("operation-{suffix}-123456")).bind(format!("PAY-{suffix}")).bind(&supplier).bind(amount).bind(user_id).execute(pool).await.unwrap();
            sqlx::query("INSERT INTO supplier_payment_allocations(id,supplier_payment_id,supplier_bill_id,amount_base_minor) VALUES(?,?,?,?)")
                .bind(allocation).bind(payment).bind(&bill).bind(amount).execute(pool).await.unwrap();
        }
        (bill,items,lines)
    }

    #[test]
    fn command_lifecycle_posts_multi_line_stock_and_balanced_journal_and_enforces_permissions() {
        run(async {
            let app=test_app().await;let startup=app.state::<AppStartupState>();
            let admin=bootstrap_super_admin(startup.clone(),"credit-admin".into(),"Credit Admin".into(),"test-only-password-long-enough".into(),Some("credit-note-integration".into())).await.unwrap();
            let (bill,items,lines)=seed_bill(startup.clone(),&admin.user.id,"31",None).await;
            create_employee(startup.clone(),admin.token.clone(),"credit.viewer".into(),"Credit Viewer".into(),"test-only-viewer-password".into(),"viewer".into()).await.unwrap();
            let viewer=login(startup.clone(),"credit.viewer".into(),"test-only-viewer-password".into(),Some("credit-viewer".into())).await.unwrap();
            let input=CreateSupplierCreditNoteInput{credit_note_number:"CN-MULTI-31".into(),supplier_bill_id:bill.clone(),reason:"Two line return".into(),lines:lines.iter().map(|id|SupplierCreditNoteLineInput{supplier_bill_line_id:id.clone(),credited_quantity:2}).collect()};
            let draft=create_supplier_credit_note(startup.clone(),admin.token.clone(),input.clone()).await.unwrap();
            assert_eq!(draft.total_minor,4000);
            assert_eq!(list_supplier_credit_notes(startup.clone(),viewer.token.clone(),20,0).await.unwrap().len(),1);
            assert_eq!(list_supplier_credit_note_bill_lines(startup.clone(),viewer.token.clone(),bill.clone()).await.unwrap().len(),2);
            assert!(create_supplier_credit_note(startup.clone(),viewer.token.clone(),input).await.is_err(),"viewer must not create credit notes");
            let posted=post_supplier_credit_note(startup.clone(),admin.token.clone(),draft.id.clone(),draft.version).await.unwrap();
            assert_eq!(posted.status,"posted");
            assert!(post_supplier_credit_note(startup.clone(),admin.token.clone(),draft.id.clone(),posted.version).await.is_err(),"posting must be idempotently rejected");
            let pool=startup.database().unwrap().test_pool();
            for item in &items {let stock:i64=sqlx::query_scalar("SELECT quantity_on_hand FROM inventory_items WHERE id=?").bind(item).fetch_one(pool).await.unwrap();assert_eq!(stock,8);}
            let movement_count:i64=sqlx::query_scalar("SELECT COUNT(*) FROM inventory_movements WHERE reference_type='supplier_credit_note_line'").fetch_one(pool).await.unwrap();
            assert_eq!(movement_count,2,"each line must have a unique movement reference");
            let journal:String=sqlx::query_scalar("SELECT id FROM journal_entries WHERE source_type='supplier_credit_note' AND source_id=? AND status='posted'").bind(&draft.id).fetch_one(pool).await.unwrap();
            let (debit,credit):(i64,i64)=sqlx::query_as("SELECT SUM(debit_minor),SUM(credit_minor) FROM journal_lines WHERE journal_entry_id=?").bind(&journal).fetch_one(pool).await.unwrap();
            assert_eq!((debit,credit),(4000,4000));
            let audit:i64=sqlx::query_scalar("SELECT COUNT(*) FROM audit_events WHERE entity_type='supplier_credit_note' AND entity_id=? AND action_code='supplier_payables.credit_note.post' AND result='success'").bind(&draft.id).fetch_one(pool).await.unwrap();
            assert_eq!(audit,1);
            let over=create_supplier_credit_note(startup.clone(),admin.token.clone(),CreateSupplierCreditNoteInput{credit_note_number:"CN-OVER-31".into(),supplier_bill_id:bill,reason:"Over-credit".into(),lines:vec![SupplierCreditNoteLineInput{supplier_bill_line_id:lines[0].clone(),credited_quantity:9}]}).await;
            assert!(over.is_err(),"cumulative credited quantity cannot exceed the source line");
            if let Some(db)=startup.database(){db.shutdown().await;}
        });
    }

    #[test]
    fn partially_paid_supplier_bill_credit_splits_ap_and_supplier_credit_asset_without_rewriting_payment() {
        run(async {
            let app=test_app().await;let startup=app.state::<AppStartupState>();
            let admin=bootstrap_super_admin(startup.clone(),"credit-paid-admin".into(),"Credit Paid Admin".into(),"test-only-password-long-enough".into(),Some("credit-note-paid".into())).await.unwrap();
            let (bill,items,lines)=seed_bill(startup.clone(),&admin.user.id,"41",Some(15000)).await;
            let draft=create_supplier_credit_note(startup.clone(),admin.token.clone(),CreateSupplierCreditNoteInput{credit_note_number:"CN-PAID-41".into(),supplier_bill_id:bill.clone(),reason:"Paid invoice credit".into(),lines:vec![SupplierCreditNoteLineInput{supplier_bill_line_id:lines[0].clone(),credited_quantity:7}]}).await.unwrap();
            post_supplier_credit_note(startup.clone(),admin.token.clone(),draft.id.clone(),draft.version).await.unwrap();
            let pool=startup.database().unwrap().test_pool();
            let journal:String=sqlx::query_scalar("SELECT id FROM journal_entries WHERE source_type='supplier_credit_note' AND source_id=?").bind(&draft.id).fetch_one(pool).await.unwrap();
            let asset:i64=sqlx::query_scalar("SELECT COALESCE(SUM(jl.debit_minor),0) FROM journal_lines jl JOIN financial_accounts fa ON fa.id=jl.account_id WHERE jl.journal_entry_id=? AND fa.code='1300'").bind(&journal).fetch_one(pool).await.unwrap();
            let ap:i64=sqlx::query_scalar("SELECT COALESCE(SUM(jl.debit_minor),0) FROM journal_lines jl JOIN financial_accounts fa ON fa.id=jl.account_id WHERE jl.journal_entry_id=? AND fa.code='2000'").bind(&journal).fetch_one(pool).await.unwrap();
            assert_eq!(asset,2000);assert_eq!(ap,5000);
            let allocated:i64=sqlx::query_scalar("SELECT SUM(amount_base_minor) FROM supplier_payment_allocations WHERE supplier_bill_id=?").bind(&bill).fetch_one(pool).await.unwrap();
            assert_eq!(allocated,15000,"historical allocations must remain unchanged");
            let stock:i64=sqlx::query_scalar("SELECT quantity_on_hand FROM inventory_items WHERE id=?").bind(&items[0]).fetch_one(pool).await.unwrap();
            assert_eq!(stock,3);
            if let Some(db)=startup.database(){db.shutdown().await;}
        });
    }

    #[test]
    fn fully_paid_supplier_bill_credit_posts_entire_amount_to_supplier_credit_asset() {
        run(async {
            let app=test_app().await;let startup=app.state::<AppStartupState>();
            let admin=bootstrap_super_admin(startup.clone(),"credit-full-admin".into(),"Credit Full Admin".into(),"test-only-password-long-enough".into(),Some("credit-note-full".into())).await.unwrap();
            let (bill,_items,lines)=seed_bill(startup.clone(),&admin.user.id,"61",Some(20000)).await;
            let draft=create_supplier_credit_note(startup.clone(),admin.token.clone(),CreateSupplierCreditNoteInput{
                credit_note_number:"CN-FULL-61".into(),supplier_bill_id:bill.clone(),reason:"Fully paid bill return".into(),
                lines:vec![SupplierCreditNoteLineInput{supplier_bill_line_id:lines[0].clone(),credited_quantity:7}],
            }).await.unwrap();
            post_supplier_credit_note(startup.clone(),admin.token.clone(),draft.id.clone(),draft.version).await.unwrap();
            let pool=startup.database().unwrap().test_pool();
            let journal:String=sqlx::query_scalar("SELECT id FROM journal_entries WHERE source_type='supplier_credit_note' AND source_id=?").bind(&draft.id).fetch_one(pool).await.unwrap();
            let asset:i64=sqlx::query_scalar("SELECT COALESCE(SUM(jl.debit_minor),0) FROM journal_lines jl JOIN financial_accounts fa ON fa.id=jl.account_id WHERE jl.journal_entry_id=? AND fa.code='1300'").bind(&journal).fetch_one(pool).await.unwrap();
            let ap:i64=sqlx::query_scalar("SELECT COALESCE(SUM(jl.debit_minor),0) FROM journal_lines jl JOIN financial_accounts fa ON fa.id=jl.account_id WHERE jl.journal_entry_id=? AND fa.code='2000'").bind(&journal).fetch_one(pool).await.unwrap();
            assert_eq!(asset,7000);assert_eq!(ap,0);
            let allocations:i64=sqlx::query_scalar("SELECT SUM(amount_base_minor) FROM supplier_payment_allocations WHERE supplier_bill_id=?").bind(&bill).fetch_one(pool).await.unwrap();
            assert_eq!(allocations,20000);
            if let Some(db)=startup.database(){db.shutdown().await;}
        });
    }

    #[test]
    fn concurrent_post_requests_create_exactly_one_journal_and_stock_return() {
        run(async {
            let app=test_app().await;let startup=app.state::<AppStartupState>();
            let admin=bootstrap_super_admin(startup.clone(),"credit-race-admin".into(),"Credit Race Admin".into(),"test-only-password-long-enough".into(),Some("credit-note-race".into())).await.unwrap();
            let (bill,_items,lines)=seed_bill(startup.clone(),&admin.user.id,"71",None).await;
            let draft=create_supplier_credit_note(startup.clone(),admin.token.clone(),CreateSupplierCreditNoteInput{
                credit_note_number:"CN-RACE-71".into(),supplier_bill_id:bill,reason:"Concurrent posting".into(),
                lines:vec![SupplierCreditNoteLineInput{supplier_bill_line_id:lines[0].clone(),credited_quantity:2}],
            }).await.unwrap();
            let first=startup.clone();let second=startup.clone();let token1=admin.token.clone();let token2=admin.token.clone();
            let id1=draft.id.clone();let id2=draft.id.clone();let version=draft.version;
            let (a,b)=join_two(
                post_supplier_credit_note(first,token1,id1,version),
                post_supplier_credit_note(second,token2,id2,version)
            ).await;
            assert_ne!(a.is_ok(),b.is_ok(),"exactly one concurrent post may succeed");
            let pool=startup.database().unwrap().test_pool();
            let journals:i64=sqlx::query_scalar("SELECT COUNT(*) FROM journal_entries WHERE source_type='supplier_credit_note' AND source_id=? AND status='posted'").bind(&draft.id).fetch_one(pool).await.unwrap();
            let movements:i64=sqlx::query_scalar("SELECT COUNT(*) FROM inventory_movements WHERE reference_type='supplier_credit_note_line'").fetch_one(pool).await.unwrap();
            assert_eq!((journals,movements),(1,1));
            if let Some(db)=startup.database(){db.shutdown().await;}
        });
    }

    #[test]
    fn stock_failure_on_later_line_rolls_back_earlier_movement_and_journal() {
        run(async {
            let app=test_app().await;let startup=app.state::<AppStartupState>();
            let admin=bootstrap_super_admin(startup.clone(),"credit-rollback-admin".into(),"Credit Rollback Admin".into(),"test-only-password-long-enough".into(),Some("credit-note-rollback".into())).await.unwrap();
            let (bill,items,lines)=seed_bill(startup.clone(),&admin.user.id,"81",None).await;
            let draft=create_supplier_credit_note(startup.clone(),admin.token.clone(),CreateSupplierCreditNoteInput{
                credit_note_number:"CN-ROLLBACK-81".into(),supplier_bill_id:bill,reason:"Force stock rollback".into(),
                lines:lines.iter().map(|id|SupplierCreditNoteLineInput{supplier_bill_line_id:id.clone(),credited_quantity:2}).collect(),
            }).await.unwrap();
            let pool=startup.database().unwrap().test_pool();
            sqlx::query("UPDATE inventory_items SET quantity_on_hand=1 WHERE id=?").bind(&items[1]).execute(pool).await.unwrap();
            assert!(post_supplier_credit_note(startup.clone(),admin.token.clone(),draft.id.clone(),draft.version).await.is_err());
            let first_stock:i64=sqlx::query_scalar("SELECT quantity_on_hand FROM inventory_items WHERE id=?").bind(&items[0]).fetch_one(pool).await.unwrap();
            let second_stock:i64=sqlx::query_scalar("SELECT quantity_on_hand FROM inventory_items WHERE id=?").bind(&items[1]).fetch_one(pool).await.unwrap();
            let movements:i64=sqlx::query_scalar("SELECT COUNT(*) FROM inventory_movements WHERE reference_type='supplier_credit_note_line'").fetch_one(pool).await.unwrap();
            let journals:i64=sqlx::query_scalar("SELECT COUNT(*) FROM journal_entries WHERE source_type='supplier_credit_note' AND source_id=?").bind(&draft.id).fetch_one(pool).await.unwrap();
            let status:String=sqlx::query_scalar("SELECT status FROM supplier_credit_notes WHERE id=?").bind(&draft.id).fetch_one(pool).await.unwrap();
            assert_eq!((first_stock,second_stock,movements,journals),(10,1,0,0));
            assert_eq!(status,"draft");
            if let Some(db)=startup.database(){db.shutdown().await;}
        });
    }

    #[test]
    fn cancelled_draft_has_no_posting_effect_and_cannot_be_posted() {
        run(async {
            let app=test_app().await;let startup=app.state::<AppStartupState>();
            let admin=bootstrap_super_admin(startup.clone(),"credit-cancel-admin".into(),"Credit Cancel Admin".into(),"test-only-password-long-enough".into(),Some("credit-note-cancel".into())).await.unwrap();
            let (bill,items,lines)=seed_bill(startup.clone(),&admin.user.id,"51",None).await;
            let draft=create_supplier_credit_note(startup.clone(),admin.token.clone(),CreateSupplierCreditNoteInput{credit_note_number:"CN-CANCEL-51".into(),supplier_bill_id:bill,reason:"Cancel draft".into(),lines:vec![SupplierCreditNoteLineInput{supplier_bill_line_id:lines[0].clone(),credited_quantity:1}]}).await.unwrap();
            let cancelled=cancel_supplier_credit_note(startup.clone(),admin.token.clone(),draft.id.clone(),draft.version).await.unwrap();
            assert_eq!(cancelled.status,"cancelled");
            assert!(post_supplier_credit_note(startup.clone(),admin.token.clone(),draft.id.clone(),cancelled.version).await.is_err());
            let pool=startup.database().unwrap().test_pool();
            let journals:i64=sqlx::query_scalar("SELECT COUNT(*) FROM journal_entries WHERE source_type='supplier_credit_note' AND source_id=?").bind(&draft.id).fetch_one(pool).await.unwrap();
            let movements:i64=sqlx::query_scalar("SELECT COUNT(*) FROM inventory_movements WHERE reference_type='supplier_credit_note_line'").fetch_one(pool).await.unwrap();
            let stock:i64=sqlx::query_scalar("SELECT quantity_on_hand FROM inventory_items WHERE id=?").bind(&items[0]).fetch_one(pool).await.unwrap();
            assert_eq!((journals,movements,stock),(0,0,10));
            if let Some(db)=startup.database(){db.shutdown().await;}
        });
    }
}
