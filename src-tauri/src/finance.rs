//! Phase 6 financial workflows. All posted source documents and journal entries are immutable.
use serde::{Deserialize, Serialize};
use sqlx::{Connection, Row, SqliteConnection, Transaction};
use tauri::State;
use zeroize::Zeroizing;

use crate::{app_error::AppError, auth_service, startup::AppStartupState};

const CASH_ACCOUNT: &str = "1000";
const BANK_ACCOUNT: &str = "1010";
const AR_ACCOUNT: &str = "1100";
const INVENTORY_ACCOUNT: &str = "1200";
const GOODS_RECEIVED_NOT_INVOICED_ACCOUNT: &str = "2200";
const AP_ACCOUNT: &str = "2000";
const CUSTOMER_ADVANCE_ACCOUNT: &str = "2100";
const REVENUE_ACCOUNT: &str = "4000";
const RETURNS_ACCOUNT: &str = "4100";
const COGS_ACCOUNT: &str = "5000";
const EXPENSE_ACCOUNT: &str = "6000";
const CASH_OVER_SHORT_ACCOUNT: &str = "6200";

fn new_id() -> Result<String, AppError> {
    let mut b = [0_u8; 16];
    getrandom::fill(&mut b).map_err(|_| AppError::internal())?;
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    Ok(format!("{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        b[0],b[1],b[2],b[3],b[4],b[5],b[6],b[7],b[8],b[9],b[10],b[11],b[12],b[13],b[14],b[15]))
}

fn valid_uuid(value: &str) -> bool { value.len() == 36 }
fn valid_number(value: &str) -> bool { !value.trim().is_empty() && value.trim().len() <= 48 }
fn valid_method(value: &str) -> bool { matches!(value, "cash"|"bank_transfer"|"card"|"mobile"|"other") }

async fn account_id(tx: &mut Transaction<'_, sqlx::Sqlite>, code: &str) -> Result<String, sqlx::Error> {
    sqlx::query_scalar("SELECT id FROM financial_accounts WHERE code=? AND is_active=1")
        .bind(code).fetch_one(&mut **tx).await
}

pub(crate) struct JournalLine<'a> { pub(crate) code: &'a str, pub(crate) debit: i64, pub(crate) credit: i64, pub(crate) memo: &'a str }

pub(crate) async fn post_journal(
    tx: &mut Transaction<'_, sqlx::Sqlite>, entry_number: &str, source_type: &str,
    source_id: &str, description: &str, actor: &str, lines: &[JournalLine<'_>],
) -> Result<String, AppError> {
    if lines.len() < 2 { return Err(AppError::invalid_input()); }
    let mut debit_total: i64 = 0;
    let mut credit_total: i64 = 0;
    for line in lines {
        if line.debit < 0 || line.credit < 0 || (line.debit == 0) == (line.credit == 0) {
            return Err(AppError::invalid_input());
        }
        debit_total = debit_total.checked_add(line.debit).ok_or_else(AppError::invalid_input)?;
        credit_total = credit_total.checked_add(line.credit).ok_or_else(AppError::invalid_input)?;
    }
 if debit_total == 0 || debit_total != credit_total { return Err(AppError::invalid_input()); }
    let id = new_id()?;
    sqlx::query("INSERT INTO journal_entries(id,entry_number,source_type,source_id,description,status) VALUES(?,?,?,?,?,'draft')")
        .bind(&id).bind(entry_number.trim()).bind(source_type).bind(source_id).bind(description.trim())
        .execute(&mut **tx).await?;
    for line in lines {
        let aid = account_id(tx, line.code).await?;
        sqlx::query("INSERT INTO journal_lines(id,journal_entry_id,account_id,debit_minor,credit_minor,memo) VALUES(?,?,?,?,?,?)")
            .bind(new_id()?).bind(&id).bind(aid).bind(line.debit).bind(line.credit)
            .bind(line.memo).execute(&mut **tx).await?;
    }
    sqlx::query("UPDATE journal_entries SET status='posted',posted_by_user_id=?,posted_at_utc=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id=? AND status='draft'")
        .bind(actor).bind(&id).execute(&mut **tx).await?;
    Ok(id)
}

async fn fx_rate(conn: &mut SqliteConnection, currency: &str) -> Result<i64, AppError> {
    match currency {
        "DZD" => Ok(1_000_000),
        "EUR" | "USD" => sqlx::query_scalar(
            "SELECT rate_micros FROM fx_rates WHERE currency_code=? AND effective_at_utc<=strftime('%Y-%m-%dT%H:%M:%fZ','now') ORDER BY effective_at_utc DESC LIMIT 1"
        ).bind(currency).fetch_optional(conn).await?.ok_or_else(AppError::invalid_input),
        _ => Err(AppError::invalid_input()),
    }
}

fn convert_from_base(amount: i64, rate: i64) -> Result<i64, AppError> { if amount < 0 || rate <= 0 { return Err(AppError::invalid_input()); } let value=(amount as i128).checked_mul(1_000_000).ok_or_else(AppError::invalid_input)? / rate as i128; i64::try_from(value).map_err(|_|AppError::invalid_input()) }

fn convert_to_base(amount: i64, rate: i64) -> Result<i64, AppError> {
    if amount <= 0 || rate <= 0 { return Err(AppError::invalid_input()); }
    let value = (amount as i128).checked_mul(rate as i128).ok_or_else(AppError::invalid_input)? / 1_000_000;
    i64::try_from(value).map_err(|_| AppError::invalid_input())
}

async fn open_cash_session_id(tx: &mut Transaction<'_, sqlx::Sqlite>) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar("SELECT id FROM cash_register_sessions WHERE register_code='main' AND status='open'")
        .fetch_optional(&mut **tx).await
}

#[allow(clippy::too_many_arguments)]
async fn add_cash_tx(
    tx: &mut Transaction<'_, sqlx::Sqlite>, session_id: &str, kind: &str,
    amount: i64, source_type: &str, source_id: &str, note: Option<&str>, actor: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query("INSERT INTO cash_register_transactions(id,session_id,transaction_type,amount_minor,source_type,source_id,note,created_by_user_id) VALUES(?,?,?,?,?,?,?,?)")
        .bind(new_id().map_err(|_| sqlx::Error::Protocol("secure random unavailable".into()))?)
        .bind(session_id).bind(kind).bind(amount).bind(source_type).bind(source_id).bind(note).bind(actor)
        .execute(&mut **tx).await?;
    Ok(())
}

#[derive(Debug, Clone, Deserialize)]
pub struct PosSaleLineInput { pub inventory_item_id: String, pub quantity: i64 }
#[derive(Debug, Clone, Deserialize)]
pub struct PostPosSaleInput {
    pub operation_uuid: String, pub sale_number: String, pub invoice_number: String,
    pub customer_id: Option<String>, pub currency_code: String, pub discount_minor: i64,
    pub lines: Vec<PosSaleLineInput>,
}
#[derive(Debug, Clone, Serialize)]
pub struct PostedSale {
    pub sale_id: String, pub invoice_id: String, pub sale_number: String,
    pub invoice_number: String, pub subtotal_minor: i64, pub discount_minor: i64,
    pub total_minor: i64, pub base_total_minor: i64, pub currency_code: String,
}

#[tauri::command]
pub async fn post_pos_sale(
    startup: State<'_, AppStartupState>, token: String, input: PostPosSaleInput,
) -> Result<PostedSale, AppError> {
    let token = Zeroizing::new(token);
    if input.operation_uuid.len() < 16 || input.operation_uuid.len() > 80
        || !valid_number(&input.sale_number) || !valid_number(&input.invoice_number)
        || input.lines.is_empty() || input.lines.len() > 100 || input.discount_minor < 0
        || input.customer_id.as_ref().is_some_and(|v| !valid_uuid(v))
        || !matches!(input.currency_code.as_str(), "DZD"|"EUR"|"USD")
    { return Err(AppError::invalid_input()); }
    let database = startup.database().ok_or_else(AppError::database_unavailable)?;
    let mut op = database.acquire_operation().await?;
    let session = auth_service::require_permission(op.connection(), &token, "sales.create").await.map_err(AppError::from_auth)?;
    let rate = fx_rate(op.connection(), &input.currency_code).await?;
    let mut tx = op.connection().begin().await?;
    if let Some(existing) = sqlx::query("SELECT id,customer_id,sale_number,subtotal_minor,discount_minor,total_minor,base_total_minor,currency_code FROM sales WHERE operation_uuid=?")
        .bind(&input.operation_uuid).fetch_optional(&mut *tx).await? {
        let sale_id: String = existing.try_get("id")?;
        let invoice = sqlx::query("SELECT id,invoice_number FROM invoices WHERE sale_id=?").bind(&sale_id).fetch_one(&mut *tx).await?;
        let invoice_id:String=invoice.try_get("id")?;
        let existing_customer:Option<String>=existing.try_get("customer_id")?;
        let existing_sale_number:String=existing.try_get("sale_number")?;
        let existing_invoice_number:String=invoice.try_get("invoice_number")?;
        let existing_discount:i64=existing.try_get("discount_minor")?;
        let existing_currency:String=existing.try_get("currency_code")?;
        let mut existing_lines:Vec<(String,i64)>=sqlx::query_as("SELECT inventory_item_id,quantity FROM invoice_lines WHERE invoice_id=? ORDER BY inventory_item_id,quantity")
            .bind(&invoice_id).fetch_all(&mut *tx).await?;
        let mut requested_lines:Vec<(String,i64)>=input.lines.iter()
            .map(|line|(line.inventory_item_id.clone(),line.quantity)).collect();
        existing_lines.sort();
        requested_lines.sort();
        if existing_customer!=input.customer_id
            ||existing_sale_number!=input.sale_number.trim()
            ||existing_invoice_number!=input.invoice_number.trim()
            ||existing_discount!=input.discount_minor
            ||existing_currency!=input.currency_code
            ||existing_lines!=requested_lines
        {
            tx.rollback().await?;
            return Err(AppError::invalid_input());
        }
        let result = PostedSale { sale_id, invoice_id, sale_number: existing_sale_number,
            invoice_number: existing_invoice_number, subtotal_minor: existing.try_get("subtotal_minor")?,
            discount_minor: existing_discount, total_minor: existing.try_get("total_minor")?,
            base_total_minor: existing.try_get("base_total_minor")?, currency_code: existing_currency };
        tx.commit().await?;
        return Ok(result);
    }
 if let Some(cid) = input.customer_id.as_deref() {
        let active: Option<i64> = sqlx::query_scalar("SELECT 1 FROM customers WHERE id=? AND is_archived=0").bind(cid).fetch_optional(&mut *tx).await?;
        if active.is_none() { tx.rollback().await?; return Err(AppError::invalid_input()); }
    }
    let mut subtotal = 0_i64;
    let mut cogs = 0_i64;
    let mut snapshots: Vec<(String,String,String,i64,i64,i64)> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for line in &input.lines {
        if !valid_uuid(&line.inventory_item_id) || line.quantity <= 0 || !seen.insert(line.inventory_item_id.clone()) {
            tx.rollback().await?; return Err(AppError::invalid_input());
        }
        let item = sqlx::query("SELECT sku,name,quantity_on_hand,cost_minor,sale_price_minor,is_active FROM inventory_items WHERE id=?")
            .bind(&line.inventory_item_id).fetch_optional(&mut *tx).await?.ok_or_else(AppError::invalid_input)?;
        let stock: i64 = item.try_get("quantity_on_hand")?;
        let active: i64 = item.try_get("is_active")?;
        let price: i64 = item.try_get("sale_price_minor")?;
        let cost: i64 = item.try_get("cost_minor")?;
        if active != 1 || stock < line.quantity { tx.rollback().await?; return Err(AppError::invalid_input()); }
        let price_currency = convert_from_base(price, rate)?;
        let line_total = price_currency.checked_mul(line.quantity).ok_or_else(AppError::invalid_input)?;
        let line_cost = cost.checked_mul(line.quantity).ok_or_else(AppError::invalid_input)?;
        subtotal = subtotal.checked_add(line_total).ok_or_else(AppError::invalid_input)?;
        cogs = cogs.checked_add(line_cost).ok_or_else(AppError::invalid_input)?;
        snapshots.push((line.inventory_item_id.clone(),item.try_get("sku")?,item.try_get("name")?,line.quantity,price_currency,cost));
    }
 if input.discount_minor > subtotal { tx.rollback().await?; return Err(AppError::invalid_input()); }
    let total = subtotal.checked_sub(input.discount_minor).ok_or_else(AppError::invalid_input)?;
    if total <= 0 { tx.rollback().await?; return Err(AppError::invalid_input()); }
    let base_total = convert_to_base(total,rate)?;
    let sale_id = new_id()?; let invoice_id = new_id()?;
    sqlx::query("INSERT INTO sales(id,operation_uuid,customer_id,sale_number,currency_code,fx_rate_micros,subtotal_minor,discount_minor,total_minor,base_total_minor,created_by_user_id) VALUES(?,?,?,?,?,?,?,?,?,?,?)")
        .bind(&sale_id).bind(&input.operation_uuid).bind(input.customer_id.as_deref()).bind(input.sale_number.trim())
        .bind(&input.currency_code).bind(rate).bind(subtotal).bind(input.discount_minor).bind(total).bind(base_total).bind(&session.user.id)
        .execute(&mut *tx).await?;
    sqlx::query("INSERT INTO invoices(id,invoice_number,sale_id,customer_id,currency_code,fx_rate_micros,subtotal_minor,discount_minor,total_minor,base_total_minor,issued_by_user_id) VALUES(?,?,?,?,?,?,?,?,?,?,?)")
        .bind(&invoice_id).bind(input.invoice_number.trim()).bind(&sale_id).bind(input.customer_id.as_deref())
        .bind(&input.currency_code).bind(rate).bind(subtotal).bind(input.discount_minor).bind(total).bind(base_total).bind(&session.user.id)
        .execute(&mut *tx).await?;
    for (item_id,sku,name,qty,price,cost) in snapshots {
        let line_id = new_id()?;
        let line_total = price.checked_mul(qty).ok_or_else(AppError::invalid_input)?;
        let base_line = convert_to_base(line_total,rate)?;
        sqlx::query("INSERT INTO invoice_lines(id,invoice_id,inventory_item_id,sku_snapshot,name_snapshot,quantity,unit_price_minor,unit_cost_minor,line_total_minor,base_line_total_minor) VALUES(?,?,?,?,?,?,?,?,?,?)")
            .bind(&line_id).bind(&invoice_id).bind(&item_id).bind(&sku).bind(&name).bind(qty).bind(price).bind(cost).bind(line_total).bind(base_line)
            .execute(&mut *tx).await?;
        sqlx::query("INSERT INTO inventory_movements(id,inventory_item_id,quantity_delta,movement_type,reference_type,reference_id,unit_cost_minor,note,created_by_user_id) VALUES(?,?,?,'sale','invoice_line',?,?,'POS sale',?)")
            .bind(new_id()?).bind(&item_id).bind(-qty).bind(&line_id).bind(cost).bind(&session.user.id)
            .execute(&mut *tx).await?;
    }
    sqlx::query("UPDATE invoices SET status='issued' WHERE id=? AND status='draft'").bind(&invoice_id).execute(&mut *tx).await?;
    let mut lines = vec![
        JournalLine { code: AR_ACCOUNT, debit: base_total, credit: 0, memo: "Invoice receivable" },
        JournalLine { code: REVENUE_ACCOUNT, debit: 0, credit: base_total, memo: "Sales revenue" },
    ];
    if cogs > 0 {
        let base_cogs = cogs;
        lines.push(JournalLine { code: COGS_ACCOUNT, debit: base_cogs, credit: 0, memo: "Cost of goods sold" });
        lines.push(JournalLine { code: INVENTORY_ACCOUNT, debit: 0, credit: base_cogs, memo: "Inventory issued" });
    }
    post_journal(&mut tx,&format!("J-SALE-{}",sale_id), "sale",&sale_id,"POS sale posting",&session.user.id,&lines).await?;
    auth_service::insert_audit(&mut tx,Some(&session.user.id),None,"sales.pos.post","sale",Some(&sale_id),"success",None).await?;
    tx.commit().await?;
    Ok(PostedSale { sale_id, invoice_id, sale_number: input.sale_number, invoice_number: input.invoice_number,
        subtotal_minor: subtotal, discount_minor: input.discount_minor,total_minor: total,base_total_minor: base_total,currency_code: input.currency_code })
}

#[derive(Debug, Clone, Serialize)]
pub struct InvoiceRecord {
    pub id: String, pub invoice_number: String, pub sale_number: String, pub customer_id: Option<String>,
    pub customer_name: Option<String>, pub currency_code: String, pub total_minor: i64,
    pub base_total_minor: i64, pub paid_base_minor: i64, pub credited_base_minor: i64,
    pub balance_base_minor: i64, pub issued_at_utc: String,
}
#[tauri::command]
pub async fn list_invoices(startup: State<'_,AppStartupState>,token:String,limit:i64,offset:i64)->Result<Vec<InvoiceRecord>,AppError>{
    let token=Zeroizing::new(token); if !(1..=100).contains(&limit)||offset<0{return Err(AppError::invalid_input());}
    let db=startup.database().ok_or_else(AppError::database_unavailable)?;let mut op=db.acquire_operation().await?;
    auth_service::require_permission(op.connection(),&token,"sales.read").await.map_err(AppError::from_auth)?;
    let rows=sqlx::query("SELECT i.id,i.invoice_number,s.sale_number,i.customer_id,c.full_name AS customer_name,i.currency_code,i.total_minor,i.base_total_minor,i.issued_at_utc,COALESCE((SELECT SUM(pa.amount_base_minor) FROM payment_allocations pa JOIN payments p ON p.id=pa.payment_id WHERE pa.invoice_id=i.id),0) AS paid,COALESCE((SELECT SUM(cn.base_amount_minor) FROM credit_notes cn WHERE cn.invoice_id=i.id),0) AS credited FROM invoices i JOIN sales s ON s.id=i.sale_id LEFT JOIN customers c ON c.id=i.customer_id ORDER BY i.issued_at_utc DESC LIMIT ? OFFSET ?")
        .bind(limit).bind(offset).fetch_all(op.connection()).await?;
    rows.into_iter().map(|r|{let total:i64=r.try_get("base_total_minor")?;let paid:i64=r.try_get("paid")?;let credited:i64=r.try_get("credited")?;
        Ok(InvoiceRecord{id:r.try_get("id")?,invoice_number:r.try_get("invoice_number")?,sale_number:r.try_get("sale_number")?,customer_id:r.try_get("customer_id")?,customer_name:r.try_get("customer_name")?,currency_code:r.try_get("currency_code")?,total_minor:r.try_get("total_minor")?,base_total_minor:total,paid_base_minor:paid,credited_base_minor:credited,balance_base_minor:total.saturating_sub(paid).saturating_sub(credited),issued_at_utc:r.try_get("issued_at_utc")?})})
        .collect::<Result<Vec<_>,sqlx::Error>>().map_err(AppError::from)
}

#[derive(Debug,Clone,Deserialize)]
pub struct PaymentAllocationInput{pub invoice_id:String,pub amount_base_minor:i64}
#[derive(Debug,Clone,Deserialize)]
pub struct RecordPaymentInput{
 pub operation_uuid:String,pub payment_number:String,pub customer_id:Option<String>,pub currency_code:String,
 pub amount_minor:i64,pub method:String,pub reference_text:Option<String>,pub allocations:Vec<PaymentAllocationInput>,
}
#[derive(Debug,Clone,Serialize)]
pub struct PaymentRecord{pub id:String,pub payment_number:String,pub amount_minor:i64,pub base_amount_minor:i64,pub currency_code:String,pub method:String,pub unallocated_base_minor:i64}
#[tauri::command]
pub async fn record_payment(startup:State<'_,AppStartupState>,token:String,input:RecordPaymentInput)->Result<PaymentRecord,AppError>{
 let token=Zeroizing::new(token);
 if input.operation_uuid.len()<16||input.operation_uuid.len()>80||!valid_number(&input.payment_number)||input.amount_minor<=0
 ||!matches!(input.currency_code.as_str(),"DZD"|"EUR"|"USD")||!valid_method(&input.method)||input.allocations.len()>100
 ||input.reference_text.as_ref().is_some_and(|v|v.len()>160)||input.customer_id.as_ref().is_some_and(|v|!valid_uuid(v)){return Err(AppError::invalid_input());}
 let db=startup.database().ok_or_else(AppError::database_unavailable)?;let mut op=db.acquire_operation().await?;
 let session=auth_service::require_permission(op.connection(),&token,"payments.manage").await.map_err(AppError::from_auth)?;
 let rate=fx_rate(op.connection(),&input.currency_code).await?;let base=convert_to_base(input.amount_minor,rate)?;
 let mut tx=op.connection().begin().await?;
 if let Some(existing)=sqlx::query("SELECT id,payment_number,customer_id,amount_minor,base_amount_minor,currency_code,method,reference_text FROM payments WHERE operation_uuid=?").bind(&input.operation_uuid).fetch_optional(&mut *tx).await?{
  let id:String=existing.try_get("id")?;let existing_number:String=existing.try_get("payment_number")?;let existing_customer:Option<String>=existing.try_get("customer_id")?;
  let existing_amount:i64=existing.try_get("amount_minor")?;let existing_currency:String=existing.try_get("currency_code")?;let existing_method:String=existing.try_get("method")?;
  let existing_reference:Option<String>=existing.try_get("reference_text")?;
  let mut existing_allocations:Vec<(String,i64)>=sqlx::query_as("SELECT invoice_id,amount_base_minor FROM payment_allocations WHERE payment_id=? ORDER BY invoice_id,amount_base_minor")
      .bind(&id).fetch_all(&mut *tx).await?;
  let mut requested_allocations:Vec<(String,i64)>=input.allocations.iter()
      .map(|allocation|(allocation.invoice_id.clone(),allocation.amount_base_minor)).collect();
  existing_allocations.sort();
  requested_allocations.sort();
  if existing_number!=input.payment_number.trim()
      ||existing_customer!=input.customer_id
      ||existing_amount!=input.amount_minor
      ||existing_currency!=input.currency_code
      ||existing_method!=input.method
      ||existing_reference!=input.reference_text
      ||existing_allocations!=requested_allocations
  {tx.rollback().await?;return Err(AppError::invalid_input());}
  let existing_base:i64=existing.try_get("base_amount_minor")?;let allocated:i64=sqlx::query_scalar("SELECT COALESCE(SUM(amount_base_minor),0) FROM payment_allocations WHERE payment_id=?").bind(&id).fetch_one(&mut *tx).await?;
  let refunded:i64=sqlx::query_scalar("SELECT COALESCE(SUM(amount_base_minor),0) FROM payment_refunds WHERE payment_id=?").bind(&id).fetch_one(&mut *tx).await?;
  let record=PaymentRecord{id,payment_number:existing_number,amount_minor:existing_amount,base_amount_minor:existing_base,currency_code:existing_currency,method:existing_method,unallocated_base_minor:existing_base.saturating_sub(allocated).saturating_sub(refunded)};
  tx.commit().await?;return Ok(record);
 }
 let cash_session=if input.method=="cash"{Some(open_cash_session_id(&mut tx).await?.ok_or_else(AppError::invalid_input)?)}else{None};
 let mut allocated=0_i64;
 for a in &input.allocations{
  if !valid_uuid(&a.invoice_id)||a.amount_base_minor<=0{tx.rollback().await?;return Err(AppError::invalid_input());}
  allocated=allocated.checked_add(a.amount_base_minor).ok_or_else(AppError::invalid_input)?;
  let inv=sqlx::query("SELECT customer_id,base_total_minor FROM invoices WHERE id=?").bind(&a.invoice_id).fetch_optional(&mut *tx).await?.ok_or_else(AppError::invalid_input)?;
  let invoice_customer:Option<String>=inv.try_get("customer_id")?;let invoice_total:i64=inv.try_get("base_total_minor")?;
  if input.customer_id!=invoice_customer {tx.rollback().await?;return Err(AppError::invalid_input());}
  let credited:i64=sqlx::query_scalar("SELECT COALESCE(SUM(base_amount_minor),0) FROM credit_notes WHERE invoice_id=?").bind(&a.invoice_id).fetch_one(&mut *tx).await?;
  let paid:i64=sqlx::query_scalar("SELECT COALESCE(SUM(amount_base_minor),0) FROM payment_allocations WHERE invoice_id=?").bind(&a.invoice_id).fetch_one(&mut *tx).await?;
  if a.amount_base_minor>invoice_total.saturating_sub(credited).saturating_sub(paid){tx.rollback().await?;return Err(AppError::invalid_input());}
 }
 if allocated>base{tx.rollback().await?;return Err(AppError::invalid_input());}
 let id=new_id()?;
 sqlx::query("INSERT INTO payments(id,operation_uuid,payment_number,customer_id,currency_code,fx_rate_micros,amount_minor,base_amount_minor,method,reference_text,cash_session_id,created_by_user_id) VALUES(?,?,?,?,?,?,?,?,?,?,?,?)")
 .bind(&id).bind(&input.operation_uuid).bind(input.payment_number.trim()).bind(input.customer_id.as_deref()).bind(&input.currency_code).bind(rate).bind(input.amount_minor).bind(base).bind(&input.method).bind(input.reference_text.as_deref()).bind(cash_session.as_deref()).bind(&session.user.id).execute(&mut *tx).await?;
 for a in &input.allocations{sqlx::query("INSERT INTO payment_allocations(id,payment_id,invoice_id,amount_base_minor) VALUES(?,?,?,?)").bind(new_id()?).bind(&id).bind(&a.invoice_id).bind(a.amount_base_minor).execute(&mut *tx).await?;}
 sqlx::query("UPDATE payments SET status='posted' WHERE id=? AND status='draft'").bind(&id).execute(&mut *tx).await?;
 let cash_code=if input.method=="cash"{CASH_ACCOUNT}else{BANK_ACCOUNT};
 let unallocated=base-allocated;
 if unallocated>0 && input.customer_id.is_none(){tx.rollback().await?;return Err(AppError::invalid_input());}
 let mut jl=vec![JournalLine{code:cash_code,debit:base,credit:0,memo:"Payment received"}];
 if allocated>0{jl.push(JournalLine{code:AR_ACCOUNT,debit:0,credit:allocated,memo:"Invoice settlement"});}
 if unallocated>0{jl.push(JournalLine{code:CUSTOMER_ADVANCE_ACCOUNT,debit:0,credit:unallocated,memo:"Unallocated customer credit"});}
 post_journal(&mut tx,&format!("J-PAY-{}",id),"payment",&id,"Customer payment",&session.user.id,&jl).await?;
 if let Some(sid)=cash_session.as_deref(){add_cash_tx(&mut tx,sid,"cash_in",base,"payment",&id,None,&session.user.id).await?;}
 if input.method!="cash"{sqlx::query("INSERT INTO bank_transactions(id,transaction_number,direction,amount_minor,description,reference_text,created_by_user_id) VALUES(?,?,'in',?,?,?,?)").bind(new_id()?).bind(format!("BT-{}",id)).bind(base).bind("Customer payment").bind(input.reference_text.as_deref()).bind(&session.user.id).execute(&mut *tx).await?;}
 auth_service::insert_audit(&mut tx,Some(&session.user.id),None,"payments.post","payment",Some(&id),"success",None).await?;
 tx.commit().await?;Ok(PaymentRecord{id,payment_number:input.payment_number,amount_minor:input.amount_minor,base_amount_minor:base,currency_code:input.currency_code,method:input.method,unallocated_base_minor:unallocated})
}

#[tauri::command]
pub async fn open_cash_register(startup:State<'_,AppStartupState>,token:String,opening_cash_minor:i64)->Result<String,AppError>{
 let token=Zeroizing::new(token);if opening_cash_minor<0{return Err(AppError::invalid_input());}
 let db=startup.database().ok_or_else(AppError::database_unavailable)?;let mut op=db.acquire_operation().await?;
 let s=auth_service::require_permission(op.connection(),&token,"cash.manage").await.map_err(AppError::from_auth)?;
 let mut tx=op.connection().begin().await?;let id=new_id()?;
 sqlx::query("INSERT INTO cash_register_sessions(id,opened_by_user_id,opening_cash_minor) VALUES(?,?,?)").bind(&id).bind(&s.user.id).bind(opening_cash_minor).execute(&mut *tx).await?;
 if opening_cash_minor>0{add_cash_tx(&mut tx,&id,"opening",opening_cash_minor,"cash_session",&id,None,&s.user.id).await?;}
 auth_service::insert_audit(&mut tx,Some(&s.user.id),None,"cash.session.open","cash_session",Some(&id),"success",None).await?;
 tx.commit().await?;Ok(id)
}

#[derive(Debug,Clone,Serialize)]
pub struct CashSessionRecord{pub id:String,pub opened_at_utc:String,pub opening_cash_minor:i64,pub expected_cash_minor:i64,pub version:i64,pub status:String}
#[tauri::command]
pub async fn get_open_cash_register(startup:State<'_,AppStartupState>,token:String)->Result<Option<CashSessionRecord>,AppError>{
 let token=Zeroizing::new(token);let db=startup.database().ok_or_else(AppError::database_unavailable)?;let mut op=db.acquire_operation().await?;
 auth_service::require_permission(op.connection(),&token,"cash.read").await.map_err(AppError::from_auth)?;
 let row=sqlx::query("SELECT s.id,s.opened_at_utc,s.opening_cash_minor,s.status,s.version,s.opening_cash_minor+COALESCE(SUM(CASE WHEN t.transaction_type='cash_in' THEN t.amount_minor WHEN t.transaction_type='cash_out' THEN -t.amount_minor ELSE 0 END),0) AS expected FROM cash_register_sessions s LEFT JOIN cash_register_transactions t ON t.session_id=s.id WHERE s.register_code='main' AND s.status='open' GROUP BY s.id").fetch_optional(op.connection()).await?;
 match row {
  Some(r) => Ok(Some(CashSessionRecord{id:r.try_get("id")?,opened_at_utc:r.try_get("opened_at_utc")?,opening_cash_minor:r.try_get("opening_cash_minor")?,expected_cash_minor:r.try_get("expected")?,version:r.try_get("version")?,status:r.try_get("status")?})),
  None => Ok(None),
 }
}
#[tauri::command]
pub async fn close_cash_register(startup:State<'_,AppStartupState>,token:String,session_id:String,expected_version:i64,actual_cash_minor:i64)->Result<i64,AppError>{
 let token=Zeroizing::new(token);if !valid_uuid(&session_id)||expected_version<1||actual_cash_minor<0{return Err(AppError::invalid_input());}
 let db=startup.database().ok_or_else(AppError::database_unavailable)?;let mut op=db.acquire_operation().await?;
 let s=auth_service::require_permission(op.connection(),&token,"cash.manage").await.map_err(AppError::from_auth)?;
 let mut tx=op.connection().begin().await?;
 let row=sqlx::query("SELECT opening_cash_minor,version FROM cash_register_sessions WHERE id=? AND status='open'").bind(&session_id).fetch_optional(&mut *tx).await?.ok_or_else(AppError::invalid_input)?;
 let opening:i64=row.try_get("opening_cash_minor")?;let version:i64=row.try_get("version")?;if version!=expected_version{tx.rollback().await?;return Err(AppError::invalid_input());}
 let delta:i64=sqlx::query_scalar("SELECT COALESCE(SUM(CASE WHEN transaction_type='cash_in' THEN amount_minor WHEN transaction_type='cash_out' THEN -amount_minor ELSE 0 END),0) FROM cash_register_transactions WHERE session_id=?").bind(&session_id).fetch_one(&mut *tx).await?;
 let expected=opening.checked_add(delta).ok_or_else(AppError::invalid_input)?;if expected<0{tx.rollback().await?;return Err(AppError::invalid_input());}
 let difference=actual_cash_minor.checked_sub(expected).ok_or_else(AppError::invalid_input)?;
 if difference!=0{
  let adjustment=difference.checked_abs().ok_or_else(AppError::invalid_input)?;
  let note=if difference>0{"Cash overage at close"}else{"Cash shortage at close"};
  add_cash_tx(&mut tx,&session_id,"adjustment",adjustment,"cash_session_adjustment",&session_id,Some(note),&s.user.id).await?;
  let lines=if difference>0{
   vec![JournalLine{code:CASH_ACCOUNT,debit:adjustment,credit:0,memo:"Cash overage"},JournalLine{code:CASH_OVER_SHORT_ACCOUNT,debit:0,credit:adjustment,memo:"Cash overage offset"}]
  }else{
   vec![JournalLine{code:CASH_OVER_SHORT_ACCOUNT,debit:adjustment,credit:0,memo:"Cash shortage"},JournalLine{code:CASH_ACCOUNT,debit:0,credit:adjustment,memo:"Cash shortage offset"}]
  };
  post_journal(&mut tx,&format!("J-CASH-CLOSE-{}",session_id),"cash_session_close",&session_id,"Cash register over/short adjustment",&s.user.id,&lines).await?;
 }
 sqlx::query("UPDATE cash_register_sessions SET status='closed',closed_by_user_id=?,closed_at_utc=strftime('%Y-%m-%dT%H:%M:%fZ','now'),expected_cash_minor=?,actual_cash_minor=?,difference_minor=?,version=version+1 WHERE id=? AND status='open' AND version=?")
 .bind(&s.user.id).bind(expected).bind(actual_cash_minor).bind(difference).bind(&session_id).bind(expected_version).execute(&mut *tx).await?;
 auth_service::insert_audit(&mut tx,Some(&s.user.id),None,"cash.session.close","cash_session",Some(&session_id),"success",None).await?;
 tx.commit().await?;Ok(expected)
}

#[derive(Debug,Clone,Deserialize)]
pub struct CreateExpenseInput{pub operation_uuid:String,pub expense_number:String,pub category:String,pub description:String,pub amount_minor:i64,pub method:String,pub reference_text:Option<String>}
#[tauri::command]
pub async fn create_expense(startup:State<'_,AppStartupState>,token:String,input:CreateExpenseInput)->Result<String,AppError>{
 let token=Zeroizing::new(token);if input.operation_uuid.len()<16||input.operation_uuid.len()>80||!valid_number(&input.expense_number)||input.category.trim().is_empty()||input.category.len()>80||input.description.trim().is_empty()||input.description.len()>500||input.amount_minor<=0||!valid_method(&input.method){return Err(AppError::invalid_input());}
 let db=startup.database().ok_or_else(AppError::database_unavailable)?;let mut op=db.acquire_operation().await?;
 let s=auth_service::require_permission(op.connection(),&token,"expenses.manage").await.map_err(AppError::from_auth)?;
 let mut tx=op.connection().begin().await?;
 if let Some(existing)=sqlx::query("SELECT id,expense_number,category,description,amount_minor,method,reference_text FROM expenses WHERE operation_uuid=?").bind(&input.operation_uuid).fetch_optional(&mut *tx).await?{
  let id:String=existing.try_get("id")?;
  let number:String=existing.try_get("expense_number")?;
  let category:String=existing.try_get("category")?;
  let description:String=existing.try_get("description")?;
  let amount:i64=existing.try_get("amount_minor")?;
  let method:String=existing.try_get("method")?;
  let reference:Option<String>=existing.try_get("reference_text")?;
  if number!=input.expense_number.trim()||category!=input.category.trim()
      ||description!=input.description.trim()||amount!=input.amount_minor
      ||method!=input.method||reference!=input.reference_text{
   tx.rollback().await?;return Err(AppError::invalid_input());
  }
  tx.commit().await?;return Ok(id);
 }
 let cash=if input.method=="cash"{Some(open_cash_session_id(&mut tx).await?.ok_or_else(AppError::invalid_input)?)}else{None};let id=new_id()?;
 sqlx::query("INSERT INTO expenses(id,operation_uuid,expense_number,category,description,amount_minor,method,cash_session_id,reference_text,created_by_user_id) VALUES(?,?,?,?,?,?,?,?,?,?)")
 .bind(&id).bind(&input.operation_uuid).bind(input.expense_number.trim()).bind(input.category.trim()).bind(input.description.trim()).bind(input.amount_minor).bind(&input.method).bind(cash.as_deref()).bind(input.reference_text.as_deref()).bind(&s.user.id).execute(&mut *tx).await?;
 let code=if input.method=="cash"{CASH_ACCOUNT}else{BANK_ACCOUNT};
 post_journal(&mut tx,&format!("J-EXP-{}",id),"expense",&id,&input.description,&s.user.id,&[
 JournalLine{code:EXPENSE_ACCOUNT,debit:input.amount_minor,credit:0,memo:"Operating expense"},
 JournalLine{code,debit:0,credit:input.amount_minor,memo:"Expense settlement"}]).await?;
 if let Some(sid)=cash.as_deref(){add_cash_tx(&mut tx,sid,"cash_out",input.amount_minor,"expense",&id,Some(&input.description),&s.user.id).await?;}
 if input.method!="cash"{sqlx::query("INSERT INTO bank_transactions(id,transaction_number,direction,amount_minor,description,reference_text,created_by_user_id) VALUES(?,?,'out',?,?,?,?)").bind(new_id()?).bind(format!("BT-{}",id)).bind(input.amount_minor).bind(&input.description).bind(input.reference_text.as_deref()).bind(&s.user.id).execute(&mut *tx).await?;}
 auth_service::insert_audit(&mut tx,Some(&s.user.id),None,"expenses.post","expense",Some(&id),"success",None).await?;
 tx.commit().await?;Ok(id)
}

#[derive(Debug,Clone,Deserialize)]
pub struct CreateFxRateInput{pub currency_code:String,pub effective_at_utc:String,pub rate_micros:i64,pub source_note:Option<String>}
#[tauri::command]
pub async fn create_fx_rate(startup:State<'_,AppStartupState>,token:String,input:CreateFxRateInput)->Result<(),AppError>{
 let token=Zeroizing::new(token);if !matches!(input.currency_code.as_str(),"EUR"|"USD")||input.rate_micros<=0||input.effective_at_utc.len()<20||input.effective_at_utc.len()>32||input.source_note.as_ref().is_some_and(|v|v.len()>240){return Err(AppError::invalid_input());}
 let db=startup.database().ok_or_else(AppError::database_unavailable)?;let mut op=db.acquire_operation().await?;
 let s=auth_service::require_permission(op.connection(),&token,"fx.manage").await.map_err(AppError::from_auth)?;
 let mut tx=op.connection().begin().await?;sqlx::query("INSERT INTO fx_rates(id,currency_code,effective_at_utc,rate_micros,source_note,created_by_user_id) VALUES(?,?,?,?,?,?)")
 .bind(new_id()?).bind(&input.currency_code).bind(&input.effective_at_utc).bind(input.rate_micros).bind(input.source_note.as_deref()).bind(&s.user.id).execute(&mut *tx).await?;
 auth_service::insert_audit(&mut tx,Some(&s.user.id),None,"finance.fx_rate.create","fx_rate",None,"success",None).await?;tx.commit().await?;Ok(())
}

#[derive(Debug,Clone,Serialize)]
pub struct FinanceSummary{pub sales_base_minor:i64,pub payments_base_minor:i64,pub receivables_base_minor:i64,pub payables_base_minor:i64,pub expenses_minor:i64,pub refunds_base_minor:i64}
#[tauri::command]
pub async fn get_finance_summary(startup:State<'_,AppStartupState>,token:String)->Result<FinanceSummary,AppError>{
 let token=Zeroizing::new(token);let db=startup.database().ok_or_else(AppError::database_unavailable)?;let mut op=db.acquire_operation().await?;
 auth_service::require_permission(op.connection(),&token,"reports.read").await.map_err(AppError::from_auth)?;
 let sales:i64=sqlx::query_scalar("SELECT COALESCE(SUM(base_total_minor),0) FROM sales WHERE status='posted'").fetch_one(op.connection()).await?;
 let payments:i64=sqlx::query_scalar("SELECT COALESCE(SUM(base_amount_minor),0) FROM payments").fetch_one(op.connection()).await?;
 let receivables:i64=sqlx::query_scalar("SELECT COALESCE(SUM(i.base_total_minor-COALESCE(p.paid,0)-COALESCE(c.credited,0)),0) FROM invoices i LEFT JOIN (SELECT invoice_id,SUM(amount_base_minor) paid FROM payment_allocations GROUP BY invoice_id) p ON p.invoice_id=i.id LEFT JOIN (SELECT invoice_id,SUM(base_amount_minor) credited FROM credit_notes GROUP BY invoice_id) c ON c.invoice_id=i.id").fetch_one(op.connection()).await?;
 let payables:i64=sqlx::query_scalar("SELECT COALESCE(SUM(b.base_total_minor-COALESCE(p.paid,0)-COALESCE(c.credited,0)-COALESCE(a.applied,0)),0) FROM supplier_bills b LEFT JOIN (SELECT supplier_bill_id,SUM(amount_base_minor) paid FROM supplier_payment_allocations GROUP BY supplier_bill_id) p ON p.supplier_bill_id=b.id LEFT JOIN (SELECT supplier_bill_id,SUM(base_total_minor) credited FROM supplier_credit_notes WHERE status='posted' GROUP BY supplier_bill_id) c ON c.supplier_bill_id=b.id LEFT JOIN (SELECT supplier_bill_id,SUM(amount_base_minor) applied FROM supplier_credit_allocations GROUP BY supplier_bill_id) a ON a.supplier_bill_id=b.id WHERE b.status<>'cancelled'").fetch_one(op.connection()).await?;
 let expenses:i64=sqlx::query_scalar("SELECT COALESCE(SUM(amount_minor),0) FROM expenses").fetch_one(op.connection()).await?;
 let refunds:i64=sqlx::query_scalar("SELECT COALESCE(SUM(amount_base_minor),0) FROM payment_refunds").fetch_one(op.connection()).await?;
 Ok(FinanceSummary{sales_base_minor:sales,payments_base_minor:payments,receivables_base_minor:receivables,payables_base_minor:payables,expenses_minor:expenses,refunds_base_minor:refunds})
}

#[derive(Debug, Clone, Deserialize)]
pub struct SupplierBillReceiptLineInput {
    pub purchase_receipt_line_id: String,
    pub invoiced_quantity: i64,
}

#[derive(Debug, Clone)]
struct PreparedSupplierBillLine {
    receipt_line_id: String,
    purchase_order_line_id: String,
    quantity: i64,
    inventory_item_id: String,
    sku_snapshot: String,
    name_snapshot: String,
    unit_cost_minor: i64,
    amount_minor: i64,
    base_amount_minor: i64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CreateSupplierBillInput {
    pub bill_number: String,
    pub supplier_id: String,
    pub purchase_order_id: Option<String>,
    pub currency_code: String,
    pub total_minor: i64,
    pub due_at_utc: Option<String>,
    pub description: String,
    #[serde(default)]
    pub lines: Option<Vec<SupplierBillReceiptLineInput>>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SupplierBillableReceiptLineRecord {
    pub purchase_receipt_line_id: String,
    pub receipt_number: String,
    pub purchase_order_line_id: String,
    pub sku_snapshot: String,
    pub name_snapshot: String,
    pub received_quantity: i64,
    pub invoiced_quantity: i64,
    pub returned_quantity: i64,
    pub remaining_quantity: i64,
    pub unit_cost_minor: i64,
}

fn supplier_bill_fits_received_value(
    received_value: i64,
    already_billed: i64,
    requested_base_value: i64,
) -> bool {
    received_value > 0
        && already_billed >= 0
        && requested_base_value > 0
        && received_value.checked_sub(already_billed)
            .is_some_and(|remaining| requested_base_value <= remaining)
}

#[tauri::command]
pub async fn list_supplier_billable_receipt_lines(
    startup: State<'_, AppStartupState>,
    token: String,
    purchase_order_id: String,
) -> Result<Vec<SupplierBillableReceiptLineRecord>, AppError> {
    let token = Zeroizing::new(token);
    if !valid_uuid(&purchase_order_id) {
        return Err(AppError::invalid_input());
    }
    let database = startup.database().ok_or_else(AppError::database_unavailable)?;
    let mut operation = database.acquire_operation().await?;
    auth_service::require_permission(operation.connection(), &token, "purchasing.read")
        .await.map_err(AppError::from_auth)?;
    let rows = sqlx::query(
        "SELECT prl.id AS purchase_receipt_line_id, pr.receipt_number,
                prl.purchase_order_line_id, pol.sku_snapshot, pol.name_snapshot,
                prl.received_quantity,
                COALESCE((SELECT SUM(sbl.invoiced_quantity)
                          FROM supplier_bill_lines sbl
                          JOIN supplier_bills sb ON sb.id=sbl.bill_id
                          WHERE sbl.purchase_receipt_line_id=prl.id
                            AND sb.status<>'cancelled'),0) AS invoiced_quantity,
                COALESCE((SELECT SUM(srl.returned_quantity)
                          FROM supplier_return_lines srl
                          JOIN supplier_returns sr ON sr.id=srl.supplier_return_id
                          WHERE srl.purchase_receipt_line_id=prl.id
                            AND sr.status='posted'),0) AS returned_quantity,
                prl.unit_cost_minor
         FROM purchase_receipt_lines prl
         JOIN purchase_receipts pr ON pr.id=prl.receipt_id
         JOIN purchase_order_lines pol ON pol.id=prl.purchase_order_line_id
         WHERE pr.purchase_order_id=? AND pr.status='posted'
         ORDER BY pr.received_at_utc, pr.receipt_number, pol.name_snapshot, prl.id"
    ).bind(&purchase_order_id).fetch_all(operation.connection()).await?;
    rows.into_iter().map(|row| {
        let received: i64 = row.try_get("received_quantity")?;
        let invoiced: i64 = row.try_get("invoiced_quantity")?;
        let returned: i64 = row.try_get("returned_quantity")?;
        Ok(SupplierBillableReceiptLineRecord {
            purchase_receipt_line_id: row.try_get("purchase_receipt_line_id")?,
            receipt_number: row.try_get("receipt_number")?,
            purchase_order_line_id: row.try_get("purchase_order_line_id")?,
            sku_snapshot: row.try_get("sku_snapshot")?,
            name_snapshot: row.try_get("name_snapshot")?,
            received_quantity: received,
            invoiced_quantity: invoiced,
            returned_quantity: returned,
            remaining_quantity: received.saturating_sub(invoiced).saturating_sub(returned),
            unit_cost_minor: row.try_get("unit_cost_minor")?,
        })
    }).collect::<Result<Vec<_>, sqlx::Error>>().map_err(AppError::from)
}

#[tauri::command]
pub async fn create_supplier_bill(
    startup: State<'_, AppStartupState>,
    token: String,
    input: CreateSupplierBillInput,
) -> Result<String, AppError> {
    let token = Zeroizing::new(token);
    if !valid_number(&input.bill_number)
        || !valid_uuid(&input.supplier_id)
        || input.total_minor <= 0
        || !matches!(input.currency_code.as_str(), "DZD" | "EUR" | "USD")
        || input.description.trim().is_empty()
        || input.description.len() > 240
        || input.purchase_order_id.as_ref().is_some_and(|value| !valid_uuid(value))
        || input.due_at_utc.as_ref().is_some_and(|value| value.len() > 32)
        || input.lines.as_ref().is_some_and(|lines| lines.is_empty() || lines.len() > 200)
    {
        return Err(AppError::invalid_input());
    }

    let database = startup.database().ok_or_else(AppError::database_unavailable)?;
    let mut operation = database.acquire_operation().await?;
    let session = auth_service::require_permission(
        operation.connection(), &token, "supplier_payables.manage",
    ).await.map_err(AppError::from_auth)?;
    let rate = fx_rate(operation.connection(), &input.currency_code).await?;
    let base_total = convert_to_base(input.total_minor, rate)?;
    let mut tx = operation.connection().begin().await?;

    let active: Option<i64> = sqlx::query_scalar(
        "SELECT is_active FROM suppliers WHERE id=?",
    ).bind(&input.supplier_id).fetch_optional(&mut *tx).await?;
    if active != Some(1) {
        tx.rollback().await?;
        return Err(AppError::invalid_input());
    }

    let mut prepared_lines: Vec<PreparedSupplierBillLine> = Vec::new();
    if let Some(purchase_order_id) = input.purchase_order_id.as_deref() {
        let order = sqlx::query(
            "SELECT supplier_id,status FROM purchase_orders WHERE id=?",
        ).bind(purchase_order_id).fetch_optional(&mut *tx).await?;
        let Some(order) = order else {
            tx.rollback().await?;
            return Err(AppError::invalid_input());
        };
        let order_supplier: String = order.try_get("supplier_id")?;
        let order_status: String = order.try_get("status")?;
        if order_supplier != input.supplier_id
            || !matches!(order_status.as_str(), "partially_received" | "received")
        {
            tx.rollback().await?;
            return Err(AppError::invalid_input());
        }

        if let Some(lines) = input.lines.as_ref() {
            // Purchase-order receipt costs are stored in the base DZD currency.
            if input.currency_code != "DZD" {
                tx.rollback().await?;
                return Err(AppError::invalid_input());
            }
            let mut seen = std::collections::HashSet::new();
            let mut line_total = 0_i64;
            let mut line_base_total = 0_i64;
            let mut line_base_values = Vec::with_capacity(lines.len());
            for line in lines {
                if !valid_uuid(&line.purchase_receipt_line_id)
                    || line.invoiced_quantity <= 0
                    || !seen.insert(line.purchase_receipt_line_id.as_str())
                {
                    tx.rollback().await?;
                    return Err(AppError::invalid_input());
                }
                let source = sqlx::query(
                    "SELECT prl.id,prl.purchase_order_line_id,prl.received_quantity,
                            prl.unit_cost_minor,pr.status,pr.purchase_order_id,
                            pol.inventory_item_id,pol.sku_snapshot,pol.name_snapshot
                     FROM purchase_receipt_lines prl
                     JOIN purchase_receipts pr ON pr.id=prl.receipt_id
                     JOIN purchase_order_lines pol ON pol.id=prl.purchase_order_line_id
                     WHERE prl.id=?"
                ).bind(&line.purchase_receipt_line_id).fetch_optional(&mut *tx).await?;
                let Some(source) = source else {
                    tx.rollback().await?;
                    return Err(AppError::invalid_input());
                };
                let source_order: String = source.try_get("purchase_order_id")?;
                let receipt_status: String = source.try_get("status")?;
                let received: i64 = source.try_get("received_quantity")?;
                let unit_cost: i64 = source.try_get("unit_cost_minor")?;
                let already_invoiced: i64 = sqlx::query_scalar(
                    "SELECT COALESCE(SUM(sbl.invoiced_quantity),0)
                     FROM supplier_bill_lines sbl
                     JOIN supplier_bills sb ON sb.id=sbl.bill_id
                     WHERE sbl.purchase_receipt_line_id=? AND sb.status<>'cancelled'"
                ).bind(&line.purchase_receipt_line_id).fetch_one(&mut *tx).await?;
                let already_returned: i64 = sqlx::query_scalar(
                    "SELECT COALESCE(SUM(srl.returned_quantity),0)
                     FROM supplier_return_lines srl
                     JOIN supplier_returns sr ON sr.id=srl.supplier_return_id
                     WHERE srl.purchase_receipt_line_id=? AND sr.status='posted'"
                ).bind(&line.purchase_receipt_line_id).fetch_one(&mut *tx).await?;
                let remaining_to_invoice = received
                    .checked_sub(already_invoiced)
                    .and_then(|remaining| remaining.checked_sub(already_returned))
                    .unwrap_or(-1);
                if source_order != purchase_order_id
                    || receipt_status != "posted"
                    || line.invoiced_quantity > remaining_to_invoice
                {
                    tx.rollback().await?;
                    return Err(AppError::invalid_input());
                }
                let amount = unit_cost.checked_mul(line.invoiced_quantity)
                    .ok_or_else(AppError::invalid_input)?;
                if amount <= 0 {
                    tx.rollback().await?;
                    return Err(AppError::invalid_input());
                }
                line_total = line_total.checked_add(amount).ok_or_else(AppError::invalid_input)?;
                let base_amount = convert_to_base(amount, rate)?;
                line_base_total = line_base_total.checked_add(base_amount)
                    .ok_or_else(AppError::invalid_input)?;
                line_base_values.push(base_amount);
                prepared_lines.push(PreparedSupplierBillLine {
                    receipt_line_id: line.purchase_receipt_line_id.clone(),
                    purchase_order_line_id: source.try_get("purchase_order_line_id")?,
                    quantity: line.invoiced_quantity,
                    inventory_item_id: source.try_get("inventory_item_id")?,
                    sku_snapshot: source.try_get("sku_snapshot")?,
                    name_snapshot: source.try_get("name_snapshot")?,
                    unit_cost_minor: unit_cost,
                    amount_minor: amount,
                    base_amount_minor: 0,
                });
            }
            if line_total != input.total_minor || line_base_total > base_total {
                tx.rollback().await?;
                return Err(AppError::invalid_input());
            }
            let residual = base_total.checked_sub(line_base_total)
                .ok_or_else(AppError::invalid_input)?;
            let last = line_base_values.last_mut().ok_or_else(AppError::invalid_input)?;
            *last = last.checked_add(residual).ok_or_else(AppError::invalid_input)?;
            if line_base_values.iter().any(|value| *value <= 0) {
                tx.rollback().await?;
                return Err(AppError::invalid_input());
            }
            for (index, line) in prepared_lines.iter_mut().enumerate() {
                line.base_amount_minor = line_base_values[index];
            }
        } else {
            // Compatibility path for older clients: retain the pre-line-matching
            // aggregate GRNI ceiling until those clients send receipt-line details.
            let received_value: i64 = sqlx::query_scalar(
                "SELECT COALESCE(SUM(prl.received_quantity*prl.unit_cost_minor),0)
                   - COALESCE((
                       SELECT SUM(srl.returned_quantity*returned_prl.unit_cost_minor)
                       FROM supplier_return_lines srl
                       JOIN supplier_returns sr ON sr.id=srl.supplier_return_id
                       JOIN purchase_receipt_lines returned_prl
                         ON returned_prl.id=srl.purchase_receipt_line_id
                       JOIN purchase_receipts returned_pr
                         ON returned_pr.id=returned_prl.receipt_id
                       WHERE returned_pr.purchase_order_id=?
                         AND sr.status='posted'
                   ),0)
                 FROM purchase_receipt_lines prl
                 JOIN purchase_receipts pr ON pr.id=prl.receipt_id
                 WHERE pr.purchase_order_id=? AND pr.status='posted'"
            ).bind(purchase_order_id).bind(purchase_order_id).fetch_one(&mut *tx).await?;
            let already_billed: i64 = sqlx::query_scalar(
                "SELECT COALESCE(SUM(base_total_minor),0)
                 FROM supplier_bills WHERE purchase_order_id=? AND status<>'cancelled'"
            ).bind(purchase_order_id).fetch_one(&mut *tx).await?;
            if !supplier_bill_fits_received_value(received_value, already_billed, base_total) {
                tx.rollback().await?;
                return Err(AppError::invalid_input());
            }
        }
    } else if input.lines.as_ref().is_some_and(|lines| !lines.is_empty()) {
        tx.rollback().await?;
        return Err(AppError::invalid_input());
    }

    let bill_id = new_id()?;
    sqlx::query(
        "INSERT INTO supplier_bills
         (id,bill_number,supplier_id,purchase_order_id,currency_code,fx_rate_micros,
          total_minor,base_total_minor,due_at_utc,created_by_user_id)
         VALUES(?,?,?,?,?,?,?,?,?,?)"
    ).bind(&bill_id).bind(input.bill_number.trim()).bind(&input.supplier_id)
     .bind(input.purchase_order_id.as_deref()).bind(&input.currency_code).bind(rate)
     .bind(input.total_minor).bind(base_total).bind(input.due_at_utc.as_deref())
     .bind(&session.user.id).execute(&mut *tx).await?;

    if prepared_lines.is_empty() {
        sqlx::query(
            "INSERT INTO supplier_bill_lines(id,bill_id,description,amount_minor)
             VALUES(?,?,?,?)"
        ).bind(new_id()?).bind(&bill_id).bind(input.description.trim())
         .bind(input.total_minor).execute(&mut *tx).await?;
    } else {
        for line in &prepared_lines {
            let description = format!("{} · {}", line.sku_snapshot, line.name_snapshot);
            sqlx::query(
                "INSERT INTO supplier_bill_lines
                 (id,bill_id,description,amount_minor,purchase_order_line_id,
                  purchase_receipt_line_id,inventory_item_id,invoiced_quantity,
                  unit_cost_minor,base_amount_minor)
                 VALUES(?,?,?,?,?,?,?,?,?,?)"
            ).bind(new_id()?).bind(&bill_id).bind(description).bind(line.amount_minor)
             .bind(&line.purchase_order_line_id).bind(&line.receipt_line_id)
             .bind(&line.inventory_item_id).bind(line.quantity)
             .bind(line.unit_cost_minor).bind(line.base_amount_minor).execute(&mut *tx).await?;
        }
    }

    let debit_account = if input.purchase_order_id.is_some() {
        GOODS_RECEIVED_NOT_INVOICED_ACCOUNT
    } else {
        INVENTORY_ACCOUNT
    };
    post_journal(
        &mut tx, &format!("J-BILL-{}", bill_id), "supplier_bill", &bill_id,
        "Supplier bill recognition", &session.user.id,
        &[
            JournalLine { code: debit_account, debit: base_total, credit: 0, memo: "Supplier goods / GRNI clearing" },
            JournalLine { code: AP_ACCOUNT, debit: 0, credit: base_total, memo: "Supplier payable" },
        ],
    ).await?;
    auth_service::insert_audit(
        &mut tx, Some(&session.user.id), None, "supplier_payables.bill.post",
        "supplier_bill", Some(&bill_id), "success", None,
    ).await?;
    tx.commit().await?;
    Ok(bill_id)
}
#[derive(Debug,Clone,Deserialize)]
pub struct SupplierPaymentAllocationInput{pub supplier_bill_id:String,pub amount_base_minor:i64}
#[derive(Debug,Clone,Deserialize)]
pub struct RecordSupplierPaymentInput{pub operation_uuid:String,pub payment_number:String,pub supplier_id:String,pub amount_base_minor:i64,pub method:String,pub reference_text:Option<String>,pub allocations:Vec<SupplierPaymentAllocationInput>}
#[tauri::command]
pub async fn record_supplier_payment(startup:State<'_,AppStartupState>,token:String,input:RecordSupplierPaymentInput)->Result<String,AppError>{
 let token=Zeroizing::new(token);if input.operation_uuid.len()<16||input.operation_uuid.len()>80||!valid_number(&input.payment_number)||!valid_uuid(&input.supplier_id)||input.amount_base_minor<=0||!valid_method(&input.method)||input.allocations.is_empty()||input.allocations.len()>100||input.reference_text.as_ref().is_some_and(|v|v.len()>160){return Err(AppError::invalid_input());}
 let db=startup.database().ok_or_else(AppError::database_unavailable)?;let mut op=db.acquire_operation().await?;let s=auth_service::require_permission(op.connection(),&token,"supplier_payables.manage").await.map_err(AppError::from_auth)?;let mut tx=op.connection().begin().await?;
 if let Some(existing)=sqlx::query("SELECT id,payment_number,supplier_id,amount_base_minor,method,reference_text FROM supplier_payments WHERE operation_uuid=?").bind(&input.operation_uuid).fetch_optional(&mut *tx).await?{
  let id:String=existing.try_get("id")?;
  let number:String=existing.try_get("payment_number")?;
  let supplier:String=existing.try_get("supplier_id")?;
  let amount:i64=existing.try_get("amount_base_minor")?;
  let method:String=existing.try_get("method")?;
  let reference:Option<String>=existing.try_get("reference_text")?;
  let mut existing_allocations:Vec<(String,i64)>=sqlx::query_as("SELECT supplier_bill_id,amount_base_minor FROM supplier_payment_allocations WHERE supplier_payment_id=? ORDER BY supplier_bill_id,amount_base_minor")
      .bind(&id).fetch_all(&mut *tx).await?;
  let mut requested_allocations:Vec<(String,i64)>=input.allocations.iter()
      .map(|allocation|(allocation.supplier_bill_id.clone(),allocation.amount_base_minor)).collect();
  existing_allocations.sort();
  requested_allocations.sort();
  if number!=input.payment_number.trim()||supplier!=input.supplier_id
      ||amount!=input.amount_base_minor||method!=input.method
      ||reference!=input.reference_text||existing_allocations!=requested_allocations{
   tx.rollback().await?;return Err(AppError::invalid_input());
  }
  tx.commit().await?;return Ok(id);
 }
 let cash=if input.method=="cash"{Some(open_cash_session_id(&mut tx).await?.ok_or_else(AppError::invalid_input)?)}else{None};let mut allocated=0_i64;
 for a in &input.allocations{if !valid_uuid(&a.supplier_bill_id)||a.amount_base_minor<=0{tx.rollback().await?;return Err(AppError::invalid_input());}allocated=allocated.checked_add(a.amount_base_minor).ok_or_else(AppError::invalid_input)?;
  let bill=sqlx::query("SELECT supplier_id,base_total_minor,status FROM supplier_bills WHERE id=?").bind(&a.supplier_bill_id).fetch_optional(&mut *tx).await?.ok_or_else(AppError::invalid_input)?;
  let supplier:String=bill.try_get("supplier_id")?;let total:i64=bill.try_get("base_total_minor")?;let status:String=bill.try_get("status")?;let paid:i64=sqlx::query_scalar("SELECT COALESCE(SUM(amount_base_minor),0) FROM supplier_payment_allocations WHERE supplier_bill_id=?").bind(&a.supplier_bill_id).fetch_one(&mut *tx).await?;
  let credited:i64=sqlx::query_scalar("SELECT COALESCE(SUM(base_total_minor),0) FROM supplier_credit_notes WHERE supplier_bill_id=? AND status='posted'").bind(&a.supplier_bill_id).fetch_one(&mut *tx).await?;
  let applied:i64=sqlx::query_scalar("SELECT COALESCE(SUM(amount_base_minor),0) FROM supplier_credit_allocations WHERE supplier_bill_id=?").bind(&a.supplier_bill_id).fetch_one(&mut *tx).await?;
  if supplier!=input.supplier_id||status=="cancelled"||a.amount_base_minor>total.saturating_sub(paid).saturating_sub(credited).saturating_sub(applied){tx.rollback().await?;return Err(AppError::invalid_input());}}
 if allocated!=input.amount_base_minor{tx.rollback().await?;return Err(AppError::invalid_input());}
 let id=new_id()?;sqlx::query("INSERT INTO supplier_payments(id,operation_uuid,payment_number,supplier_id,amount_base_minor,method,reference_text,cash_session_id,created_by_user_id) VALUES(?,?,?,?,?,?,?,?,?)").bind(&id).bind(&input.operation_uuid).bind(input.payment_number.trim()).bind(&input.supplier_id).bind(input.amount_base_minor).bind(&input.method).bind(input.reference_text.as_deref()).bind(cash.as_deref()).bind(&s.user.id).execute(&mut *tx).await?;
 for a in &input.allocations{sqlx::query("INSERT INTO supplier_payment_allocations(id,supplier_payment_id,supplier_bill_id,amount_base_minor) VALUES(?,?,?,?)").bind(new_id()?).bind(&id).bind(&a.supplier_bill_id).bind(a.amount_base_minor).execute(&mut *tx).await?;
  let paid:i64=sqlx::query_scalar("SELECT COALESCE(SUM(amount_base_minor),0) FROM supplier_payment_allocations WHERE supplier_bill_id=?").bind(&a.supplier_bill_id).fetch_one(&mut *tx).await?;let total:i64=sqlx::query_scalar("SELECT base_total_minor FROM supplier_bills WHERE id=?").bind(&a.supplier_bill_id).fetch_one(&mut *tx).await?;let credited:i64=sqlx::query_scalar("SELECT COALESCE(SUM(base_total_minor),0) FROM supplier_credit_notes WHERE supplier_bill_id=? AND status='posted'").bind(&a.supplier_bill_id).fetch_one(&mut *tx).await?;let applied:i64=sqlx::query_scalar("SELECT COALESCE(SUM(amount_base_minor),0) FROM supplier_credit_allocations WHERE supplier_bill_id=?").bind(&a.supplier_bill_id).fetch_one(&mut *tx).await?;let next=if paid.saturating_add(credited).saturating_add(applied)>=total{"paid"}else if paid>0||credited>0||applied>0{"partially_paid"}else{"issued"};sqlx::query("UPDATE supplier_bills SET status=? WHERE id=? AND status IN ('issued','partially_paid')").bind(next).bind(&a.supplier_bill_id).execute(&mut *tx).await?;}
 let cash_code=if input.method=="cash"{CASH_ACCOUNT}else{BANK_ACCOUNT};post_journal(&mut tx,&format!("J-SPAY-{}",id),"supplier_payment",&id,"Supplier payment",&s.user.id,&[JournalLine{code:AP_ACCOUNT,debit:input.amount_base_minor,credit:0,memo:"Supplier payable settlement"},JournalLine{code:cash_code,debit:0,credit:input.amount_base_minor,memo:"Supplier payment"}]).await?;
 if let Some(sid)=cash.as_deref(){add_cash_tx(&mut tx,sid,"cash_out",input.amount_base_minor,"supplier_payment",&id,None,&s.user.id).await?;}
 if input.method!="cash"{sqlx::query("INSERT INTO bank_transactions(id,transaction_number,direction,amount_minor,description,reference_text,created_by_user_id) VALUES(?,?,'out',?,?,?,?)").bind(new_id()?).bind(format!("BT-{}",id)).bind(input.amount_base_minor).bind("Supplier payment").bind(input.reference_text.as_deref()).bind(&s.user.id).execute(&mut *tx).await?;}
 auth_service::insert_audit(&mut tx,Some(&s.user.id),None,"supplier_payables.payment.post","supplier_payment",Some(&id),"success",None).await?;tx.commit().await?;Ok(id)
}
#[derive(Debug,Clone,Deserialize)]
pub struct CreditNoteLineInput{pub invoice_line_id:String,pub quantity:i64}
#[derive(Debug,Clone,Deserialize)]
pub struct CreateCreditNoteInput{pub credit_note_number:String,pub invoice_id:String,pub reason:String,pub restock:bool,pub lines:Vec<CreditNoteLineInput>}
#[derive(Debug,Clone,Serialize)]
pub struct CreditNoteRecord{pub id:String,pub credit_note_number:String,pub amount_minor:i64,pub base_amount_minor:i64}
#[tauri::command]
pub async fn create_credit_note(startup:State<'_,AppStartupState>,token:String,input:CreateCreditNoteInput)->Result<CreditNoteRecord,AppError>{
 let token=Zeroizing::new(token);if !valid_number(&input.credit_note_number)||!valid_uuid(&input.invoice_id)||input.reason.trim().is_empty()||input.reason.len()>500||input.lines.is_empty()||input.lines.len()>100{return Err(AppError::invalid_input());}
 let db=startup.database().ok_or_else(AppError::database_unavailable)?;let mut op=db.acquire_operation().await?;let s=auth_service::require_permission(op.connection(),&token,"sales.return").await.map_err(AppError::from_auth)?;let mut tx=op.connection().begin().await?;
 let inv=sqlx::query("SELECT customer_id,fx_rate_micros,subtotal_minor,discount_minor FROM invoices WHERE id=?").bind(&input.invoice_id).fetch_optional(&mut *tx).await?.ok_or_else(AppError::invalid_input)?;
 let customer:Option<String>=inv.try_get("customer_id")?;let rate:i64=inv.try_get("fx_rate_micros")?;let subtotal:i64=inv.try_get("subtotal_minor")?;let discount:i64=inv.try_get("discount_minor")?;
 let mut total=0_i64;let mut base_total=0_i64;let mut cogs=0_i64;let mut lines_to_post=Vec::new();let mut seen=std::collections::HashSet::new();
 for line in &input.lines{if !valid_uuid(&line.invoice_line_id)||line.quantity<=0||!seen.insert(line.invoice_line_id.clone()){tx.rollback().await?;return Err(AppError::invalid_input());}
  let row=sqlx::query("SELECT inventory_item_id,quantity,unit_price_minor,unit_cost_minor FROM invoice_lines WHERE id=? AND invoice_id=?").bind(&line.invoice_line_id).bind(&input.invoice_id).fetch_optional(&mut *tx).await?.ok_or_else(AppError::invalid_input)?;
  let qty:i64=row.try_get("quantity")?;let price:i64=row.try_get("unit_price_minor")?;let cost:i64=row.try_get("unit_cost_minor")?;let item:String=row.try_get("inventory_item_id")?;
  let prior:i64=sqlx::query_scalar("SELECT COALESCE(SUM(quantity),0) FROM credit_note_lines WHERE invoice_line_id=?").bind(&line.invoice_line_id).fetch_one(&mut *tx).await?;if line.quantity>qty.saturating_sub(prior){tx.rollback().await?;return Err(AppError::invalid_input());}
  let gross=price.checked_mul(line.quantity).ok_or_else(AppError::invalid_input)?;let discount_share=if subtotal>0{(gross as i128*discount as i128/subtotal as i128) as i64}else{0};let amount=gross.saturating_sub(discount_share);let base=convert_to_base(amount,rate)?;
  total=total.checked_add(amount).ok_or_else(AppError::invalid_input)?;base_total=base_total.checked_add(base).ok_or_else(AppError::invalid_input)?;cogs=cogs.checked_add(cost.checked_mul(line.quantity).ok_or_else(AppError::invalid_input)?).ok_or_else(AppError::invalid_input)?;lines_to_post.push((line.invoice_line_id.clone(),item,line.quantity,amount,base,cost));}
 if total<=0{tx.rollback().await?;return Err(AppError::invalid_input());}
 let id=new_id()?;sqlx::query("INSERT INTO credit_notes(id,credit_note_number,invoice_id,customer_id,reason,amount_minor,base_amount_minor,restock,created_by_user_id) VALUES(?,?,?,?,?,?,?,?,?)").bind(&id).bind(input.credit_note_number.trim()).bind(&input.invoice_id).bind(customer.as_deref()).bind(input.reason.trim()).bind(total).bind(base_total).bind(if input.restock{1_i64}else{0_i64}).bind(&s.user.id).execute(&mut *tx).await?;
 for (invoice_line,item,qty,amount,base,cost) in lines_to_post{let line_id=new_id()?;sqlx::query("INSERT INTO credit_note_lines(id,credit_note_id,invoice_line_id,quantity,amount_minor,base_amount_minor) VALUES(?,?,?,?,?,?)").bind(&line_id).bind(&id).bind(&invoice_line).bind(qty).bind(amount).bind(base).execute(&mut *tx).await?;
  if input.restock{sqlx::query("INSERT INTO inventory_movements(id,inventory_item_id,quantity_delta,movement_type,reference_type,reference_id,unit_cost_minor,note,created_by_user_id) VALUES(?,?,?,'return','credit_note_line',?,?,'Customer return',?)").bind(new_id()?).bind(item).bind(qty).bind(&line_id).bind(cost).bind(&s.user.id).execute(&mut *tx).await?;}}
 sqlx::query("UPDATE credit_notes SET status='posted' WHERE id=? AND status='draft'").bind(&id).execute(&mut *tx).await?;
 let mut journal=vec![JournalLine{code:RETURNS_ACCOUNT,debit:base_total,credit:0,memo:"Sales credit note"},JournalLine{code:AR_ACCOUNT,debit:0,credit:base_total,memo:"Reduce customer receivable"}];
 if input.restock&&cogs>0{journal.push(JournalLine{code:INVENTORY_ACCOUNT,debit:cogs,credit:0,memo:"Returned goods restocked"});journal.push(JournalLine{code:COGS_ACCOUNT,debit:0,credit:cogs,memo:"Reverse cost of goods sold"});}
 post_journal(&mut tx,&format!("J-CN-{}",id),"credit_note",&id,"Customer credit note",&s.user.id,&journal).await?;auth_service::insert_audit(&mut tx,Some(&s.user.id),None,"sales.credit_note.post","credit_note",Some(&id),"success",None).await?;tx.commit().await?;Ok(CreditNoteRecord{id,credit_note_number:input.credit_note_number,amount_minor:total,base_amount_minor:base_total})
}
#[derive(Debug,Clone,Deserialize)]
pub struct RecordRefundInput{pub refund_number:String,pub payment_id:String,pub amount_base_minor:i64,pub method:String,pub reason:String}
#[tauri::command]
pub async fn record_payment_refund(startup:State<'_,AppStartupState>,token:String,input:RecordRefundInput)->Result<String,AppError>{
 let token=Zeroizing::new(token);if !valid_number(&input.refund_number)||!valid_uuid(&input.payment_id)||input.amount_base_minor<=0||!valid_method(&input.method)||input.reason.trim().is_empty()||input.reason.len()>500{return Err(AppError::invalid_input());}
 let db=startup.database().ok_or_else(AppError::database_unavailable)?;let mut op=db.acquire_operation().await?;let s=auth_service::require_permission(op.connection(),&token,"payments.manage").await.map_err(AppError::from_auth)?;let mut tx=op.connection().begin().await?;
 let payment=sqlx::query("SELECT base_amount_minor FROM payments WHERE id=?").bind(&input.payment_id).fetch_optional(&mut *tx).await?.ok_or_else(AppError::invalid_input)?;let paid:i64=payment.try_get("base_amount_minor")?;let refunded:i64=sqlx::query_scalar("SELECT COALESCE(SUM(amount_base_minor),0) FROM payment_refunds WHERE payment_id=?").bind(&input.payment_id).fetch_one(&mut *tx).await?;if input.amount_base_minor>paid.saturating_sub(refunded){tx.rollback().await?;return Err(AppError::invalid_input());}
 let cash=if input.method=="cash"{Some(open_cash_session_id(&mut tx).await?.ok_or_else(AppError::invalid_input)?)}else{None};let allocated:i64=sqlx::query_scalar("SELECT COALESCE(SUM(amount_base_minor),0) FROM payment_allocations WHERE payment_id=?").bind(&input.payment_id).fetch_one(&mut *tx).await?;let unallocated=paid.saturating_sub(allocated);let prior_refunds=refunded;let remaining_advance=unallocated.saturating_sub(prior_refunds);let advance=input.amount_base_minor.min(remaining_advance);let ar=input.amount_base_minor-advance;let id=new_id()?;
 sqlx::query("INSERT INTO payment_refunds(id,refund_number,payment_id,amount_base_minor,method,cash_session_id,reason,created_by_user_id) VALUES(?,?,?,?,?,?,?,?)").bind(&id).bind(input.refund_number.trim()).bind(&input.payment_id).bind(input.amount_base_minor).bind(&input.method).bind(cash.as_deref()).bind(input.reason.trim()).bind(&s.user.id).execute(&mut *tx).await?;
 let cash_code=if input.method=="cash"{CASH_ACCOUNT}else{BANK_ACCOUNT};let mut jl=Vec::new();if advance>0{jl.push(JournalLine{code:CUSTOMER_ADVANCE_ACCOUNT,debit:advance,credit:0,memo:"Refund unallocated customer credit"});}
 if ar>0{jl.push(JournalLine{code:AR_ACCOUNT,debit:ar,credit:0,memo:"Refund customer payment"});}jl.push(JournalLine{code:cash_code,debit:0,credit:input.amount_base_minor,memo:"Refund paid"});
 post_journal(&mut tx,&format!("J-REF-{}",id),"payment_refund",&id,"Customer payment refund",&s.user.id,&jl).await?;
 if let Some(sid)=cash.as_deref(){add_cash_tx(&mut tx,sid,"cash_out",input.amount_base_minor,"payment_refund",&id,Some(&input.reason),&s.user.id).await?;}
 if input.method!="cash"{sqlx::query("INSERT INTO bank_transactions(id,transaction_number,direction,amount_minor,description,reference_text,created_by_user_id) VALUES(?,?,'out',?,?,?,?)").bind(new_id()?).bind(format!("BT-{}",id)).bind(input.amount_base_minor).bind("Customer refund").bind(input.reason.as_str()).bind(&s.user.id).execute(&mut *tx).await?;}
 auth_service::insert_audit(&mut tx,Some(&s.user.id),None,"payments.refund","payment_refund",Some(&id),"success",None).await?;tx.commit().await?;Ok(id)
}
#[derive(Debug,Clone,Deserialize)]
pub struct CreateDailyClosingInput{pub closing_date:String,pub from_utc:String,pub to_utc:String}
#[tauri::command]
pub async fn create_daily_closing(startup:State<'_,AppStartupState>,token:String,input:CreateDailyClosingInput)->Result<String,AppError>{
 let token=Zeroizing::new(token);if input.closing_date.len()!=10||input.from_utc.len()<20||input.to_utc.len()<20||input.from_utc>=input.to_utc{return Err(AppError::invalid_input());}
 let db=startup.database().ok_or_else(AppError::database_unavailable)?;let mut op=db.acquire_operation().await?;let s=auth_service::require_permission(op.connection(),&token,"cash.manage").await.map_err(AppError::from_auth)?;let mut tx=op.connection().begin().await?;
 let sales:i64=sqlx::query_scalar("SELECT COALESCE(SUM(base_total_minor),0) FROM sales WHERE created_at_utc>=? AND created_at_utc<? AND status='posted'").bind(&input.from_utc).bind(&input.to_utc).fetch_one(&mut *tx).await?;
 let payments:i64=sqlx::query_scalar("SELECT COALESCE(SUM(base_amount_minor),0) FROM payments WHERE created_at_utc>=? AND created_at_utc<?").bind(&input.from_utc).bind(&input.to_utc).fetch_one(&mut *tx).await?;
 let refunds:i64=sqlx::query_scalar("SELECT COALESCE(SUM(amount_base_minor),0) FROM payment_refunds WHERE created_at_utc>=? AND created_at_utc<?").bind(&input.from_utc).bind(&input.to_utc).fetch_one(&mut *tx).await?;
 let expenses:i64=sqlx::query_scalar("SELECT COALESCE(SUM(amount_minor),0) FROM expenses WHERE created_at_utc>=? AND created_at_utc<?").bind(&input.from_utc).bind(&input.to_utc).fetch_one(&mut *tx).await?;
 let receivables:i64=sqlx::query_scalar("SELECT COALESCE(SUM(i.base_total_minor-COALESCE(p.paid,0)-COALESCE(c.credited,0)),0) FROM invoices i LEFT JOIN (SELECT invoice_id,SUM(amount_base_minor) paid FROM payment_allocations GROUP BY invoice_id) p ON p.invoice_id=i.id LEFT JOIN (SELECT invoice_id,SUM(base_amount_minor) credited FROM credit_notes GROUP BY invoice_id) c ON c.invoice_id=i.id WHERE i.issued_at_utc<?").bind(&input.to_utc).fetch_one(&mut *tx).await?;
 let payables:i64=sqlx::query_scalar("SELECT COALESCE(SUM(b.base_total_minor-COALESCE(p.paid,0)-COALESCE(c.credited,0)-COALESCE(a.applied,0)),0) FROM supplier_bills b LEFT JOIN (SELECT supplier_bill_id,SUM(amount_base_minor) paid FROM supplier_payment_allocations GROUP BY supplier_bill_id) p ON p.supplier_bill_id=b.id LEFT JOIN (SELECT supplier_bill_id,SUM(base_total_minor) credited FROM supplier_credit_notes WHERE status='posted' GROUP BY supplier_bill_id) c ON c.supplier_bill_id=b.id LEFT JOIN (SELECT supplier_bill_id,SUM(amount_base_minor) applied FROM supplier_credit_allocations GROUP BY supplier_bill_id) a ON a.supplier_bill_id=b.id WHERE b.status<>'cancelled' AND b.created_at_utc<?").bind(&input.to_utc).fetch_one(&mut *tx).await?;
 let id=new_id()?;sqlx::query("INSERT INTO daily_closings(id,closing_date,from_utc,to_utc,sales_base_minor,payments_base_minor,refunds_base_minor,expenses_base_minor,receivables_base_minor,payables_base_minor,closed_by_user_id) VALUES(?,?,?,?,?,?,?,?,?,?,?)").bind(&id).bind(&input.closing_date).bind(&input.from_utc).bind(&input.to_utc).bind(sales).bind(payments).bind(refunds).bind(expenses).bind(receivables).bind(payables).bind(&s.user.id).execute(&mut *tx).await?;
 auth_service::insert_audit(&mut tx,Some(&s.user.id),None,"finance.daily_closing.create","daily_closing",Some(&id),"success",None).await?;tx.commit().await?;Ok(id)
}
#[derive(Debug,Clone,Serialize)]
pub struct SupplierBillRecord{pub id:String,pub bill_number:String,pub supplier_id:String,pub supplier_name:String,pub base_total_minor:i64,pub paid_base_minor:i64,pub balance_base_minor:i64,pub status:String,pub due_at_utc:Option<String>}
#[tauri::command]
pub async fn list_supplier_bills(startup:State<'_,AppStartupState>,token:String,limit:i64,offset:i64)->Result<Vec<SupplierBillRecord>,AppError>{
 let token=Zeroizing::new(token);if !(1..=100).contains(&limit)||offset<0{return Err(AppError::invalid_input());}let db=startup.database().ok_or_else(AppError::database_unavailable)?;let mut op=db.acquire_operation().await?;auth_service::require_permission(op.connection(),&token,"supplier_payables.read").await.map_err(AppError::from_auth)?;
 let rows=sqlx::query("SELECT b.id,b.bill_number,b.supplier_id,s.name AS supplier_name,b.base_total_minor,b.status,b.due_at_utc,COALESCE((SELECT SUM(a.amount_base_minor) FROM supplier_payment_allocations a WHERE a.supplier_bill_id=b.id),0) AS paid,COALESCE((SELECT SUM(cn.base_total_minor) FROM supplier_credit_notes cn WHERE cn.supplier_bill_id=b.id AND cn.status='posted'),0) AS credited,COALESCE((SELECT SUM(ca.amount_base_minor) FROM supplier_credit_allocations ca WHERE ca.supplier_bill_id=b.id),0) AS applied FROM supplier_bills b JOIN suppliers s ON s.id=b.supplier_id ORDER BY b.created_at_utc DESC LIMIT ? OFFSET ?").bind(limit).bind(offset).fetch_all(op.connection()).await?;
 rows.into_iter().map(|r|{let total:i64=r.try_get("base_total_minor")?;let paid:i64=r.try_get("paid")?;let credited:i64=r.try_get("credited")?;let applied:i64=r.try_get("applied")?;Ok(SupplierBillRecord{id:r.try_get("id")?,bill_number:r.try_get("bill_number")?,supplier_id:r.try_get("supplier_id")?,supplier_name:r.try_get("supplier_name")?,base_total_minor:total,paid_base_minor:paid,balance_base_minor:total.saturating_sub(paid).saturating_sub(credited).saturating_sub(applied),status:r.try_get("status")?,due_at_utc:r.try_get("due_at_utc")?})}).collect::<Result<Vec<_>,sqlx::Error>>().map_err(AppError::from)
}

#[derive(Debug,Clone,Serialize)]
pub struct InvoiceLineRecord{pub id:String,pub sku_snapshot:String,pub name_snapshot:String,pub quantity:i64,pub returned_quantity:i64,pub available_return_quantity:i64,pub unit_price_minor:i64}
#[tauri::command]
pub async fn list_invoice_lines(startup:State<'_,AppStartupState>,token:String,invoice_id:String)->Result<Vec<InvoiceLineRecord>,AppError>{
 let token=Zeroizing::new(token);if !valid_uuid(&invoice_id){return Err(AppError::invalid_input());}
 let db=startup.database().ok_or_else(AppError::database_unavailable)?;let mut op=db.acquire_operation().await?;auth_service::require_permission(op.connection(),&token,"sales.read").await.map_err(AppError::from_auth)?;
 let rows=sqlx::query("SELECT l.id,l.sku_snapshot,l.name_snapshot,l.quantity,l.unit_price_minor,COALESCE((SELECT SUM(cnl.quantity) FROM credit_note_lines cnl WHERE cnl.invoice_line_id=l.id),0) AS returned FROM invoice_lines l WHERE l.invoice_id=? ORDER BY l.name_snapshot COLLATE NOCASE").bind(&invoice_id).fetch_all(op.connection()).await?;
 rows.into_iter().map(|r|{let qty:i64=r.try_get("quantity")?;let returned:i64=r.try_get("returned")?;Ok(InvoiceLineRecord{id:r.try_get("id")?,sku_snapshot:r.try_get("sku_snapshot")?,name_snapshot:r.try_get("name_snapshot")?,quantity:qty,returned_quantity:returned,available_return_quantity:qty.saturating_sub(returned),unit_price_minor:r.try_get("unit_price_minor")?})}).collect::<Result<Vec<_>,sqlx::Error>>().map_err(AppError::from)
}
#[derive(Debug,Clone,Serialize)]
pub struct PaymentListRecord{pub id:String,pub payment_number:String,pub customer_id:Option<String>,pub customer_name:Option<String>,pub amount_minor:i64,pub base_amount_minor:i64,pub currency_code:String,pub method:String,pub allocated_base_minor:i64,pub refunded_base_minor:i64,pub unallocated_base_minor:i64,pub refundable_base_minor:i64,pub created_at_utc:String}
#[tauri::command]
pub async fn list_payments(startup:State<'_,AppStartupState>,token:String,limit:i64,offset:i64)->Result<Vec<PaymentListRecord>,AppError>{
 let token=Zeroizing::new(token);if !(1..=100).contains(&limit)||offset<0{return Err(AppError::invalid_input());}
 let db=startup.database().ok_or_else(AppError::database_unavailable)?;let mut op=db.acquire_operation().await?;auth_service::require_permission(op.connection(),&token,"payments.read").await.map_err(AppError::from_auth)?;
 let rows=sqlx::query("SELECT p.id,p.payment_number,p.customer_id,c.full_name AS customer_name,p.amount_minor,p.base_amount_minor,p.currency_code,p.method,p.created_at_utc,COALESCE((SELECT SUM(a.amount_base_minor) FROM payment_allocations a WHERE a.payment_id=p.id),0) AS allocated,COALESCE((SELECT SUM(r.amount_base_minor) FROM payment_refunds r WHERE r.payment_id=p.id),0) AS refunded FROM payments p LEFT JOIN customers c ON c.id=p.customer_id ORDER BY p.created_at_utc DESC LIMIT ? OFFSET ?").bind(limit).bind(offset).fetch_all(op.connection()).await?;
 rows.into_iter().map(|r|{let base:i64=r.try_get("base_amount_minor")?;let allocated:i64=r.try_get("allocated")?;let refunded:i64=r.try_get("refunded")?;Ok(PaymentListRecord{id:r.try_get("id")?,payment_number:r.try_get("payment_number")?,customer_id:r.try_get("customer_id")?,customer_name:r.try_get("customer_name")?,amount_minor:r.try_get("amount_minor")?,base_amount_minor:base,currency_code:r.try_get("currency_code")?,method:r.try_get("method")?,allocated_base_minor:allocated,refunded_base_minor:refunded,unallocated_base_minor:base.saturating_sub(allocated).saturating_sub(refunded),refundable_base_minor:base.saturating_sub(refunded),created_at_utc:r.try_get("created_at_utc")?})}).collect::<Result<Vec<_>,sqlx::Error>>().map_err(AppError::from)
}
#[derive(Debug,Clone,Deserialize)]
pub struct AllocateCustomerCreditInput{pub payment_id:String,pub invoice_id:String,pub amount_base_minor:i64}
#[tauri::command]
pub async fn allocate_customer_credit(startup:State<'_,AppStartupState>,token:String,input:AllocateCustomerCreditInput)->Result<(),AppError>{
 let token=Zeroizing::new(token);if !valid_uuid(&input.payment_id)||!valid_uuid(&input.invoice_id)||input.amount_base_minor<=0{return Err(AppError::invalid_input());}
 let db=startup.database().ok_or_else(AppError::database_unavailable)?;let mut op=db.acquire_operation().await?;let s=auth_service::require_permission(op.connection(),&token,"payments.manage").await.map_err(AppError::from_auth)?;
 let mut tx=op.connection().begin().await?;
 let payment=sqlx::query("SELECT customer_id,base_amount_minor,status FROM payments WHERE id=?").bind(&input.payment_id).fetch_optional(&mut *tx).await?.ok_or_else(AppError::invalid_input)?;
 let payment_customer:Option<String>=payment.try_get("customer_id")?;let payment_total:i64=payment.try_get("base_amount_minor")?;let status:String=payment.try_get("status")?;
 if status!="posted"{tx.rollback().await?;return Err(AppError::invalid_input());}
 let invoice=sqlx::query("SELECT customer_id,base_total_minor FROM invoices WHERE id=?").bind(&input.invoice_id).fetch_optional(&mut *tx).await?.ok_or_else(AppError::invalid_input)?;
 let invoice_customer:Option<String>=invoice.try_get("customer_id")?;let invoice_total:i64=invoice.try_get("base_total_minor")?;
 if payment_customer!=invoice_customer{tx.rollback().await?;return Err(AppError::invalid_input());}
 let allocated:i64=sqlx::query_scalar("SELECT COALESCE(SUM(amount_base_minor),0) FROM payment_allocations WHERE payment_id=?").bind(&input.payment_id).fetch_one(&mut *tx).await?;
 let refunded:i64=sqlx::query_scalar("SELECT COALESCE(SUM(amount_base_minor),0) FROM payment_refunds WHERE payment_id=?").bind(&input.payment_id).fetch_one(&mut *tx).await?;
 let invoice_paid:i64=sqlx::query_scalar("SELECT COALESCE(SUM(amount_base_minor),0) FROM payment_allocations WHERE invoice_id=?").bind(&input.invoice_id).fetch_one(&mut *tx).await?;
 let credited:i64=sqlx::query_scalar("SELECT COALESCE(SUM(base_amount_minor),0) FROM credit_notes WHERE invoice_id=?").bind(&input.invoice_id).fetch_one(&mut *tx).await?;
 if input.amount_base_minor>payment_total.saturating_sub(allocated).saturating_sub(refunded)||input.amount_base_minor>invoice_total.saturating_sub(invoice_paid).saturating_sub(credited){tx.rollback().await?;return Err(AppError::invalid_input());}
 let allocation_id=new_id()?;
 sqlx::query("INSERT INTO payment_allocations(id,payment_id,invoice_id,amount_base_minor) VALUES(?,?,?,?)").bind(&allocation_id).bind(&input.payment_id).bind(&input.invoice_id).bind(input.amount_base_minor).execute(&mut *tx).await?;
 post_journal(&mut tx,&format!("J-ALLOC-{}",allocation_id),"payment_allocation",&allocation_id,"Allocate customer credit",&s.user.id,&[
 JournalLine{code:CUSTOMER_ADVANCE_ACCOUNT,debit:input.amount_base_minor,credit:0,memo:"Apply customer credit"},
 JournalLine{code:AR_ACCOUNT,debit:0,credit:input.amount_base_minor,memo:"Settle invoice"}]).await?;
 auth_service::insert_audit(&mut tx,Some(&s.user.id),None,"payments.allocate_credit","payment_allocation",Some(&allocation_id),"success",None).await?;
 tx.commit().await?;Ok(())
}

#[derive(Debug,Clone,Serialize)]
pub struct FxRateRecord{pub id:String,pub currency_code:String,pub effective_at_utc:String,pub rate_micros:i64,pub source_note:Option<String>}
#[tauri::command]
pub async fn list_fx_rates(startup:State<'_,AppStartupState>,token:String,limit:i64)->Result<Vec<FxRateRecord>,AppError>{
 let token=Zeroizing::new(token);if !(1..=100).contains(&limit){return Err(AppError::invalid_input());}
 let db=startup.database().ok_or_else(AppError::database_unavailable)?;let mut op=db.acquire_operation().await?;auth_service::require_permission(op.connection(),&token,"sales.read").await.map_err(AppError::from_auth)?;
 let rows=sqlx::query("SELECT id,currency_code,effective_at_utc,rate_micros,source_note FROM fx_rates ORDER BY effective_at_utc DESC LIMIT ?").bind(limit).fetch_all(op.connection()).await?;
 rows.into_iter().map(|r|Ok(FxRateRecord{id:r.try_get("id")?,currency_code:r.try_get("currency_code")?,effective_at_utc:r.try_get("effective_at_utc")?,rate_micros:r.try_get("rate_micros")?,source_note:r.try_get("source_note")?})).collect::<Result<Vec<_>,sqlx::Error>>().map_err(AppError::from)
}

#[derive(Debug,Clone,Serialize)]
pub struct BankTransactionRecord{pub id:String,pub transaction_number:String,pub direction:String,pub amount_minor:i64,pub description:String,pub reference_text:Option<String>,pub created_at_utc:String}
#[tauri::command]
pub async fn list_unreconciled_bank_transactions(startup:State<'_,AppStartupState>,token:String,limit:i64,offset:i64)->Result<Vec<BankTransactionRecord>,AppError>{
 let token=Zeroizing::new(token);if !(1..=200).contains(&limit)||offset<0{return Err(AppError::invalid_input());}
 let db=startup.database().ok_or_else(AppError::database_unavailable)?;let mut op=db.acquire_operation().await?;auth_service::require_permission(op.connection(),&token,"payments.read").await.map_err(AppError::from_auth)?;
 let rows=sqlx::query("SELECT b.id,b.transaction_number,b.direction,b.amount_minor,b.description,b.reference_text,b.created_at_utc FROM bank_transactions b LEFT JOIN bank_reconciliation_items i ON i.bank_transaction_id=b.id WHERE i.id IS NULL ORDER BY b.created_at_utc DESC LIMIT ? OFFSET ?").bind(limit).bind(offset).fetch_all(op.connection()).await?;
 rows.into_iter().map(|r|Ok(BankTransactionRecord{id:r.try_get("id")?,transaction_number:r.try_get("transaction_number")?,direction:r.try_get("direction")?,amount_minor:r.try_get("amount_minor")?,description:r.try_get("description")?,reference_text:r.try_get("reference_text")?,created_at_utc:r.try_get("created_at_utc")?})).collect::<Result<Vec<_>,sqlx::Error>>().map_err(AppError::from)
}
#[derive(Debug,Clone,Deserialize)]
pub struct CreateBankReconciliationInput{pub reconciliation_number:String,pub period_start_utc:String,pub period_end_utc:String,pub statement_opening_minor:i64,pub statement_closing_minor:i64,pub bank_transaction_ids:Vec<String>}
#[derive(Debug,Clone,Serialize)]
pub struct BankReconciliationRecord{pub id:String,pub reconciliation_number:String,pub period_start_utc:String,pub period_end_utc:String,pub statement_opening_minor:i64,pub statement_closing_minor:i64,pub book_movement_minor:i64,pub status:String}
#[tauri::command]
pub async fn create_bank_reconciliation(startup:State<'_,AppStartupState>,token:String,input:CreateBankReconciliationInput)->Result<BankReconciliationRecord,AppError>{
 let token=Zeroizing::new(token);
 if !valid_number(&input.reconciliation_number)||input.period_start_utc.len()<20||input.period_end_utc.len()<20||input.period_start_utc>=input.period_end_utc||input.statement_opening_minor<0||input.statement_closing_minor<0||input.bank_transaction_ids.is_empty()||input.bank_transaction_ids.len()>1000{return Err(AppError::invalid_input());}
 let mut unique=std::collections::HashSet::new();if input.bank_transaction_ids.iter().any(|id|!valid_uuid(id)||!unique.insert(id.clone())){return Err(AppError::invalid_input());}
 let statement_movement=input.statement_closing_minor.checked_sub(input.statement_opening_minor).ok_or_else(AppError::invalid_input)?;
 let db=startup.database().ok_or_else(AppError::database_unavailable)?;let mut op=db.acquire_operation().await?;let s=auth_service::require_permission(op.connection(),&token,"payments.manage").await.map_err(AppError::from_auth)?;let mut tx=op.connection().begin().await?;
 let mut book_movement=0_i64;let mut snapshots=Vec::new();
 for id in &input.bank_transaction_ids{
  let row=sqlx::query("SELECT transaction_number,direction,amount_minor,created_at_utc FROM bank_transactions WHERE id=?").bind(id).fetch_optional(&mut *tx).await?.ok_or_else(AppError::invalid_input)?;
  let number:String=row.try_get("transaction_number")?;let direction:String=row.try_get("direction")?;let amount:i64=row.try_get("amount_minor")?;let created:String=row.try_get("created_at_utc")?;
  if created<input.period_start_utc||created>=input.period_end_utc||sqlx::query_scalar::<_,i64>("SELECT EXISTS(SELECT 1 FROM bank_reconciliation_items WHERE bank_transaction_id=?)").bind(id).fetch_one(&mut *tx).await?!=0{tx.rollback().await?;return Err(AppError::invalid_input());}
  book_movement=if direction=="in"{book_movement.checked_add(amount).ok_or_else(AppError::invalid_input)?}else if direction=="out"{book_movement.checked_sub(amount).ok_or_else(AppError::invalid_input)?}else{tx.rollback().await?;return Err(AppError::invalid_input());};
  snapshots.push((id.clone(),number,direction,amount));
 }
 if book_movement!=statement_movement{tx.rollback().await?;return Err(AppError::invalid_input());}
 let id=new_id()?;
 sqlx::query("INSERT INTO bank_reconciliations(id,reconciliation_number,period_start_utc,period_end_utc,statement_opening_minor,statement_closing_minor,statement_movement_minor,book_movement_minor,created_by_user_id) VALUES(?,?,?,?,?,?,?,?,?)")
 .bind(&id).bind(input.reconciliation_number.trim()).bind(&input.period_start_utc).bind(&input.period_end_utc).bind(input.statement_opening_minor).bind(input.statement_closing_minor).bind(statement_movement).bind(book_movement).bind(&s.user.id).execute(&mut *tx).await?;
 for (bank_id,number,direction,amount) in snapshots{sqlx::query("INSERT INTO bank_reconciliation_items(id,reconciliation_id,bank_transaction_id,transaction_number_snapshot,direction,amount_minor) VALUES(?,?,?,?,?,?)").bind(new_id()?).bind(&id).bind(bank_id).bind(number).bind(direction).bind(amount).execute(&mut *tx).await?;}
 sqlx::query("UPDATE bank_reconciliations SET status='posted' WHERE id=? AND status='draft'").bind(&id).execute(&mut *tx).await?;
 auth_service::insert_audit(&mut tx,Some(&s.user.id),None,"banking.reconciliation.post","bank_reconciliation",Some(&id),"success",None).await?;
 tx.commit().await?;Ok(BankReconciliationRecord{id,reconciliation_number:input.reconciliation_number,period_start_utc:input.period_start_utc,period_end_utc:input.period_end_utc,statement_opening_minor:input.statement_opening_minor,statement_closing_minor:input.statement_closing_minor,book_movement_minor:book_movement,status:"posted".into()})
}
#[tauri::command]
pub async fn list_bank_reconciliations(startup:State<'_,AppStartupState>,token:String,limit:i64,offset:i64)->Result<Vec<BankReconciliationRecord>,AppError>{
 let token=Zeroizing::new(token);if !(1..=100).contains(&limit)||offset<0{return Err(AppError::invalid_input());}
 let db=startup.database().ok_or_else(AppError::database_unavailable)?;let mut op=db.acquire_operation().await?;auth_service::require_permission(op.connection(),&token,"payments.read").await.map_err(AppError::from_auth)?;
 let rows=sqlx::query("SELECT id,reconciliation_number,period_start_utc,period_end_utc,statement_opening_minor,statement_closing_minor,book_movement_minor,status FROM bank_reconciliations ORDER BY period_end_utc DESC LIMIT ? OFFSET ?").bind(limit).bind(offset).fetch_all(op.connection()).await?;
 rows.into_iter().map(|r|Ok(BankReconciliationRecord{id:r.try_get("id")?,reconciliation_number:r.try_get("reconciliation_number")?,period_start_utc:r.try_get("period_start_utc")?,period_end_utc:r.try_get("period_end_utc")?,statement_opening_minor:r.try_get("statement_opening_minor")?,statement_closing_minor:r.try_get("statement_closing_minor")?,book_movement_minor:r.try_get("book_movement_minor")?,status:r.try_get("status")?})).collect::<Result<Vec<_>,sqlx::Error>>().map_err(AppError::from)
}

#[derive(Debug,Clone,Deserialize)]
pub struct FinanceReportInput{pub from_utc:String,pub to_utc:String}
#[derive(Debug,Clone,Serialize)]
pub struct FinanceReportRecord{
 pub sales_base_minor:i64,pub credit_notes_base_minor:i64,pub net_sales_base_minor:i64,
 pub cogs_base_minor:i64,pub gross_profit_base_minor:i64,pub payments_base_minor:i64,
 pub refunds_base_minor:i64,pub expenses_base_minor:i64,pub supplier_payments_base_minor:i64,
 pub net_cash_flow_base_minor:i64,pub receivables_base_minor:i64,pub payables_base_minor:i64
}
#[tauri::command]
pub async fn get_finance_report(startup:State<'_,AppStartupState>,token:String,input:FinanceReportInput)->Result<FinanceReportRecord,AppError>{
 let token=Zeroizing::new(token);if input.from_utc.len()<20||input.to_utc.len()<20||input.from_utc>=input.to_utc{return Err(AppError::invalid_input());}
 let db=startup.database().ok_or_else(AppError::database_unavailable)?;let mut op=db.acquire_operation().await?;auth_service::require_permission(op.connection(),&token,"reports.read").await.map_err(AppError::from_auth)?;
 let sales:i64=sqlx::query_scalar("SELECT COALESCE(SUM(base_total_minor),0) FROM sales WHERE status='posted' AND created_at_utc>=? AND created_at_utc<?").bind(&input.from_utc).bind(&input.to_utc).fetch_one(op.connection()).await?;
 let credits:i64=sqlx::query_scalar("SELECT COALESCE(SUM(base_amount_minor),0) FROM credit_notes WHERE status='posted' AND created_at_utc>=? AND created_at_utc<?").bind(&input.from_utc).bind(&input.to_utc).fetch_one(op.connection()).await?;
 let cogs:i64=sqlx::query_scalar("SELECT COALESCE(SUM(l.debit_minor-l.credit_minor),0) FROM journal_lines l JOIN journal_entries j ON j.id=l.journal_entry_id JOIN financial_accounts a ON a.id=l.account_id WHERE j.status='posted' AND a.code='5000' AND j.posted_at_utc>=? AND j.posted_at_utc<?").bind(&input.from_utc).bind(&input.to_utc).fetch_one(op.connection()).await?;
 let payments:i64=sqlx::query_scalar("SELECT COALESCE(SUM(base_amount_minor),0) FROM payments WHERE status='posted' AND created_at_utc>=? AND created_at_utc<?").bind(&input.from_utc).bind(&input.to_utc).fetch_one(op.connection()).await?;
 let refunds:i64=sqlx::query_scalar("SELECT COALESCE(SUM(amount_base_minor),0) FROM payment_refunds WHERE created_at_utc>=? AND created_at_utc<?").bind(&input.from_utc).bind(&input.to_utc).fetch_one(op.connection()).await?;
 let expenses:i64=sqlx::query_scalar("SELECT COALESCE(SUM(amount_minor),0) FROM expenses WHERE created_at_utc>=? AND created_at_utc<?").bind(&input.from_utc).bind(&input.to_utc).fetch_one(op.connection()).await?;
 let supplier_payments:i64=sqlx::query_scalar("SELECT COALESCE(SUM(amount_base_minor),0) FROM supplier_payments WHERE created_at_utc>=? AND created_at_utc<?").bind(&input.from_utc).bind(&input.to_utc).fetch_one(op.connection()).await?;
 let receivables:i64=sqlx::query_scalar("SELECT COALESCE(SUM(i.base_total_minor-COALESCE(p.paid,0)-COALESCE(c.credited,0)),0) FROM invoices i LEFT JOIN (SELECT invoice_id,SUM(amount_base_minor) paid FROM payment_allocations GROUP BY invoice_id) p ON p.invoice_id=i.id LEFT JOIN (SELECT invoice_id,SUM(base_amount_minor) credited FROM credit_notes WHERE status='posted' GROUP BY invoice_id) c ON c.invoice_id=i.id WHERE i.status IN ('issued','partially_paid','credited')").fetch_one(op.connection()).await?;
 let payables:i64=sqlx::query_scalar("SELECT COALESCE(SUM(b.base_total_minor-COALESCE(p.paid,0)-COALESCE(c.credited,0)-COALESCE(a.applied,0)),0) FROM supplier_bills b LEFT JOIN (SELECT supplier_bill_id,SUM(amount_base_minor) paid FROM supplier_payment_allocations GROUP BY supplier_bill_id) p ON p.supplier_bill_id=b.id LEFT JOIN (SELECT supplier_bill_id,SUM(base_total_minor) credited FROM supplier_credit_notes WHERE status='posted' GROUP BY supplier_bill_id) c ON c.supplier_bill_id=b.id LEFT JOIN (SELECT supplier_bill_id,SUM(amount_base_minor) applied FROM supplier_credit_allocations GROUP BY supplier_bill_id) a ON a.supplier_bill_id=b.id WHERE b.status<>'cancelled'").fetch_one(op.connection()).await?;
 let net_sales=sales.checked_sub(credits).ok_or_else(AppError::invalid_input)?;let gross=net_sales.checked_sub(cogs).ok_or_else(AppError::invalid_input)?;let net_cash=payments.checked_sub(refunds).and_then(|v|v.checked_sub(supplier_payments)).and_then(|v|v.checked_sub(expenses)).ok_or_else(AppError::invalid_input)?;
 Ok(FinanceReportRecord{sales_base_minor:sales,credit_notes_base_minor:credits,net_sales_base_minor:net_sales,cogs_base_minor:cogs,gross_profit_base_minor:gross,payments_base_minor:payments,refunds_base_minor:refunds,expenses_base_minor:expenses,supplier_payments_base_minor:supplier_payments,net_cash_flow_base_minor:net_cash,receivables_base_minor:receivables,payables_base_minor:payables})
}


#[cfg(test)]
mod supplier_bill_matching_tests {
    use super::supplier_bill_fits_received_value;

    #[test]
    fn linked_supplier_bills_cannot_exceed_posted_received_value() {
        assert!(supplier_bill_fits_received_value(100_000, 0, 100_000));
        assert!(supplier_bill_fits_received_value(100_000, 40_000, 60_000));
        assert!(!supplier_bill_fits_received_value(100_000, 40_000, 60_001));
        assert!(!supplier_bill_fits_received_value(100_000, 100_001, 1));
        assert!(!supplier_bill_fits_received_value(0, 0, 1));
        assert!(!supplier_bill_fits_received_value(100_000, 0, 0));
        assert!(!supplier_bill_fits_received_value(100_000, -1, 1));
    }
}


#[cfg(test)]
mod pos_finance_workflow_tests {
    use super::*;
    use crate::{
        commands::{
            bootstrap_super_admin, create_inventory_item, record_inventory_movement,
            CreateInventoryItemInput, RecordInventoryMovementInput,
        },
        database::DatabaseState,
    };
    use sqlx::{migrate::Migrator, sqlite::SqlitePoolOptions};
    use tauri::Manager;

    static MIGRATOR: Migrator = sqlx::migrate!("./migrations");

    fn run<F>(future: F)
    where
        F: std::future::Future<Output = ()> + Send + 'static,
    {
        tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .expect("test runtime should initialize")
            .block_on(future);
    }

    #[test]
    fn pos_payment_return_and_cash_close_workflow_is_atomic_and_idempotent() {
        run(async {
            let pool = SqlitePoolOptions::new()
                .max_connections(1)
                .connect("sqlite::memory:")
                .await
                .expect("isolated in-memory database should open");
            MIGRATOR.run(&pool).await.expect("migrations should apply");
            let database = DatabaseState::from_test_pool(pool);
            let app = tauri::test::mock_app();
            assert!(app.manage(AppStartupState::ready(database)));
            let startup = app.state::<AppStartupState>();

            let admin = bootstrap_super_admin(
                startup.clone(),
                "finance-workflow-admin".to_owned(),
                "Finance Workflow Admin".to_owned(),
                "test-only-password-with-sufficient-length".to_owned(),
                None,
            )
            .await
            .expect("test Super Admin should be created");

            let customer_id = new_id().expect("customer id should be generated");
            {
                let database = startup.database().expect("test database should be ready");
                let mut operation = database.acquire_operation().await.unwrap();
                sqlx::query(
                    "INSERT INTO customers (id, customer_number, full_name, phone) VALUES (?, 'C-FIN-001', 'Finance Test Customer', '0550000000')",
                )
                .bind(&customer_id)
                .execute(operation.connection())
                .await
                .expect("test customer should be inserted");
            }

            let item = create_inventory_item(
                startup.clone(),
                admin.token.clone(),
                CreateInventoryItemInput {
                    sku: "POS-FIN-001".to_owned(),
                    barcode: None,
                    name: "POS Workflow Test Device".to_owned(),
                    category: "Phones".to_owned(),
                    brand: Some("Test".to_owned()),
                    compatible_models: None,
                    reorder_level: 1,
                    cost_minor: 5_000,
                    sale_price_minor: 10_000,
                },
            )
            .await
            .expect("inventory item should be created");
            record_inventory_movement(
                startup.clone(),
                admin.token.clone(),
                RecordInventoryMovementInput {
                    inventory_item_id: item.id.clone(),
                    quantity_delta: 5,
                    movement_type: "opening".to_owned(),
                    unit_cost_minor: Some(5_000),
                    note: Some("Isolated finance workflow fixture".to_owned()),
                },
            )
            .await
            .expect("opening stock should be recorded");

            let cash_session = open_cash_register(
                startup.clone(),
                admin.token.clone(),
                1_000,
            )
            .await
            .expect("cash register should open");

            let sale_input = PostPosSaleInput {
                operation_uuid: "pos-finance-workflow-operation-001".to_owned(),
                sale_number: "SALE-FIN-001".to_owned(),
                invoice_number: "INV-FIN-001".to_owned(),
                customer_id: Some(customer_id.clone()),
                currency_code: "DZD".to_owned(),
                discount_minor: 0,
                lines: vec![PosSaleLineInput {
                    inventory_item_id: item.id.clone(),
                    quantity: 2,
                }],
            };
            let sale = post_pos_sale(
                startup.clone(),
                admin.token.clone(),
                sale_input.clone(),
            )
            .await
            .expect("POS sale should post");
            assert_eq!(sale.subtotal_minor, 20_000);
            assert_eq!(sale.total_minor, 20_000);
            assert_eq!(sale.base_total_minor, 20_000);

            let retry = post_pos_sale(
                startup.clone(),
                admin.token.clone(),
                sale_input.clone(),
            )
            .await
            .expect("identical POS retry should return the original sale");
            assert_eq!(retry.sale_id, sale.sale_id);
            assert_eq!(retry.invoice_id, sale.invoice_id);

            let conflicting_retry = post_pos_sale(
                startup.clone(),
                admin.token.clone(),
                PostPosSaleInput {
                    lines: vec![PosSaleLineInput {
                        inventory_item_id: item.id.clone(),
                        quantity: 1,
                    }],
                    ..sale_input.clone()
                },
            )
            .await
            .expect_err("same POS operation id with changed payload must be rejected");
            assert_eq!(
                conflicting_retry.code,
                crate::app_error::AppErrorCode::InvalidInput
            );

            let excessive_sale = post_pos_sale(
                startup.clone(),
                admin.token.clone(),
                PostPosSaleInput {
                    operation_uuid: "pos-finance-workflow-operation-002".to_owned(),
                    sale_number: "SALE-FIN-002".to_owned(),
                    invoice_number: "INV-FIN-002".to_owned(),
                    customer_id: Some(customer_id.clone()),
                    currency_code: "DZD".to_owned(),
                    discount_minor: 0,
                    lines: vec![PosSaleLineInput {
                        inventory_item_id: item.id.clone(),
                        quantity: 4,
                    }],
                },
            )
            .await
            .expect_err("sale must not oversell remaining stock");
            assert_eq!(
                excessive_sale.code,
                crate::app_error::AppErrorCode::InvalidInput
            );

            let stock_after_sale = crate::commands::list_inventory_items(
                startup.clone(),
                admin.token.clone(),
                None,
                None,
                false,
                false,
                20,
                0,
            )
            .await
            .expect("inventory should remain readable");
            assert_eq!(stock_after_sale[0].quantity_on_hand, 3);

            let payment = record_payment(
                startup.clone(),
                admin.token.clone(),
                RecordPaymentInput {
                    operation_uuid: "payment-finance-workflow-operation-001".to_owned(),
                    payment_number: "PAY-FIN-001".to_owned(),
                    customer_id: Some(customer_id.clone()),
                    currency_code: "DZD".to_owned(),
                    amount_minor: 5_000,
                    method: "cash".to_owned(),
                    reference_text: None,
                    allocations: vec![PaymentAllocationInput {
                        invoice_id: sale.invoice_id.clone(),
                        amount_base_minor: 5_000,
                    }],
                },
            )
            .await
            .expect("customer payment should post and allocate");
            assert_eq!(payment.unallocated_base_minor, 0);

            let overpayment = record_payment(
                startup.clone(),
                admin.token.clone(),
                RecordPaymentInput {
                    operation_uuid: "payment-finance-workflow-operation-002".to_owned(),
                    payment_number: "PAY-FIN-002".to_owned(),
                    customer_id: Some(customer_id.clone()),
                    currency_code: "DZD".to_owned(),
                    amount_minor: 16_000,
                    method: "cash".to_owned(),
                    reference_text: None,
                    allocations: vec![PaymentAllocationInput {
                        invoice_id: sale.invoice_id.clone(),
                        amount_base_minor: 16_000,
                    }],
                },
            )
            .await
            .expect_err("allocations must not overpay the invoice");
            assert_eq!(
                overpayment.code,
                crate::app_error::AppErrorCode::InvalidInput
            );

            let invoice_line_id: String = {
                let database = startup.database().expect("test database should be ready");
                let mut operation = database.acquire_operation().await.unwrap();
                sqlx::query_scalar("SELECT id FROM invoice_lines WHERE invoice_id = ?")
                    .bind(&sale.invoice_id)
                    .fetch_one(operation.connection())
                    .await
                    .expect("posted invoice line should exist")
            };

            let credit_note = create_credit_note(
                startup.clone(),
                admin.token.clone(),
                CreateCreditNoteInput {
                    credit_note_number: "CN-FIN-001".to_owned(),
                    invoice_id: sale.invoice_id.clone(),
                    reason: "One item returned in the isolated workflow test".to_owned(),
                    restock: true,
                    lines: vec![CreditNoteLineInput {
                        invoice_line_id: invoice_line_id.clone(),
                        quantity: 1,
                    }],
                },
            )
            .await
            .expect("partial customer return should post and restock inventory");
            assert_eq!(credit_note.amount_minor, 10_000);

            let excessive_credit = create_credit_note(
                startup.clone(),
                admin.token.clone(),
                CreateCreditNoteInput {
                    credit_note_number: "CN-FIN-002".to_owned(),
                    invoice_id: sale.invoice_id.clone(),
                    reason: "Must exceed remaining returnable quantity".to_owned(),
                    restock: true,
                    lines: vec![CreditNoteLineInput {
                        invoice_line_id,
                        quantity: 2,
                    }],
                },
            )
            .await
            .expect_err("credit notes must not return more than the sold quantity");
            assert_eq!(
                excessive_credit.code,
                crate::app_error::AppErrorCode::InvalidInput
            );

            let refund_id = record_payment_refund(
                startup.clone(),
                admin.token.clone(),
                RecordRefundInput {
                    refund_number: "REF-FIN-001".to_owned(),
                    payment_id: payment.id.clone(),
                    amount_base_minor: 1_000,
                    method: "cash".to_owned(),
                    reason: "Partial refund from the isolated workflow test".to_owned(),
                },
            )
            .await
            .expect("partial payment refund should post");

            let excessive_refund = record_payment_refund(
                startup.clone(),
                admin.token.clone(),
                RecordRefundInput {
                    refund_number: "REF-FIN-002".to_owned(),
                    payment_id: payment.id,
                    amount_base_minor: 5_000,
                    method: "cash".to_owned(),
                    reason: "Must exceed the remaining refundable amount".to_owned(),
                },
            )
            .await
            .expect_err("refunds must not exceed the unrefunded payment amount");
            assert_eq!(
                excessive_refund.code,
                crate::app_error::AppErrorCode::InvalidInput
            );

            let invoices = list_invoices(
                startup.clone(),
                admin.token.clone(),
                20,
                0,
            )
            .await
            .expect("issued invoice should remain readable");
            let invoice = invoices
                .iter()
                .find(|row| row.id == sale.invoice_id)
                .expect("sale invoice should be listed");
            assert_eq!(invoice.paid_base_minor, 5_000);
            assert_eq!(invoice.credited_base_minor, 10_000);
            assert_eq!(invoice.balance_base_minor, 5_000);

            let final_stock = crate::commands::list_inventory_items(
                startup.clone(),
                admin.token.clone(),
                None,
                None,
                false,
                false,
                20,
                0,
            )
            .await
            .expect("inventory should reflect the posted return");
            assert_eq!(final_stock[0].quantity_on_hand, 4);

            let expected_cash = close_cash_register(
                startup.clone(),
                admin.token.clone(),
                cash_session,
                1,
                5_000,
            )
            .await
            .expect("cash register should close against the exact expected balance");
            assert_eq!(expected_cash, 5_000);

            let (journal_count, unbalanced_count): (i64, i64) = {
                let database = startup.database().expect("test database should remain ready");
                let mut operation = database.acquire_operation().await.unwrap();
                let count: i64 = sqlx::query_scalar(
                    "SELECT COUNT(*) FROM journal_entries WHERE status = 'posted'",
                )
                .fetch_one(operation.connection())
                .await
                .unwrap();
                let unbalanced: i64 = sqlx::query_scalar(
                    "SELECT COUNT(*) FROM journal_entries je WHERE je.status = 'posted' AND (SELECT COALESCE(SUM(jl.debit_minor), 0) FROM journal_lines jl WHERE jl.journal_entry_id = je.id) != (SELECT COALESCE(SUM(jl.credit_minor), 0) FROM journal_lines jl WHERE jl.journal_entry_id = je.id)",
                )
                .fetch_one(operation.connection())
                .await
                .unwrap();
                (count, unbalanced)
            };
            assert!(journal_count >= 4, "sale, payment, credit note and refund should post journal entries");
            assert_eq!(unbalanced_count, 0, "every posted journal entry must balance");

            let refund_count: i64 = {
                let database = startup.database().expect("test database should remain ready");
                let mut operation = database.acquire_operation().await.unwrap();
                sqlx::query_scalar("SELECT COUNT(*) FROM payment_refunds WHERE id = ?")
                    .bind(refund_id)
                    .fetch_one(operation.connection())
                    .await
                    .unwrap()
            };
            assert_eq!(refund_count, 1);

            let report = get_finance_report(
                startup.clone(),
                admin.token.clone(),
                FinanceReportInput {
                    from_utc: "2000-01-01T00:00:00Z".to_owned(),
                    to_utc: "2100-01-01T00:00:00Z".to_owned(),
                },
            )
            .await
            .expect("finance report should reconcile the isolated posted workflow");

            assert_eq!(report.sales_base_minor, 20_000);
            assert_eq!(report.credit_notes_base_minor, 10_000);
            assert_eq!(report.net_sales_base_minor, 10_000);
            assert!(report.cogs_base_minor > 0);
            assert_eq!(
                report.gross_profit_base_minor,
                report.net_sales_base_minor - report.cogs_base_minor
            );
            assert_eq!(report.payments_base_minor, 5_000);
            assert_eq!(report.refunds_base_minor, 1_000);
            assert_eq!(report.net_cash_flow_base_minor, 4_000);
            assert_eq!(report.receivables_base_minor, 5_000);
            assert_eq!(report.payables_base_minor, 0);

            if let Some(database) = startup.database() {
                database.shutdown().await;
            }
        });
    }
}


#[cfg(test)]
mod supplier_bill_receipt_workflow_tests {
    use super::*;
    use crate::commands::bootstrap_super_admin;
    use crate::database::DatabaseState;
    use sqlx::{migrate::Migrator, sqlite::SqlitePoolOptions};
    use tauri::Manager;

    static MIGRATOR: Migrator = sqlx::migrate!("./migrations");

    fn run<F>(future: F)
    where
        F: std::future::Future<Output = ()> + Send + 'static,
    {
        tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .expect("test runtime should initialize")
            .block_on(future);
    }

    #[test]
    fn supplier_bill_posts_exact_receipt_provenance_and_enforces_remaining_quantity() {
        run(async {
            let pool = SqlitePoolOptions::new()
                .max_connections(1)
                .connect("sqlite::memory:")
                .await
                .expect("isolated in-memory database should open");
            MIGRATOR.run(&pool).await.expect("migrations should apply");
            let database = DatabaseState::from_test_pool(pool);
            let app = tauri::test::mock_app();
            assert!(app.manage(AppStartupState::ready(database)));
            let startup = app.state::<AppStartupState>();
            let admin = bootstrap_super_admin(
                startup.clone(),
                "supplier-bill-test-admin".to_owned(),
                "Supplier Bill Test Admin".to_owned(),
                "test-only-password-with-sufficient-length".to_owned(),
                None,
            ).await.expect("test administrator should be created");

            let supplier_id = "00000000-0000-4000-8000-000000000a01";
            let item_id = "00000000-0000-4000-8000-000000000a02";
            let order_id = "00000000-0000-4000-8000-000000000a03";
            let order_line_id = "00000000-0000-4000-8000-000000000a04";
            let receipt_id = "00000000-0000-4000-8000-000000000a05";
            let receipt_line_id = "00000000-0000-4000-8000-000000000a06";

            {
                let database = startup.database().expect("test database should be ready");
                let mut operation = database.acquire_operation().await.unwrap();
                sqlx::query("INSERT INTO suppliers(id,supplier_code,name) VALUES(?,?,?)")
                    .bind(supplier_id).bind("SUP-BILL-CMD").bind("Supplier Bill Command Test")
                    .execute(operation.connection()).await.unwrap();
                sqlx::query("INSERT INTO inventory_items(id,sku,name,category,cost_minor,sale_price_minor) VALUES(?,?,?,?,?,?)")
                    .bind(item_id).bind("BILL-CMD-ITEM").bind("Bill Command Item")
                    .bind("spares").bind(500_i64).bind(800_i64)
                    .execute(operation.connection()).await.unwrap();
                sqlx::query("INSERT INTO purchase_orders(id,po_number,supplier_id,created_by_user_id) VALUES(?,?,?,?)")
                    .bind(order_id).bind("PO-BILL-CMD").bind(supplier_id).bind(&admin.user.id)
                    .execute(operation.connection()).await.unwrap();
                sqlx::query("INSERT INTO purchase_order_lines(id,purchase_order_id,inventory_item_id,sku_snapshot,name_snapshot,unit_cost_minor,ordered_quantity) VALUES(?,?,?,?,?,?,?)")
                    .bind(order_line_id).bind(order_id).bind(item_id).bind("BILL-CMD-ITEM")
                    .bind("Bill Command Item").bind(500_i64).bind(3_i64)
                    .execute(operation.connection()).await.unwrap();
                sqlx::query("UPDATE purchase_orders SET status='ordered',ordered_at_utc=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id=?")
                    .bind(order_id).execute(operation.connection()).await.unwrap();
                sqlx::query("INSERT INTO purchase_receipts(id,receipt_number,purchase_order_id,created_by_user_id) VALUES(?,?,?,?)")
                    .bind(receipt_id).bind("RCPT-BILL-CMD").bind(order_id).bind(&admin.user.id)
                    .execute(operation.connection()).await.unwrap();
                sqlx::query("INSERT INTO purchase_receipt_lines(id,receipt_id,purchase_order_line_id,received_quantity,unit_cost_minor) VALUES(?,?,?,?,?)")
                    .bind(receipt_line_id).bind(receipt_id).bind(order_line_id)
                    .bind(3_i64).bind(500_i64)
                    .execute(operation.connection()).await.unwrap();
                sqlx::query("UPDATE purchase_receipts SET status='posted',received_at_utc=strftime('%Y-%m-%dT%H:%M:%fZ','now'),posted_by_user_id=? WHERE id=?")
                    .bind(&admin.user.id).bind(receipt_id)
                    .execute(operation.connection()).await.unwrap();
                sqlx::query("UPDATE purchase_order_lines SET received_quantity=3 WHERE id=?")
                    .bind(order_line_id).execute(operation.connection()).await.unwrap();
                sqlx::query("UPDATE purchase_orders SET status='partially_received' WHERE id=?")
                    .bind(order_id).execute(operation.connection()).await.unwrap();
            }

            let billable = list_supplier_billable_receipt_lines(
                startup.clone(), admin.token.clone(), order_id.to_owned(),
            ).await.expect("posted receipt lines should be billable");
            assert_eq!(billable.len(), 1);
            assert_eq!(billable[0].remaining_quantity, 3);
            assert_eq!(billable[0].unit_cost_minor, 500);

            let bill_id = create_supplier_bill(
                startup.clone(), admin.token.clone(),
                CreateSupplierBillInput {
                    bill_number: "BILL-CMD-001".to_owned(),
                    supplier_id: supplier_id.to_owned(),
                    purchase_order_id: Some(order_id.to_owned()),
                    currency_code: "DZD".to_owned(),
                    total_minor: 1_000,
                    due_at_utc: None,
                    description: "Receipt-linked supplier invoice".to_owned(),
                    lines: Some(vec![SupplierBillReceiptLineInput {
                        purchase_receipt_line_id: receipt_line_id.to_owned(),
                        invoiced_quantity: 2,
                    }]),
                },
            ).await.expect("valid receipt-linked supplier bill should post");

            let database = startup.database().expect("test database should be ready");
            let mut operation = database.acquire_operation().await.unwrap();
            let line = sqlx::query(
                "SELECT purchase_order_line_id,purchase_receipt_line_id,inventory_item_id,
                        invoiced_quantity,unit_cost_minor,amount_minor,base_amount_minor
                 FROM supplier_bill_lines WHERE bill_id=?"
            ).bind(&bill_id).fetch_one(operation.connection()).await.unwrap();
            assert_eq!(line.try_get::<String, _>("purchase_order_line_id").unwrap(), order_line_id);
            assert_eq!(line.try_get::<String, _>("purchase_receipt_line_id").unwrap(), receipt_line_id);
            assert_eq!(line.try_get::<String, _>("inventory_item_id").unwrap(), item_id);
            assert_eq!(line.try_get::<i64, _>("invoiced_quantity").unwrap(), 2);
            assert_eq!(line.try_get::<i64, _>("unit_cost_minor").unwrap(), 500);
            assert_eq!(line.try_get::<i64, _>("amount_minor").unwrap(), 1_000);
            assert_eq!(line.try_get::<i64, _>("base_amount_minor").unwrap(), 1_000);

            let journal_totals = sqlx::query(
                "SELECT SUM(jl.debit_minor) AS debit,SUM(jl.credit_minor) AS credit
                 FROM journal_lines jl JOIN journal_entries je ON je.id=jl.journal_entry_id
                 WHERE je.source_type='supplier_bill' AND je.source_id=?"
            ).bind(&bill_id).fetch_one(operation.connection()).await.unwrap();
            assert_eq!(journal_totals.try_get::<i64, _>("debit").unwrap(), 1_000);
            assert_eq!(journal_totals.try_get::<i64, _>("credit").unwrap(), 1_000);
            drop(operation);

            let remaining = list_supplier_billable_receipt_lines(
                startup.clone(), admin.token.clone(), order_id.to_owned(),
            ).await.expect("remaining receipt quantity should load");
            assert_eq!(remaining[0].invoiced_quantity, 2);
            assert_eq!(remaining[0].remaining_quantity, 1);

            let second_bill = create_supplier_bill(
                startup.clone(), admin.token.clone(),
                CreateSupplierBillInput {
                    bill_number: "BILL-CMD-002".to_owned(),
                    supplier_id: supplier_id.to_owned(),
                    purchase_order_id: Some(order_id.to_owned()),
                    currency_code: "DZD".to_owned(),
                    total_minor: 500,
                    due_at_utc: None,
                    description: "Final receipt quantity".to_owned(),
                    lines: Some(vec![SupplierBillReceiptLineInput {
                        purchase_receipt_line_id: receipt_line_id.to_owned(),
                        invoiced_quantity: 1,
                    }]),
                },
            ).await.expect("remaining received quantity should be billable");
            assert_ne!(bill_id, second_bill);

            let excessive = create_supplier_bill(
                startup.clone(), admin.token.clone(),
                CreateSupplierBillInput {
                    bill_number: "BILL-CMD-003".to_owned(),
                    supplier_id: supplier_id.to_owned(),
                    purchase_order_id: Some(order_id.to_owned()),
                    currency_code: "DZD".to_owned(),
                    total_minor: 500,
                    due_at_utc: None,
                    description: "Excess quantity must fail".to_owned(),
                    lines: Some(vec![SupplierBillReceiptLineInput {
                        purchase_receipt_line_id: receipt_line_id.to_owned(),
                        invoiced_quantity: 1,
                    }]),
                },
            ).await;
            assert!(excessive.is_err(), "invoicing beyond the posted receipt quantity must fail");

            let mismatched_total = create_supplier_bill(
                startup, admin.token,
                CreateSupplierBillInput {
                    bill_number: "BILL-CMD-004".to_owned(),
                    supplier_id: supplier_id.to_owned(),
                    purchase_order_id: Some(order_id.to_owned()),
                    currency_code: "DZD".to_owned(),
                    total_minor: 501,
                    due_at_utc: None,
                    description: "Header and lines must balance".to_owned(),
                    lines: Some(vec![SupplierBillReceiptLineInput {
                        purchase_receipt_line_id: receipt_line_id.to_owned(),
                        invoiced_quantity: 1,
                    }]),
                },
            ).await;
            assert!(mismatched_total.is_err(), "bill header total must equal receipt line totals");
        });
    }
}


#[cfg(test)]
mod cross_module_shop_workflow_tests {
    use super::*;
    use crate::{
        commands::{
            bootstrap_super_admin, consume_repair_part, create_customer, create_device,
            create_inventory_item, create_repair_order, record_inventory_movement,
            transition_repair_status, ConsumeRepairPartInput, CreateCustomerInput,
            CreateInventoryItemInput, CreateRepairOrderInput, DeviceInput,
            RecordInventoryMovementInput,
        },
        database::DatabaseState,
        purchasing::{
            create_purchase_order, create_purchase_receipt, create_supplier, place_purchase_order,
            post_purchase_receipt, CreatePurchaseOrderInput, CreatePurchaseReceiptInput,
            CreateSupplierInput, PurchaseOrderLineInput, PurchaseReceiptLineInput,
        },
    };
    use sqlx::{migrate::Migrator, sqlite::SqlitePoolOptions};
    use tauri::Manager;

    static MIGRATOR: Migrator = sqlx::migrate!("./migrations");

    #[test]
    fn purchase_receipt_repair_part_and_pos_sale_share_one_stock_ledger() {
        tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .expect("test runtime should initialize")
            .block_on(async {
                let pool = SqlitePoolOptions::new()
                    .max_connections(1)
                    .connect("sqlite::memory:")
                    .await
                    .expect("isolated in-memory database should open");
                MIGRATOR.run(&pool).await.expect("migrations should apply");

                let app = tauri::test::mock_app();
                assert!(app.manage(AppStartupState::ready(DatabaseState::from_test_pool(pool))));
                let startup = app.state::<AppStartupState>();
                let admin = bootstrap_super_admin(
                    startup.clone(),
                    "cross-workflow-admin".to_owned(),
                    "Cross Workflow Admin".to_owned(),
                    "test-only-password-with-sufficient-length".to_owned(),
                    None,
                )
                .await
                .expect("test Super Admin should be created");

                let customer = create_customer(
                    startup.clone(),
                    admin.token.clone(),
                    CreateCustomerInput {
                        customer_number: "C-XFLOW-001".to_owned(),
                        full_name: "Cross Workflow Customer".to_owned(),
                        phone: "0550000201".to_owned(),
                        email: None,
                        address: None,
                        notes: None,
                    },
                )
                .await
                .expect("customer should be created");
                let device = create_device(
                    startup.clone(),
                    admin.token.clone(),
                    DeviceInput {
                        customer_id: customer.id.clone(),
                        device_type: "phone".to_owned(),
                        brand: "Test".to_owned(),
                        model: "Workflow One".to_owned(),
                        serial_number: Some("XFLOW-SN-001".to_owned()),
                        imei: None,
                        color: None,
                        notes: None,
                    },
                )
                .await
                .expect("customer device should be created");

                let item = create_inventory_item(
                    startup.clone(),
                    admin.token.clone(),
                    CreateInventoryItemInput {
                        sku: "XFLOW-PART-001".to_owned(),
                        barcode: None,
                        name: "Universal charging port".to_owned(),
                        category: "spare_parts".to_owned(),
                        brand: Some("Test".to_owned()),
                        compatible_models: None,
                        reorder_level: 1,
                        cost_minor: 1_000,
                        sale_price_minor: 1_800,
                    },
                )
                .await
                .expect("inventory item should be created");
                record_inventory_movement(
                    startup.clone(),
                    admin.token.clone(),
                    RecordInventoryMovementInput {
                        inventory_item_id: item.id.clone(),
                        quantity_delta: 4,
                        movement_type: "opening".to_owned(),
                        unit_cost_minor: Some(1_000),
                        note: Some("Cross-workflow opening stock".to_owned()),
                    },
                )
                .await
                .expect("opening stock should be recorded");

                let supplier = create_supplier(
                    startup.clone(),
                    admin.token.clone(),
                    CreateSupplierInput {
                        supplier_code: "SUP-XFLOW-001".to_owned(),
                        name: "Cross Workflow Supplier".to_owned(),
                        phone: None,
                        email: None,
                        address: None,
                        notes: None,
                    },
                )
                .await
                .expect("supplier should be created");
                let order = create_purchase_order(
                    startup.clone(),
                    admin.token.clone(),
                    CreatePurchaseOrderInput {
                        po_number: "PO-XFLOW-001".to_owned(),
                        supplier_id: supplier.id,
                        notes: Some("Receive stock for integrated workflow".to_owned()),
                        lines: vec![PurchaseOrderLineInput {
                            inventory_item_id: item.id.clone(),
                            ordered_quantity: 6,
                            unit_cost_minor: 1_000,
                        }],
                    },
                )
                .await
                .expect("purchase order should be created");
                let placed = place_purchase_order(
                    startup.clone(),
                    admin.token.clone(),
                    order.id.clone(),
                    order.version,
                )
                .await
                .expect("purchase order should be placed");
                let receipt = create_purchase_receipt(
                    startup.clone(),
                    admin.token.clone(),
                    CreatePurchaseReceiptInput {
                        receipt_number: "GRN-XFLOW-001".to_owned(),
                        purchase_order_id: order.id,
                        notes: None,
                        lines: vec![PurchaseReceiptLineInput {
                            purchase_order_line_id: placed.lines[0].id.clone(),
                            received_quantity: 6,
                            unit_cost_minor: 1_000,
                        }],
                    },
                )
                .await
                .expect("receipt should be created from the placed order");
                let posted_receipt = post_purchase_receipt(
                    startup.clone(),
                    admin.token.clone(),
                    receipt.id,
                    receipt.version,
                )
                .await
                .expect("purchase receipt should post to the stock ledger");
                assert_eq!(posted_receipt.status, "posted");

                let repair = create_repair_order(
                    startup.clone(),
                    admin.token.clone(),
                    CreateRepairOrderInput {
                        job_number: "JOB-XFLOW-001".to_owned(),
                        customer_id: customer.id,
                        device_id: device.id,
                        problem_description: "Charging port does not work".to_owned(),
                        promised_at_utc: None,
                        estimated_cost_minor: Some(3_500),
                    },
                )
                .await
                .expect("repair job should be created");
                let diagnosing = transition_repair_status(
                    startup.clone(),
                    admin.token.clone(),
                    repair.id.clone(),
                    repair.version,
                    "diagnosing".to_owned(),
                    None,
                )
                .await
                .expect("repair job should enter diagnosis");
                let in_repair = transition_repair_status(
                    startup.clone(),
                    admin.token.clone(),
                    repair.id.clone(),
                    diagnosing.version,
                    "in_repair".to_owned(),
                    None,
                )
                .await
                .expect("repair job should enter repair");
                assert_eq!(in_repair.status, "in_repair");

                let repair_use = ConsumeRepairPartInput {
                    operation_uuid: "00000000-0000-4000-8000-000000000901".to_owned(),
                    repair_order_id: repair.id,
                    inventory_item_id: item.id.clone(),
                    quantity: 2,
                };
                consume_repair_part(startup.clone(), admin.token.clone(), repair_use.clone())
                    .await
                    .expect("repair should consume two parts");
                consume_repair_part(startup.clone(), admin.token.clone(), repair_use)
                    .await
                    .expect("retry should be idempotent and not consume stock twice");

                let sale = post_pos_sale(
                    startup.clone(),
                    admin.token.clone(),
                    PostPosSaleInput {
                        operation_uuid: "pos-cross-workflow-operation-001".to_owned(),
                        sale_number: "SALE-XFLOW-001".to_owned(),
                        invoice_number: "INV-XFLOW-001".to_owned(),
                        customer_id: None,
                        currency_code: "DZD".to_owned(),
                        discount_minor: 0,
                        lines: vec![PosSaleLineInput {
                            inventory_item_id: item.id.clone(),
                            quantity: 3,
                        }],
                    },
                )
                .await
                .expect("POS sale should use the remaining stock");
                assert_eq!(sale.total_minor, 5_400);

                let excessive_sale = post_pos_sale(
                    startup.clone(),
                    admin.token.clone(),
                    PostPosSaleInput {
                        operation_uuid: "pos-cross-workflow-operation-002".to_owned(),
                        sale_number: "SALE-XFLOW-002".to_owned(),
                        invoice_number: "INV-XFLOW-002".to_owned(),
                        customer_id: None,
                        currency_code: "DZD".to_owned(),
                        discount_minor: 0,
                        lines: vec![PosSaleLineInput {
                            inventory_item_id: item.id.clone(),
                            quantity: 6,
                        }],
                    },
                )
                .await
                .expect_err("POS must not sell more than the remaining stock");
                assert_eq!(excessive_sale.code, crate::app_error::AppErrorCode::InvalidInput);

                let database = startup.database().expect("test database should remain ready");
                let mut operation = database.acquire_operation().await.unwrap();
                let final_stock: i64 = sqlx::query_scalar(
                    "SELECT quantity_on_hand FROM inventory_items WHERE id = ?",
                )
                .bind(&item.id)
                .fetch_one(operation.connection())
                .await
                .unwrap();
                assert_eq!(final_stock, 5, "4 opening + 6 received - 2 repair - 3 sale = 5");

                let repair_movements: i64 = sqlx::query_scalar(
                    "SELECT COUNT(*) FROM inventory_movements WHERE reference_type='repair_order_use' AND inventory_item_id=?",
                )
                .bind(&item.id)
                .fetch_one(operation.connection())
                .await
                .unwrap();
                assert_eq!(repair_movements, 1, "idempotent retry must not duplicate repair use");

                let posted_receipt_journal: i64 = sqlx::query_scalar(
                    "SELECT COUNT(*) FROM journal_entries WHERE source_type='purchase_receipt' AND status='posted'",
                )
                .fetch_one(operation.connection())
                .await
                .unwrap();
                assert_eq!(posted_receipt_journal, 1);

                let unbalanced_journals: i64 = sqlx::query_scalar(
                    "SELECT COUNT(*) FROM journal_entries je WHERE je.status='posted' AND (SELECT COALESCE(SUM(debit_minor),0) FROM journal_lines WHERE journal_entry_id=je.id) != (SELECT COALESCE(SUM(credit_minor),0) FROM journal_lines WHERE journal_entry_id=je.id)",
                )
                .fetch_one(operation.connection())
                .await
                .unwrap();
                assert_eq!(unbalanced_journals, 0, "all posted journals must balance");
                drop(operation);
                database.shutdown().await;
            });
    }
}

#[cfg(test)]
mod finance_command_rbac_tests {
    use super::*;
    use crate::{
        app_error::AppErrorCode,
        commands::{bootstrap_super_admin, create_employee, login},
        database::DatabaseState,
    };
    use sqlx::{migrate::Migrator, sqlite::SqlitePoolOptions};
    use tauri::Manager;

    static MIGRATOR: Migrator = sqlx::migrate!("./migrations");

    fn run<F>(future: F)
    where
        F: std::future::Future<Output = ()> + Send + 'static,
    {
        tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .expect("test runtime should initialize")
            .block_on(future);
    }

    #[test]
    fn expense_mutation_denies_salesperson_on_direct_invocation_without_persisting() {
        run(async {
            let pool = SqlitePoolOptions::new()
                .max_connections(1)
                .connect("sqlite::memory:")
                .await
                .expect("isolated in-memory database should open");
            MIGRATOR.run(&pool).await.expect("migrations should apply");

            let database = DatabaseState::from_test_pool(pool);
            let app = tauri::test::mock_app();
            assert!(app.manage(AppStartupState::ready(database)));
            let startup = app.state::<AppStartupState>();

            let owner = bootstrap_super_admin(
                startup.clone(),
                "finance-rbac-owner".to_owned(),
                "Finance RBAC Owner".to_owned(),
                "test-only-password-with-sufficient-length".to_owned(),
                None,
            )
            .await
            .expect("test Super Admin should be created");

            create_employee(
                startup.clone(),
                owner.token,
                "finance-rbac-salesperson".to_owned(),
                "Finance RBAC Salesperson".to_owned(),
                "salesperson-test-password-with-sufficient-length".to_owned(),
                "salesperson".to_owned(),
            )
            .await
            .expect("salesperson should be created");

            let salesperson = login(
                startup.clone(),
                "finance-rbac-salesperson".to_owned(),
                "salesperson-test-password-with-sufficient-length".to_owned(),
                None,
            )
            .await
            .expect("salesperson should be able to sign in");

            let denied = create_expense(
                startup.clone(),
                salesperson.token,
                CreateExpenseInput {
                    operation_uuid: "finance-rbac-expense-operation-001".to_owned(),
                    expense_number: "EXP-RBAC-001".to_owned(),
                    category: "Supplies".to_owned(),
                    description: "Must not be recorded".to_owned(),
                    amount_minor: 1_500,
                    method: "cash".to_owned(),
                    reference_text: None,
                },
            )
            .await
            .expect_err("salesperson must not create expenses by direct invocation");
            assert_eq!(denied.code, AppErrorCode::PermissionDenied);

            let database = startup
                .database()
                .expect("test database should remain available");
            let persisted_count: i64 = sqlx::query_scalar(
                "SELECT COUNT(*) FROM expenses WHERE expense_number = 'EXP-RBAC-001'",
            )
            .fetch_one(database.test_pool())
            .await
            .expect("test database should be queryable after the denied command");
            assert_eq!(
                persisted_count, 0,
                "a denied direct mutation must not persist an expense"
            );

            let journal_count: i64 = sqlx::query_scalar(
                "SELECT COUNT(*) FROM journal_entries WHERE source_type = 'expense'",
            )
            .fetch_one(database.test_pool())
            .await
            .expect("journal entries should be queryable after the denied command");
            assert_eq!(
                journal_count, 0,
                "a denied direct mutation must not post an expense journal"
            );

            if let Some(database) = startup.database() {
                database.shutdown().await;
            }
        });
    }
}
