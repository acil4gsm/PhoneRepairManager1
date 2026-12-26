//! Supplier and purchasing commands. Every posting is atomic with stock and audit updates.
use serde::{Deserialize, Serialize};
use sqlx::{Connection, Row};
use tauri::State;
use zeroize::Zeroizing;

use crate::finance::{post_journal, JournalLine};
use crate::{
    app_error::AppError,
    auth_service,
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

fn receipt_sql_error(error: sqlx::Error, stage: &str) -> AppError {
    #[cfg(test)]
    eprintln!("purchase receipt creation failed at {stage}: {error:?}");
    let _ = stage;
    AppError::from(error)
}

fn valid_text(value: &str, max: usize) -> bool {
    !value.trim().is_empty() && value.trim().chars().count() <= max
}

#[derive(Debug, Clone, Serialize)]
pub struct SupplierRecord {
    pub id: String,
    pub supplier_code: String,
    pub name: String,
    pub phone: Option<String>,
    pub email: Option<String>,
    pub address: Option<String>,
    pub notes: Option<String>,
    pub is_active: bool,
    pub created_at_utc: String,
    pub updated_at_utc: String,
    pub version: i64,
}

fn supplier_from_row(row: sqlx::sqlite::SqliteRow) -> Result<SupplierRecord, sqlx::Error> {
    Ok(SupplierRecord {
        id: row.try_get("id")?,
        supplier_code: row.try_get("supplier_code")?,
        name: row.try_get("name")?,
        phone: row.try_get("phone")?,
        email: row.try_get("email")?,
        address: row.try_get("address")?,
        notes: row.try_get("notes")?,
        is_active: row.try_get::<i64, _>("is_active")? == 1,
        created_at_utc: row.try_get("created_at_utc")?,
        updated_at_utc: row.try_get("updated_at_utc")?,
        version: row.try_get("version")?,
    })
}

#[derive(Debug, Clone, Deserialize)]
pub struct CreateSupplierInput {
    pub supplier_code: String,
    pub name: String,
    pub phone: Option<String>,
    pub email: Option<String>,
    pub address: Option<String>,
    pub notes: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct UpdateSupplierInput {
    pub supplier_id: String,
    pub expected_version: i64,
    pub supplier_code: String,
    pub name: String,
    pub phone: Option<String>,
    pub email: Option<String>,
    pub address: Option<String>,
    pub notes: Option<String>,
}

fn validate_supplier(input: &CreateSupplierInput) -> Result<(), AppError> {
    if !valid_text(&input.supplier_code, 64)
        || !valid_text(&input.name, 160)
        || input.phone.as_deref().is_some_and(|v| v.trim().chars().count() > 40)
        || input.email.as_deref().is_some_and(|v| v.trim().chars().count() > 254 || (!v.trim().is_empty() && !v.contains('@')))
        || input.address.as_deref().is_some_and(|v| v.trim().chars().count() > 500)
        || input.notes.as_deref().is_some_and(|v| v.chars().count() > 2000)
    {
        return Err(AppError::invalid_input());
    }
    Ok(())
}

#[tauri::command]
pub async fn list_suppliers(
    startup: State<'_, AppStartupState>, token: String, search: Option<String>,
    include_inactive: bool, limit: i64, offset: i64,
) -> Result<Vec<SupplierRecord>, AppError> {
    let token = Zeroizing::new(token);
    if !(1..=100).contains(&limit) || offset < 0 || search.as_ref().is_some_and(|v| v.len() > 120) {
        return Err(AppError::invalid_input());
    }
    let database = startup.database().ok_or_else(AppError::database_unavailable)?;
    let mut operation = database.acquire_operation().await?;
    auth_service::require_permission(operation.connection(), &token, "purchasing.read").await.map_err(AppError::from_auth)?;
    let pattern = search.as_deref().map(|v| format!("%{}%", v.trim())).filter(|v| v != "%%");
    let rows = sqlx::query("SELECT id, supplier_code, name, phone, email, address, notes, is_active, created_at_utc, updated_at_utc, version FROM suppliers WHERE (? IS NULL OR supplier_code LIKE ? COLLATE NOCASE OR name LIKE ? COLLATE NOCASE OR phone LIKE ?) AND (? = 1 OR is_active = 1) ORDER BY name COLLATE NOCASE, supplier_code LIMIT ? OFFSET ?")
        .bind(pattern.as_deref()).bind(pattern.as_deref()).bind(pattern.as_deref()).bind(pattern.as_deref())
        .bind(if include_inactive { 1_i64 } else { 0_i64 }).bind(limit).bind(offset).fetch_all(operation.connection()).await?;
    rows.into_iter().map(supplier_from_row).collect::<Result<Vec<_>, _>>().map_err(AppError::from)
}

#[tauri::command]
pub async fn create_supplier(startup: State<'_, AppStartupState>, token: String, input: CreateSupplierInput) -> Result<SupplierRecord, AppError> {
    validate_supplier(&input)?;
    let token = Zeroizing::new(token);
    let database = startup.database().ok_or_else(AppError::database_unavailable)?;
    let mut operation = database.acquire_operation().await?;
    let session = auth_service::require_permission(operation.connection(), &token, "purchasing.manage").await.map_err(AppError::from_auth)?;
    let id = new_id()?;
    let mut tx = operation.connection().begin().await?;
    sqlx::query("INSERT INTO suppliers (id, supplier_code, name, phone, email, address, notes) VALUES (?, ?, ?, ?, ?, ?, ?)")
        .bind(&id).bind(input.supplier_code.trim()).bind(input.name.trim())
        .bind(input.phone.as_deref().map(str::trim).filter(|v| !v.is_empty()))
        .bind(input.email.as_deref().map(str::trim).filter(|v| !v.is_empty()))
        .bind(input.address.as_deref().map(str::trim).filter(|v| !v.is_empty()))
        .bind(input.notes.as_deref().map(str::trim).filter(|v| !v.is_empty()))
        .execute(&mut *tx).await?;
    auth_service::insert_audit(&mut tx, Some(&session.user.id), None, "purchasing.supplier.create", "supplier", Some(&id), "success", None).await?;
    let row = sqlx::query("SELECT id, supplier_code, name, phone, email, address, notes, is_active, created_at_utc, updated_at_utc, version FROM suppliers WHERE id = ?").bind(&id).fetch_one(&mut *tx).await?;
    let record = supplier_from_row(row)?;
    tx.commit().await?;
    Ok(record)
}

#[tauri::command]
pub async fn update_supplier(startup: State<'_, AppStartupState>, token: String, input: UpdateSupplierInput) -> Result<SupplierRecord, AppError> {
    if input.supplier_id.len() != 36 || input.expected_version < 1 { return Err(AppError::invalid_input()); }
    let candidate = CreateSupplierInput { supplier_code: input.supplier_code.clone(), name: input.name.clone(), phone: input.phone.clone(), email: input.email.clone(), address: input.address.clone(), notes: input.notes.clone() };
    validate_supplier(&candidate)?;
    let token = Zeroizing::new(token);
    let database = startup.database().ok_or_else(AppError::database_unavailable)?;
    let mut operation = database.acquire_operation().await?;
    let session = auth_service::require_permission(operation.connection(), &token, "purchasing.manage").await.map_err(AppError::from_auth)?;
    let mut tx = operation.connection().begin().await?;
    let result = sqlx::query("UPDATE suppliers SET supplier_code = ?, name = ?, phone = ?, email = ?, address = ?, notes = ?, updated_at_utc = strftime('%Y-%m-%dT%H:%M:%fZ','now'), version = version + 1 WHERE id = ? AND version = ?")
        .bind(input.supplier_code.trim()).bind(input.name.trim())
        .bind(input.phone.as_deref().map(str::trim).filter(|v| !v.is_empty()))
        .bind(input.email.as_deref().map(str::trim).filter(|v| !v.is_empty()))
        .bind(input.address.as_deref().map(str::trim).filter(|v| !v.is_empty()))
        .bind(input.notes.as_deref().map(str::trim).filter(|v| !v.is_empty()))
        .bind(&input.supplier_id).bind(input.expected_version).execute(&mut *tx).await?;
    if result.rows_affected() != 1 { tx.rollback().await?; return Err(AppError::invalid_input()); }
    auth_service::insert_audit(&mut tx, Some(&session.user.id), None, "purchasing.supplier.update", "supplier", Some(&input.supplier_id), "success", None).await?;
    let row = sqlx::query("SELECT id, supplier_code, name, phone, email, address, notes, is_active, created_at_utc, updated_at_utc, version FROM suppliers WHERE id = ?").bind(&input.supplier_id).fetch_one(&mut *tx).await?;
    let record = supplier_from_row(row)?;
    tx.commit().await?;
    Ok(record)
}

#[tauri::command]
pub async fn set_supplier_active(startup: State<'_, AppStartupState>, token: String, supplier_id: String, expected_version: i64, active: bool) -> Result<SupplierRecord, AppError> {
    if supplier_id.len() != 36 || expected_version < 1 { return Err(AppError::invalid_input()); }
    let token = Zeroizing::new(token);
    let database = startup.database().ok_or_else(AppError::database_unavailable)?;
    let mut operation = database.acquire_operation().await?;
    let session = auth_service::require_permission(operation.connection(), &token, "purchasing.manage").await.map_err(AppError::from_auth)?;
    let mut tx = operation.connection().begin().await?;
    let result = sqlx::query("UPDATE suppliers SET is_active = ?, updated_at_utc = strftime('%Y-%m-%dT%H:%M:%fZ','now'), version = version + 1 WHERE id = ? AND version = ?")
        .bind(i64::from(active)).bind(&supplier_id).bind(expected_version).execute(&mut *tx).await?;
    if result.rows_affected() != 1 { tx.rollback().await?; return Err(AppError::invalid_input()); }
    auth_service::insert_audit(&mut tx, Some(&session.user.id), None, if active { "purchasing.supplier.activate" } else { "purchasing.supplier.deactivate" }, "supplier", Some(&supplier_id), "success", None).await?;
    let row = sqlx::query("SELECT id, supplier_code, name, phone, email, address, notes, is_active, created_at_utc, updated_at_utc, version FROM suppliers WHERE id = ?").bind(&supplier_id).fetch_one(&mut *tx).await?;
    let record = supplier_from_row(row)?;
    tx.commit().await?;
    Ok(record)
}

#[derive(Debug, Clone, Deserialize)]
pub struct PurchaseOrderLineInput {
    pub inventory_item_id: String,
    pub ordered_quantity: i64,
    pub unit_cost_minor: i64,
}
#[derive(Debug, Clone, Deserialize)]
pub struct CreatePurchaseOrderInput {
    pub po_number: String,
    pub supplier_id: String,
    pub notes: Option<String>,
    pub lines: Vec<PurchaseOrderLineInput>,
}
#[derive(Debug, Clone, Deserialize)]
pub struct UpdatePurchaseOrderInput {
    pub purchase_order_id: String,
    pub expected_version: i64,
    pub po_number: String,
    pub supplier_id: String,
    pub notes: Option<String>,
    pub lines: Vec<PurchaseOrderLineInput>,
}
#[derive(Debug, Clone, Serialize)]
pub struct PurchaseOrderLineRecord {
    pub id: String, pub inventory_item_id: String, pub sku_snapshot: String, pub name_snapshot: String,
    pub ordered_quantity: i64, pub received_quantity: i64, pub unit_cost_minor: i64, pub version: i64,
}
#[derive(Debug, Clone, Serialize)]
pub struct PurchaseOrderRecord {
    pub id: String, pub po_number: String, pub supplier_id: String, pub supplier_name: String,
    pub status: String, pub notes: Option<String>, pub created_at_utc: String, pub updated_at_utc: String,
    pub version: i64, pub lines: Vec<PurchaseOrderLineRecord>,
}

async fn insert_order_lines(tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>, order_id: &str, lines: &[PurchaseOrderLineInput]) -> Result<(), AppError> {
    for line in lines {
        if line.inventory_item_id.len() != 36 || line.ordered_quantity < 1 || line.unit_cost_minor < 0 { return Err(AppError::invalid_input()); }
        let item = sqlx::query("SELECT sku, name, is_active FROM inventory_items WHERE id = ?").bind(&line.inventory_item_id).fetch_optional(&mut **tx).await?.ok_or_else(AppError::invalid_input)?;
        if item.try_get::<i64,_>("is_active")? != 1 { return Err(AppError::invalid_input()); }
        let id = new_id()?;
        sqlx::query("INSERT INTO purchase_order_lines (id, purchase_order_id, inventory_item_id, sku_snapshot, name_snapshot, unit_cost_minor, ordered_quantity) VALUES (?, ?, ?, ?, ?, ?, ?)")
            .bind(id).bind(order_id).bind(&line.inventory_item_id).bind(item.try_get::<String,_>("sku")?)
            .bind(item.try_get::<String,_>("name")?).bind(line.unit_cost_minor).bind(line.ordered_quantity).execute(&mut **tx).await?;
    }
    Ok(())
}

async fn load_purchase_order(connection: &mut sqlx::SqliteConnection, order_id: &str) -> Result<PurchaseOrderRecord, AppError> {
    let row = sqlx::query("SELECT po.id, po.po_number, po.supplier_id, s.name AS supplier_name, po.status, po.notes, po.created_at_utc, po.updated_at_utc, po.version FROM purchase_orders po JOIN suppliers s ON s.id = po.supplier_id WHERE po.id = ?")
        .bind(order_id).fetch_one(&mut *connection).await?;
    let lines = sqlx::query("SELECT id, inventory_item_id, sku_snapshot, name_snapshot, ordered_quantity, received_quantity, unit_cost_minor, version FROM purchase_order_lines WHERE purchase_order_id = ? ORDER BY id")
        .bind(order_id).fetch_all(&mut *connection).await?.into_iter().map(|r| Ok(PurchaseOrderLineRecord {
            id:r.try_get("id")?, inventory_item_id:r.try_get("inventory_item_id")?, sku_snapshot:r.try_get("sku_snapshot")?,
            name_snapshot:r.try_get("name_snapshot")?, ordered_quantity:r.try_get("ordered_quantity")?,
            received_quantity:r.try_get("received_quantity")?, unit_cost_minor:r.try_get("unit_cost_minor")?, version:r.try_get("version")?
        })).collect::<Result<Vec<_>,sqlx::Error>>()?;
    Ok(PurchaseOrderRecord {
        id:row.try_get("id")?, po_number:row.try_get("po_number")?, supplier_id:row.try_get("supplier_id")?,
        supplier_name:row.try_get("supplier_name")?, status:row.try_get("status")?, notes:row.try_get("notes")?,
        created_at_utc:row.try_get("created_at_utc")?, updated_at_utc:row.try_get("updated_at_utc")?,
        version:row.try_get("version")?, lines
    })
}

#[tauri::command]
pub async fn create_purchase_order(startup: State<'_, AppStartupState>, token: String, input: CreatePurchaseOrderInput) -> Result<PurchaseOrderRecord, AppError> {
    if !valid_text(&input.po_number,40) || input.supplier_id.len()!=36 || input.lines.is_empty() || input.lines.len()>200 || input.notes.as_deref().is_some_and(|v|v.len()>2000) { return Err(AppError::invalid_input()); }
    let token=Zeroizing::new(token);
    let database=startup.database().ok_or_else(AppError::database_unavailable)?;
    let mut operation=database.acquire_operation().await?;
    let session=auth_service::require_permission(operation.connection(),&token,"purchasing.manage").await.map_err(AppError::from_auth)?;
    let id=new_id()?;
    let mut tx=operation.connection().begin().await?;
    let supplier_active: i64=sqlx::query_scalar("SELECT is_active FROM suppliers WHERE id=?").bind(&input.supplier_id).fetch_one(&mut *tx).await?;
    if supplier_active!=1 { tx.rollback().await?; return Err(AppError::invalid_input()); }
    sqlx::query("INSERT INTO purchase_orders (id,po_number,supplier_id,notes,created_by_user_id) VALUES (?,?,?,?,?)")
        .bind(&id).bind(input.po_number.trim()).bind(&input.supplier_id).bind(input.notes.as_deref()).bind(&session.user.id).execute(&mut *tx).await?;
    insert_order_lines(&mut tx,&id,&input.lines).await?;
    auth_service::insert_audit(&mut tx,Some(&session.user.id),None,"purchasing.order.create","purchase_order",Some(&id),"success",None).await?;
    let record=load_purchase_order(&mut tx,&id).await?;
    tx.commit().await?;
    Ok(record)
}

#[tauri::command]
pub async fn update_purchase_order(startup: State<'_, AppStartupState>, token: String, input: UpdatePurchaseOrderInput) -> Result<PurchaseOrderRecord, AppError> {
    if input.purchase_order_id.len()!=36 || input.expected_version<1 || !valid_text(&input.po_number,40) || input.supplier_id.len()!=36 || input.lines.is_empty() || input.lines.len()>200 || input.notes.as_deref().is_some_and(|v|v.len()>2000) { return Err(AppError::invalid_input()); }
    let token=Zeroizing::new(token);
    let database=startup.database().ok_or_else(AppError::database_unavailable)?;
    let mut operation=database.acquire_operation().await?;
    let session=auth_service::require_permission(operation.connection(),&token,"purchasing.manage").await.map_err(AppError::from_auth)?;
    let mut tx=operation.connection().begin().await?;
    let supplier_active: i64=sqlx::query_scalar("SELECT is_active FROM suppliers WHERE id=?").bind(&input.supplier_id).fetch_one(&mut *tx).await?;
    if supplier_active!=1 { tx.rollback().await?; return Err(AppError::invalid_input()); }
    let result=sqlx::query("UPDATE purchase_orders SET po_number=?,supplier_id=?,notes=?,updated_at_utc=strftime('%Y-%m-%dT%H:%M:%fZ','now'),version=version+1 WHERE id=? AND version=? AND status='draft'")
        .bind(input.po_number.trim()).bind(&input.supplier_id).bind(input.notes.as_deref()).bind(&input.purchase_order_id).bind(input.expected_version).execute(&mut *tx).await?;
    if result.rows_affected()!=1 { tx.rollback().await?; return Err(AppError::invalid_input()); }
    sqlx::query("DELETE FROM purchase_order_lines WHERE purchase_order_id=?").bind(&input.purchase_order_id).execute(&mut *tx).await?;
    insert_order_lines(&mut tx,&input.purchase_order_id,&input.lines).await?;
    auth_service::insert_audit(&mut tx,Some(&session.user.id),None,"purchasing.order.update","purchase_order",Some(&input.purchase_order_id),"success",None).await?;
    let record=load_purchase_order(&mut tx,&input.purchase_order_id).await?;
    tx.commit().await?;
    Ok(record)
}

#[tauri::command]
pub async fn list_purchase_orders(startup: State<'_, AppStartupState>, token: String, status: Option<String>, limit: i64, offset: i64) -> Result<Vec<PurchaseOrderRecord>, AppError> {
    if !(1..=100).contains(&limit)||offset<0||status.as_deref().is_some_and(|v|!matches!(v,"draft"|"ordered"|"partially_received"|"received"|"cancelled")) { return Err(AppError::invalid_input()); }
    let token=Zeroizing::new(token);
    let database=startup.database().ok_or_else(AppError::database_unavailable)?;
    let mut operation=database.acquire_operation().await?;
    auth_service::require_permission(operation.connection(),&token,"purchasing.read").await.map_err(AppError::from_auth)?;
    let ids=sqlx::query_scalar::<_,String>("SELECT id FROM purchase_orders WHERE (? IS NULL OR status=?) ORDER BY created_at_utc DESC,id DESC LIMIT ? OFFSET ?")
        .bind(status.as_deref()).bind(status.as_deref()).bind(limit).bind(offset).fetch_all(operation.connection()).await?;
    let mut records=Vec::with_capacity(ids.len());
    for id in ids { records.push(load_purchase_order(operation.connection(),&id).await?); }
    Ok(records)
}

#[tauri::command]
pub async fn place_purchase_order(startup: State<'_, AppStartupState>, token: String, purchase_order_id: String, expected_version: i64) -> Result<PurchaseOrderRecord, AppError> {
    if purchase_order_id.len()!=36||expected_version<1 { return Err(AppError::invalid_input()); }
    let token=Zeroizing::new(token);
    let database=startup.database().ok_or_else(AppError::database_unavailable)?;
    let mut operation=database.acquire_operation().await?;
    let session=auth_service::require_permission(operation.connection(),&token,"purchasing.manage").await.map_err(AppError::from_auth)?;
    let mut tx=operation.connection().begin().await?;
    let line_count:i64=sqlx::query_scalar("SELECT COUNT(*) FROM purchase_order_lines WHERE purchase_order_id=?").bind(&purchase_order_id).fetch_one(&mut *tx).await?;
    if line_count==0 { tx.rollback().await?; return Err(AppError::invalid_input()); }
    let result=sqlx::query("UPDATE purchase_orders SET status='ordered',ordered_at_utc=strftime('%Y-%m-%dT%H:%M:%fZ','now'),updated_at_utc=strftime('%Y-%m-%dT%H:%M:%fZ','now'),version=version+1 WHERE id=? AND version=? AND status='draft'")
        .bind(&purchase_order_id).bind(expected_version).execute(&mut *tx).await?;
    if result.rows_affected()!=1 { tx.rollback().await?; return Err(AppError::invalid_input()); }
    auth_service::insert_audit(&mut tx,Some(&session.user.id),None,"purchasing.order.place","purchase_order",Some(&purchase_order_id),"success",None).await?;
    let record=load_purchase_order(&mut tx,&purchase_order_id).await?;
    tx.commit().await?;
    Ok(record)
}

#[derive(Debug, Clone, Deserialize)]
pub struct PurchaseReceiptLineInput { pub purchase_order_line_id:String, pub received_quantity:i64, pub unit_cost_minor:i64 }
#[derive(Debug, Clone, Deserialize)]
pub struct CreatePurchaseReceiptInput { pub receipt_number:String, pub purchase_order_id:String, pub notes:Option<String>, pub lines:Vec<PurchaseReceiptLineInput> }
#[derive(Debug, Clone, Serialize)]
pub struct PurchaseReceiptLineRecord { pub id:String, pub purchase_order_line_id:String, pub sku_snapshot:String, pub name_snapshot:String, pub received_quantity:i64, pub unit_cost_minor:i64 }
#[derive(Debug, Clone, Serialize)]
pub struct PurchaseReceiptRecord { pub id:String, pub receipt_number:String, pub purchase_order_id:String, pub status:String, pub received_at_utc:Option<String>, pub notes:Option<String>, pub version:i64, pub lines:Vec<PurchaseReceiptLineRecord> }

async fn load_receipt(connection:&mut sqlx::SqliteConnection,id:&str)->Result<PurchaseReceiptRecord,AppError>{
 let row=sqlx::query("SELECT id,receipt_number,purchase_order_id,status,received_at_utc,notes,version FROM purchase_receipts WHERE id=?").bind(id).fetch_one(&mut *connection).await?;
 let lines=sqlx::query("SELECT prl.id,prl.purchase_order_line_id,pol.sku_snapshot,pol.name_snapshot,prl.received_quantity,prl.unit_cost_minor FROM purchase_receipt_lines prl JOIN purchase_order_lines pol ON pol.id=prl.purchase_order_line_id WHERE prl.receipt_id=? ORDER BY prl.id").bind(id).fetch_all(&mut *connection).await?.into_iter().map(|r|Ok(PurchaseReceiptLineRecord{id:r.try_get("id")?,purchase_order_line_id:r.try_get("purchase_order_line_id")?,sku_snapshot:r.try_get("sku_snapshot")?,name_snapshot:r.try_get("name_snapshot")?,received_quantity:r.try_get("received_quantity")?,unit_cost_minor:r.try_get("unit_cost_minor")?})).collect::<Result<Vec<_>,sqlx::Error>>()?;
 Ok(PurchaseReceiptRecord{id:row.try_get("id")?,receipt_number:row.try_get("receipt_number")?,purchase_order_id:row.try_get("purchase_order_id")?,status:row.try_get("status")?,received_at_utc:row.try_get("received_at_utc")?,notes:row.try_get("notes")?,version:row.try_get("version")?,lines})
}

#[tauri::command]
pub async fn create_purchase_receipt(startup:State<'_,AppStartupState>,token:String,input:CreatePurchaseReceiptInput)->Result<PurchaseReceiptRecord,AppError>{
 if !valid_text(&input.receipt_number,40)||input.purchase_order_id.len()!=36||input.lines.is_empty()||input.lines.len()>200||input.notes.as_deref().is_some_and(|v|v.len()>2000){return Err(AppError::invalid_input());}
 let token=Zeroizing::new(token);let database=startup.database().ok_or_else(AppError::database_unavailable)?;let mut operation=database.acquire_operation().await?;
 let session=auth_service::require_permission(operation.connection(),&token,"purchasing.manage").await.map_err(AppError::from_auth)?;
 let id=new_id()?;let mut tx=operation.connection().begin().await?;
 let po_status:String=sqlx::query_scalar("SELECT status FROM purchase_orders WHERE id=?").bind(&input.purchase_order_id).fetch_one(&mut *tx).await.map_err(|error| receipt_sql_error(error, "read purchase order"))?;
 if !matches!(po_status.as_str(),"ordered"|"partially_received"){tx.rollback().await?;return Err(AppError::invalid_input());}
 sqlx::query("INSERT INTO purchase_receipts(id,receipt_number,purchase_order_id,notes,created_by_user_id) VALUES(?,?,?,?,?)").bind(&id).bind(input.receipt_number.trim()).bind(&input.purchase_order_id).bind(input.notes.as_deref()).bind(&session.user.id).execute(&mut *tx).await.map_err(|error| receipt_sql_error(error, "insert receipt header"))?;
 for line in &input.lines {
  if line.purchase_order_line_id.len()!=36||line.received_quantity<1||line.unit_cost_minor<0{tx.rollback().await?;return Err(AppError::invalid_input());}
  let line_id=new_id()?;
  sqlx::query("INSERT INTO purchase_receipt_lines(id,receipt_id,purchase_order_line_id,received_quantity,unit_cost_minor) VALUES(?,?,?,?,?)").bind(line_id).bind(&id).bind(&line.purchase_order_line_id).bind(line.received_quantity).bind(line.unit_cost_minor).execute(&mut *tx).await.map_err(|error| receipt_sql_error(error, "insert receipt line"))?;
 }
 auth_service::insert_audit(&mut tx,Some(&session.user.id),None,"purchasing.receipt.create","purchase_receipt",Some(&id),"success",None).await.map_err(|error| receipt_sql_error(error, "insert audit record"))?;
 let record=load_receipt(&mut tx,&id).await?;tx.commit().await?;Ok(record)
}

#[tauri::command]
pub async fn post_purchase_receipt(startup:State<'_,AppStartupState>,token:String,receipt_id:String,expected_version:i64)->Result<PurchaseReceiptRecord,AppError>{
 if receipt_id.len()!=36||expected_version<1{return Err(AppError::invalid_input());}
 let token=Zeroizing::new(token);let database=startup.database().ok_or_else(AppError::database_unavailable)?;let mut operation=database.acquire_operation().await?;
 let session=auth_service::require_permission(operation.connection(),&token,"purchasing.manage").await.map_err(AppError::from_auth)?;
 let mut tx=operation.connection().begin().await?;
 let receipt=sqlx::query("SELECT purchase_order_id,status,version FROM purchase_receipts WHERE id=?").bind(&receipt_id).fetch_one(&mut *tx).await?;
 let order_id:String=receipt.try_get("purchase_order_id")?;let status:String=receipt.try_get("status")?;let version:i64=receipt.try_get("version")?;
 if status!="draft"||version!=expected_version{tx.rollback().await?;return Err(AppError::invalid_input());}
 let lines=sqlx::query("SELECT prl.id,prl.purchase_order_line_id,prl.received_quantity,prl.unit_cost_minor,pol.inventory_item_id FROM purchase_receipt_lines prl JOIN purchase_order_lines pol ON pol.id=prl.purchase_order_line_id WHERE prl.receipt_id=?").bind(&receipt_id).fetch_all(&mut *tx).await?;
 if lines.is_empty(){tx.rollback().await?;return Err(AppError::invalid_input());}
 let mut receipt_value_minor=0_i64;
 for line in lines{
  let line_id:String=line.try_get("id")?;let po_line_id:String=line.try_get("purchase_order_line_id")?;let qty:i64=line.try_get("received_quantity")?;let cost:i64=line.try_get("unit_cost_minor")?;let item_id:String=line.try_get("inventory_item_id")?;
  let line_value=qty.checked_mul(cost).ok_or_else(AppError::invalid_input)?;
  receipt_value_minor=receipt_value_minor.checked_add(line_value).ok_or_else(AppError::invalid_input)?;
  let updated=sqlx::query("UPDATE purchase_order_lines SET received_quantity=received_quantity+?,version=version+1 WHERE id=? AND received_quantity+?<=ordered_quantity").bind(qty).bind(&po_line_id).bind(qty).execute(&mut *tx).await?;
  if updated.rows_affected()!=1{tx.rollback().await?;return Err(AppError::invalid_input());}
  let movement_id=new_id()?;
  sqlx::query("INSERT INTO inventory_movements(id,inventory_item_id,quantity_delta,movement_type,reference_type,reference_id,unit_cost_minor,note,created_by_user_id) VALUES(?,?,?,'purchase','purchase_receipt_line',?,?,?,?)")
   .bind(movement_id).bind(item_id).bind(qty).bind(&line_id).bind(cost).bind(format!("Purchase receipt {}",receipt_id)).bind(&session.user.id).execute(&mut *tx).await?;
 }
 if receipt_value_minor>0 {
  post_journal(&mut tx,&format!("J-RECEIPT-{}",receipt_id),"purchase_receipt",&receipt_id,"Goods received not invoiced",&session.user.id,&[
   JournalLine{code:"1200",debit:receipt_value_minor,credit:0,memo:"Inventory received"},
   JournalLine{code:"2200",debit:0,credit:receipt_value_minor,memo:"Goods received not invoiced"},
  ]).await?;
 }
 let updated=sqlx::query("UPDATE purchase_receipts SET status='posted',received_at_utc=strftime('%Y-%m-%dT%H:%M:%fZ','now'),posted_by_user_id=?,version=version+1 WHERE id=? AND status='draft' AND version=?")
  .bind(&session.user.id).bind(&receipt_id).bind(expected_version).execute(&mut *tx).await?;
 if updated.rows_affected()!=1{tx.rollback().await?;return Err(AppError::invalid_input());}
 let outstanding:i64=sqlx::query_scalar("SELECT COUNT(*) FROM purchase_order_lines WHERE purchase_order_id=? AND received_quantity<ordered_quantity").bind(&order_id).fetch_one(&mut *tx).await?;
 let total:i64=sqlx::query_scalar("SELECT COUNT(*) FROM purchase_order_lines WHERE purchase_order_id=?").bind(&order_id).fetch_one(&mut *tx).await?;
 let next_status=if outstanding==0{"received"}else if total>0{"partially_received"}else{"ordered"};
 sqlx::query("UPDATE purchase_orders SET status=?,updated_at_utc=strftime('%Y-%m-%dT%H:%M:%fZ','now'),version=version+1 WHERE id=? AND status IN ('draft','ordered','partially_received')").bind(next_status).bind(&order_id).execute(&mut *tx).await?;
 auth_service::insert_audit(&mut tx,Some(&session.user.id),None,"purchasing.receipt.post","purchase_receipt",Some(&receipt_id),"success",None).await?;
 auth_service::insert_audit(&mut tx,Some(&session.user.id),None,"purchasing.order.receive","purchase_order",Some(&order_id),"success",None).await?;
 let record=load_receipt(&mut tx,&receipt_id).await?;tx.commit().await?;Ok(record)
}

#[tauri::command]
pub async fn cancel_purchase_order(startup:State<'_,AppStartupState>,token:String,purchase_order_id:String,expected_version:i64)->Result<PurchaseOrderRecord,AppError>{
 if purchase_order_id.len()!=36||expected_version<1{return Err(AppError::invalid_input());}
 let token=Zeroizing::new(token);let database=startup.database().ok_or_else(AppError::database_unavailable)?;let mut operation=database.acquire_operation().await?;
 let session=auth_service::require_permission(operation.connection(),&token,"purchasing.manage").await.map_err(AppError::from_auth)?;
 let mut tx=operation.connection().begin().await?;
 let result=sqlx::query("UPDATE purchase_orders SET status='cancelled',updated_at_utc=strftime('%Y-%m-%dT%H:%M:%fZ','now'),version=version+1 WHERE id=? AND version=? AND status IN ('draft','ordered','partially_received')")
  .bind(&purchase_order_id).bind(expected_version).execute(&mut *tx).await?;
 if result.rows_affected()!=1{tx.rollback().await?;return Err(AppError::invalid_input());}
 auth_service::insert_audit(&mut tx,Some(&session.user.id),None,"purchasing.order.cancel","purchase_order",Some(&purchase_order_id),"success",None).await?;
 let record=load_purchase_order(&mut tx,&purchase_order_id).await?;tx.commit().await?;Ok(record)
}

#[tauri::command]
pub async fn cancel_purchase_receipt(startup:State<'_,AppStartupState>,token:String,receipt_id:String,expected_version:i64)->Result<PurchaseReceiptRecord,AppError>{
 if receipt_id.len()!=36||expected_version<1{return Err(AppError::invalid_input());}
 let token=Zeroizing::new(token);let database=startup.database().ok_or_else(AppError::database_unavailable)?;let mut operation=database.acquire_operation().await?;
 let session=auth_service::require_permission(operation.connection(),&token,"purchasing.manage").await.map_err(AppError::from_auth)?;
 let mut tx=operation.connection().begin().await?;
 let result=sqlx::query("UPDATE purchase_receipts SET status='cancelled',version=version+1 WHERE id=? AND version=? AND status='draft'").bind(&receipt_id).bind(expected_version).execute(&mut *tx).await?;
 if result.rows_affected()!=1{tx.rollback().await?;return Err(AppError::invalid_input());}
 auth_service::insert_audit(&mut tx,Some(&session.user.id),None,"purchasing.receipt.cancel","purchase_receipt",Some(&receipt_id),"success",None).await?;
 let record=load_receipt(&mut tx,&receipt_id).await?;tx.commit().await?;Ok(record)
}


#[derive(Debug, Clone, Deserialize)]
pub struct UpdatePurchaseReceiptInput {
    pub receipt_id: String,
    pub expected_version: i64,
    pub notes: Option<String>,
    pub lines: Vec<PurchaseReceiptLineInput>,
}

#[tauri::command]
pub async fn update_purchase_receipt(
    startup: State<'_, AppStartupState>,
    token: String,
    input: UpdatePurchaseReceiptInput,
) -> Result<PurchaseReceiptRecord, AppError> {
    if input.receipt_id.len() != 36
        || input.expected_version < 1
        || input.lines.is_empty()
        || input.lines.len() > 200
        || input.notes.as_deref().is_some_and(|value| value.chars().count() > 2000)
    {
        return Err(AppError::invalid_input());
    }
    let token = Zeroizing::new(token);
    let database = startup.database().ok_or_else(AppError::database_unavailable)?;
    let mut operation = database.acquire_operation().await?;
    let session = auth_service::require_permission(
        operation.connection(),
        &token,
        "purchasing.manage",
    )
    .await
    .map_err(AppError::from_auth)?;
    let mut tx = operation.connection().begin().await?;
    let current = sqlx::query(
        "SELECT status, version FROM purchase_receipts WHERE id = ?",
    )
    .bind(&input.receipt_id)
    .fetch_one(&mut *tx)
    .await?;
    let status: String = current.try_get("status")?;
    let version: i64 = current.try_get("version")?;
    if status != "draft" || version != input.expected_version {
        tx.rollback().await?;
        return Err(AppError::invalid_input());
    }
    let updated = sqlx::query("UPDATE purchase_receipts SET notes = ?, version = version + 1 WHERE id = ? AND status = 'draft' AND version = ?")
        .bind(input.notes.as_deref())
        .bind(&input.receipt_id)
        .bind(input.expected_version)
        .execute(&mut *tx)
        .await?;
    if updated.rows_affected() != 1 {
        tx.rollback().await?;
        return Err(AppError::invalid_input());
    }
    sqlx::query("DELETE FROM purchase_receipt_lines WHERE receipt_id = ?")
        .bind(&input.receipt_id)
        .execute(&mut *tx)
        .await?;
    for line in &input.lines {
        if line.purchase_order_line_id.len() != 36
            || line.received_quantity < 1
            || line.unit_cost_minor < 0
        {
            tx.rollback().await?;
            return Err(AppError::invalid_input());
        }
        let id = new_id()?;
        sqlx::query("INSERT INTO purchase_receipt_lines (id, receipt_id, purchase_order_line_id, received_quantity, unit_cost_minor) VALUES (?, ?, ?, ?, ?)")
            .bind(id)
            .bind(&input.receipt_id)
            .bind(&line.purchase_order_line_id)
            .bind(line.received_quantity)
            .bind(line.unit_cost_minor)
            .execute(&mut *tx)
            .await?;
    }
    auth_service::insert_audit(
        &mut tx,
        Some(&session.user.id),
        None,
        "purchasing.receipt.update",
        "purchase_receipt",
        Some(&input.receipt_id),
        "success",
        None,
    )
    .await?;
    let record = load_receipt(&mut tx, &input.receipt_id).await?;
    tx.commit().await?;
    Ok(record)
}

#[tauri::command]
pub async fn list_purchase_receipts(
    startup: State<'_, AppStartupState>,
    token: String,
    purchase_order_id: Option<String>,
    limit: i64,
    offset: i64,
) -> Result<Vec<PurchaseReceiptRecord>, AppError> {
    if !(1..=100).contains(&limit)
        || offset < 0
        || purchase_order_id.as_ref().is_some_and(|value| value.len() != 36)
    {
        return Err(AppError::invalid_input());
    }
    let token = Zeroizing::new(token);
    let database = startup.database().ok_or_else(AppError::database_unavailable)?;
    let mut operation = database.acquire_operation().await?;
    auth_service::require_permission(
        operation.connection(),
        &token,
        "purchasing.read",
    )
    .await
    .map_err(AppError::from_auth)?;
    let ids = sqlx::query_scalar::<_, String>(
        "SELECT id FROM purchase_receipts WHERE (? IS NULL OR purchase_order_id = ?) ORDER BY created_at_utc DESC, id DESC LIMIT ? OFFSET ?",
    )
    .bind(purchase_order_id.as_deref())
    .bind(purchase_order_id.as_deref())
    .bind(limit)
    .bind(offset)
    .fetch_all(operation.connection())
    .await?;
    let mut records = Vec::with_capacity(ids.len());
    for id in ids {
        records.push(load_receipt(operation.connection(), &id).await?);
    }
    Ok(records)
}


#[cfg(test)]
mod purchasing_command_tests {
    use super::*;
    use crate::{
        commands::{
            bootstrap_super_admin, create_inventory_item, list_inventory_items,
            CreateInventoryItemInput,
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
    fn partial_receipts_post_stock_once_and_complete_the_order() {
        run(async {
            let pool = SqlitePoolOptions::new()
                .max_connections(1)
                .connect("sqlite::memory:")
                .await
                .expect("isolated database should open");
            MIGRATOR.run(&pool).await.expect("migrations should apply");
            let database = DatabaseState::from_test_pool(pool);
            let app = tauri::test::mock_app();
            assert!(app.manage(AppStartupState::ready(database)));
            let startup = app.state::<AppStartupState>();
            let session = bootstrap_super_admin(
                startup.clone(),
                "purchasing-test-admin".to_owned(),
                "Purchasing Test Admin".to_owned(),
                "test-only-password-with-sufficient-length".to_owned(),
                None,
            )
            .await
            .expect("test administrator should be created");

            let supplier = create_supplier(
                startup.clone(),
                session.token.clone(),
                CreateSupplierInput {
                    supplier_code: "SUP-TEST".to_owned(),
                    name: "Test Supplier".to_owned(),
                    phone: None,
                    email: None,
                    address: None,
                    notes: None,
                },
            )
            .await
            .expect("supplier should be created");
            let supplier = update_supplier(
                startup.clone(),
                session.token.clone(),
                UpdateSupplierInput {
                    supplier_id: supplier.id.clone(),
                    expected_version: supplier.version,
                    supplier_code: "SUP-TEST-EDIT".to_owned(),
                    name: "Test Supplier Updated".to_owned(),
                    phone: None,
                    email: None,
                    address: None,
                    notes: None,
                },
            )
            .await
            .expect("supplier draft details should be editable");
            let item = create_inventory_item(
                startup.clone(),
                session.token.clone(),
                CreateInventoryItemInput {
                    sku: "PUR-TEST-1".to_owned(),
                    barcode: None,
                    name: "Test Charger".to_owned(),
                    category: "Chargers".to_owned(),
                    brand: None,
                    compatible_models: None,
                    reorder_level: 1,
                    cost_minor: 500,
                    sale_price_minor: 900,
                },
            )
            .await
            .expect("inventory item should be created");

            let order = create_purchase_order(
                startup.clone(),
                session.token.clone(),
                CreatePurchaseOrderInput {
                    po_number: "PO-TEST-1".to_owned(),
                    supplier_id: supplier.id.clone(),
                    notes: None,
                    lines: vec![PurchaseOrderLineInput {
                        inventory_item_id: item.id.clone(),
                        ordered_quantity: 10,
                        unit_cost_minor: 450,
                    }],
                },
            )
            .await
            .expect("draft purchase order should be created");
            let order = update_purchase_order(
                startup.clone(),
                session.token.clone(),
                UpdatePurchaseOrderInput {
                    purchase_order_id: order.id.clone(),
                    expected_version: order.version,
                    po_number: "PO-TEST-1-EDIT".to_owned(),
                    supplier_id: supplier.id.clone(),
                    notes: Some("Edited draft".to_owned()),
                    lines: order.lines.iter().map(|line| PurchaseOrderLineInput {
                        inventory_item_id: line.inventory_item_id.clone(),
                        ordered_quantity: line.ordered_quantity,
                        unit_cost_minor: line.unit_cost_minor,
                    }).collect(),
                },
            )
            .await
            .expect("draft purchase order should be editable");
            let order = place_purchase_order(
                startup.clone(),
                session.token.clone(),
                order.id.clone(),
                order.version,
            )
            .await
            .expect("draft order should be placed");

            let first_draft = create_purchase_receipt(
                startup.clone(),
                session.token.clone(),
                CreatePurchaseReceiptInput {
                    receipt_number: "GRN-TEST-1".to_owned(),
                    purchase_order_id: order.id.clone(),
                    notes: None,
                    lines: vec![PurchaseReceiptLineInput {
                        purchase_order_line_id: order.lines[0].id.clone(),
                        received_quantity: 4,
                        unit_cost_minor: 450,
                    }],
                },
            )
            .await
            .expect("partial receipt draft should be created");
            let first_draft = update_purchase_receipt(
                startup.clone(),
                session.token.clone(),
                UpdatePurchaseReceiptInput {
                    receipt_id: first_draft.id.clone(),
                    expected_version: first_draft.version,
                    notes: Some("Checked against delivery".to_owned()),
                    lines: first_draft.lines.iter().map(|line| PurchaseReceiptLineInput {
                        purchase_order_line_id: line.purchase_order_line_id.clone(),
                        received_quantity: line.received_quantity,
                        unit_cost_minor: line.unit_cost_minor,
                    }).collect(),
                },
            )
            .await
            .expect("draft receipt should be editable");
            let first_posted = post_purchase_receipt(
                startup.clone(),
                session.token.clone(),
                first_draft.id.clone(),
                first_draft.version,
            )
            .await
            .expect("partial receipt should post");
            assert_eq!(first_posted.status, "posted");

            let items = list_inventory_items(
                startup.clone(),
                session.token.clone(),
                None,
                None,
                false,
                false,
                100,
                0,
            )
            .await
            .expect("inventory should be readable");
            assert_eq!(items[0].quantity_on_hand, 4);

            let duplicate_post = post_purchase_receipt(
                startup.clone(),
                session.token.clone(),
                first_draft.id,
                first_draft.version,
            )
            .await
            .expect_err("posted receipt must not be posted twice");
            assert_eq!(duplicate_post.code, crate::app_error::AppErrorCode::InvalidInput);

            let partial_orders = list_purchase_orders(
                startup.clone(),
                session.token.clone(),
                None,
                100,
                0,
            )
            .await
            .expect("partially received order should be readable");
            let adjusted_order = adjust_purchase_order_line_quantity(
                startup.clone(),
                session.token.clone(),
                partial_orders[0].lines[0].id.clone(),
                partial_orders[0].lines[0].version,
                8,
            )
            .await
            .expect("open order quantity may be adjusted without going below received stock");
            assert_eq!(adjusted_order.lines[0].ordered_quantity, 8);

            let second_draft = create_purchase_receipt(
                startup.clone(),
                session.token.clone(),
                CreatePurchaseReceiptInput {
                    receipt_number: "GRN-TEST-2".to_owned(),
                    purchase_order_id: order.id.clone(),
                    notes: None,
                    lines: vec![PurchaseReceiptLineInput {
                        purchase_order_line_id: order.lines[0].id.clone(),
                        received_quantity: 4,
                        unit_cost_minor: 460,
                    }],
                },
            )
            .await
            .expect("second partial receipt should be created");
            let second_posted = post_purchase_receipt(
                startup.clone(),
                session.token.clone(),
                second_draft.id,
                second_draft.version,
            )
            .await
            .expect("second partial receipt should post");
            assert_eq!(second_posted.status, "posted");

            let grni_credit: i64 = {
                let database = startup.database().expect("test database should be ready");
                let mut operation = database.acquire_operation().await.expect("database operation should start");
                sqlx::query_scalar(
                    "SELECT COALESCE(SUM(jl.credit_minor-jl.debit_minor),0) FROM journal_lines jl JOIN journal_entries je ON je.id=jl.journal_entry_id JOIN financial_accounts fa ON fa.id=jl.account_id WHERE je.source_type='purchase_receipt' AND fa.code='2200' AND je.status='posted'",
                )
                .fetch_one(operation.connection())
                .await
                .expect("GRNI postings should be queryable")
            };
            assert_eq!(grni_credit, 3_640, "posted receipt value must accrue to GRNI");

            let items = list_inventory_items(
                startup.clone(),
                session.token.clone(),
                None,
                None,
                false,
                false,
                100,
                0,
            )
            .await
            .expect("inventory should remain readable");
            assert_eq!(items[0].quantity_on_hand, 8);
            let orders = list_purchase_orders(
                startup.clone(),
                session.token.clone(),
                None,
                100,
                0,
            )
            .await
            .expect("purchase orders should be readable");
            assert_eq!(orders[0].status, "received");
            assert_eq!(orders[0].lines[0].received_quantity, 8);

            let return_draft = create_supplier_return(
                startup.clone(),
                session.token.clone(),
                CreateSupplierReturnInput {
                    return_number: "SR-TEST-1".to_owned(),
                    supplier_id: supplier.id.clone(),
                    notes: None,
                    lines: vec![SupplierReturnLineInput {
                        inventory_item_id: item.id.clone(),
                        returned_quantity: 2,
                        unit_cost_minor: 460,
                    }],
                },
            )
            .await
            .expect("supplier return draft should be created");
            post_supplier_return(
                startup.clone(),
                session.token.clone(),
                return_draft.id.clone(),
                return_draft.version,
            )
            .await
            .expect("supplier return should post");

            let duplicate_return_post = post_supplier_return(
                startup.clone(),
                session.token.clone(),
                return_draft.id.clone(),
                return_draft.version,
            )
            .await
            .expect_err("a posted supplier return must not be posted twice");
            assert_eq!(
                duplicate_return_post.code,
                crate::app_error::AppErrorCode::InvalidInput
            );

            let remaining_grni: i64 = {
                let database = startup.database().expect("test database should be ready");
                let mut operation = database.acquire_operation().await.expect("database operation should start");
                sqlx::query_scalar(
                    "SELECT COALESCE(SUM(jl.credit_minor-jl.debit_minor),0) FROM journal_lines jl JOIN journal_entries je ON je.id=jl.journal_entry_id JOIN financial_accounts fa ON fa.id=jl.account_id LEFT JOIN purchase_receipts pr ON je.source_type='purchase_receipt' AND pr.id=je.source_id LEFT JOIN purchase_orders po ON po.id=pr.purchase_order_id LEFT JOIN supplier_bills sb ON je.source_type='supplier_bill' AND sb.id=je.source_id LEFT JOIN supplier_returns sr ON je.source_type='supplier_return' AND sr.id=je.source_id WHERE fa.code='2200' AND je.status='posted' AND (po.supplier_id=? OR sb.supplier_id=? OR sr.supplier_id=?)",
                )
                .bind(&supplier.id)
                .bind(&supplier.id)
                .bind(&supplier.id)
                .fetch_one(operation.connection())
                .await
                .expect("supplier GRNI balance should be queryable")
            };
            assert_eq!(remaining_grni, 2_720, "supplier return must reduce unbilled GRNI");

            let billable_lines = crate::finance::list_supplier_billable_receipt_lines(
                startup.clone(),
                session.token.clone(),
                order.id.clone(),
            )
            .await
            .expect("receipt-backed invoice quantities should be available");
            let returned_receipt_line = billable_lines.iter()
                .find(|line| line.unit_cost_minor == 460)
                .expect("second receipt line should be present");
            let returned_receipt_line_id = returned_receipt_line.purchase_receipt_line_id.clone();
            assert_eq!(returned_receipt_line.returned_quantity, 2);
            assert_eq!(returned_receipt_line.remaining_quantity, 2,
                "posted supplier returns must reduce the invoiceable quantity");
            let first_receipt_line_id = billable_lines.iter()
                .find(|line| line.unit_cost_minor == 450)
                .expect("first receipt line should be present")
                .purchase_receipt_line_id.clone();

            let legacy_over_returned_invoice = crate::finance::create_supplier_bill(
                startup.clone(),
                session.token.clone(),
                crate::finance::CreateSupplierBillInput {
                    bill_number: "BILL-TEST-GRNI-LEGACY-OVER".to_owned(),
                    supplier_id: supplier.id.clone(),
                    purchase_order_id: Some(order.id.clone()),
                    currency_code: "DZD".to_owned(),
                    total_minor: 3_640,
                    due_at_utc: None,
                    description: "Legacy aggregate path must exclude returned goods".to_owned(),
                    lines: None,
                },
            ).await.expect_err("legacy aggregate supplier bills must also net posted returns");
            assert_eq!(legacy_over_returned_invoice.code, crate::app_error::AppErrorCode::InvalidInput);

            let over_returned_invoice = crate::finance::create_supplier_bill(
                startup.clone(),
                session.token.clone(),
                crate::finance::CreateSupplierBillInput {
                    bill_number: "BILL-TEST-GRNI-OVER".to_owned(),
                    supplier_id: supplier.id.clone(),
                    purchase_order_id: Some(order.id.clone()),
                    currency_code: "DZD".to_owned(),
                    total_minor: 1_380,
                    due_at_utc: None,
                    description: "Must not invoice returned units".to_owned(),
                    lines: Some(vec![crate::finance::SupplierBillReceiptLineInput {
                        purchase_receipt_line_id: returned_receipt_line_id.clone(),
                        invoiced_quantity: 3,
                    }]),
                },
            ).await.expect_err("supplier invoices must not include quantities already returned");
            assert_eq!(over_returned_invoice.code, crate::app_error::AppErrorCode::InvalidInput);

            crate::finance::create_supplier_bill(
                startup.clone(),
                session.token.clone(),
                crate::finance::CreateSupplierBillInput {
                    bill_number: "BILL-TEST-GRNI".to_owned(),
                    supplier_id: supplier.id.clone(),
                    purchase_order_id: Some(order.id.clone()),
                    currency_code: "DZD".to_owned(),
                    total_minor: 2_720,
                    due_at_utc: None,
                    description: "Invoice for remaining received goods".to_owned(),
                    lines: Some(vec![
                        crate::finance::SupplierBillReceiptLineInput {
                            purchase_receipt_line_id: first_receipt_line_id,
                            invoiced_quantity: 4,
                        },
                        crate::finance::SupplierBillReceiptLineInput {
                            purchase_receipt_line_id: returned_receipt_line_id,
                            invoiced_quantity: 2,
                        },
                    ]),
                },
            )
            .await
            .expect("supplier invoice should clear only the non-returned received goods");

            let cleared_grni: i64 = {
                let database = startup.database().expect("test database should be ready");
                let mut operation = database.acquire_operation().await.expect("database operation should start");
                sqlx::query_scalar(
                    "SELECT COALESCE(SUM(jl.credit_minor-jl.debit_minor),0) FROM journal_lines jl JOIN journal_entries je ON je.id=jl.journal_entry_id JOIN financial_accounts fa ON fa.id=jl.account_id LEFT JOIN purchase_receipts pr ON je.source_type='purchase_receipt' AND pr.id=je.source_id LEFT JOIN purchase_orders po ON po.id=pr.purchase_order_id LEFT JOIN supplier_bills sb ON je.source_type='supplier_bill' AND sb.id=je.source_id LEFT JOIN supplier_returns sr ON je.source_type='supplier_return' AND sr.id=je.source_id WHERE fa.code='2200' AND je.status='posted' AND (po.supplier_id=? OR sb.supplier_id=? OR sr.supplier_id=?)",
                )
                .bind(&supplier.id)
                .bind(&supplier.id)
                .bind(&supplier.id)
                .fetch_one(operation.connection())
                .await
                .expect("cleared GRNI balance should be queryable")
            };
            assert_eq!(cleared_grni, 0, "supplier bill should clear the remaining GRNI balance");

            let items = list_inventory_items(
                startup.clone(),
                session.token.clone(),
                None,
                None,
                false,
                false,
                100,
                0,
            )
            .await
            .expect("inventory should remain readable after supplier return");
            assert_eq!(items[0].quantity_on_hand, 6);

            let rejected_grni_return = create_supplier_return(
                startup.clone(),
                session.token.clone(),
                CreateSupplierReturnInput {
                    return_number: "SR-TEST-GRNI-LIMIT".to_owned(),
                    supplier_id: supplier.id.clone(),
                    notes: None,
                    lines: vec![SupplierReturnLineInput {
                        inventory_item_id: item.id.clone(),
                        returned_quantity: 1,
                        unit_cost_minor: 3_000,
                    }],
                },
            )
            .await
            .expect_err("supplier return must match an exact posted receipt cost");
            assert_eq!(rejected_grni_return.code, crate::app_error::AppErrorCode::InvalidInput);

            let rejected_return = create_supplier_return(
                startup.clone(),
                session.token.clone(),
                CreateSupplierReturnInput {
                    return_number: "SR-TEST-2".to_owned(),
                    supplier_id: supplier.id,
                    notes: None,
                    lines: vec![SupplierReturnLineInput {
                        inventory_item_id: item.id.clone(),
                        returned_quantity: 7,
                        unit_cost_minor: 460,
                    }],
                },
            )
            .await
            .expect_err("supplier return cannot exceed the unbilled quantity on its source receipt line");
            assert_eq!(rejected_return.code, crate::app_error::AppErrorCode::InvalidInput);
            let items = list_inventory_items(
                startup.clone(),
                session.token.clone(),
                None,
                None,
                false,
                false,
                100,
                0,
            )
            .await
            .expect("stock should remain unchanged after rejected return");
            assert_eq!(items[0].quantity_on_hand, 6);
        });
    }
}


#[derive(Debug, Clone, Deserialize)]
pub struct SupplierReturnLineInput {
    pub inventory_item_id: String,
    pub returned_quantity: i64,
    pub unit_cost_minor: i64,
}
#[derive(Debug, Clone, Deserialize)]
pub struct CreateSupplierReturnInput {
    pub return_number: String,
    pub supplier_id: String,
    pub notes: Option<String>,
    pub lines: Vec<SupplierReturnLineInput>,
}
#[derive(Debug, Clone, Serialize)]
pub struct SupplierReturnLineRecord {
    pub id: String,
    pub inventory_item_id: String,
    pub sku_snapshot: String,
    pub name_snapshot: String,
    pub returned_quantity: i64,
    pub unit_cost_minor: i64,
}
#[derive(Debug, Clone, Serialize)]
pub struct SupplierReturnRecord {
    pub id: String,
    pub return_number: String,
    pub supplier_id: String,
    pub supplier_name: String,
    pub status: String,
    pub notes: Option<String>,
    pub version: i64,
    pub lines: Vec<SupplierReturnLineRecord>,
}

async fn resolve_unbilled_receipt_source(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    supplier_id: &str,
    inventory_item_id: &str,
    quantity: i64,
    unit_cost_minor: i64,
) -> Result<(String, String), AppError> {
    let row = sqlx::query(
        "SELECT prl.id AS receipt_line_id, pol.id AS order_line_id
         FROM purchase_receipt_lines prl
         JOIN purchase_receipts pr ON pr.id=prl.receipt_id AND pr.status='posted'
         JOIN purchase_orders po ON po.id=pr.purchase_order_id
         JOIN purchase_order_lines pol ON pol.id=prl.purchase_order_line_id
         WHERE po.supplier_id=? AND pol.inventory_item_id=? AND prl.unit_cost_minor=?
           AND prl.received_quantity
             - COALESCE((SELECT SUM(sbl.invoiced_quantity)
                         FROM supplier_bill_lines sbl
                         JOIN supplier_bills sb ON sb.id=sbl.bill_id
                         WHERE sbl.purchase_receipt_line_id=prl.id
                           AND sb.status<>'cancelled'),0)
             - COALESCE((SELECT SUM(srl.returned_quantity)
                         FROM supplier_return_lines srl
                         JOIN supplier_returns sr ON sr.id=srl.supplier_return_id
                         WHERE srl.purchase_receipt_line_id=prl.id
                           AND sr.status='posted'),0)
             - COALESCE((SELECT SUM(legacy.returned_quantity)
                         FROM supplier_return_lines legacy
                         JOIN supplier_returns legacy_header
                           ON legacy_header.id=legacy.supplier_return_id
                         WHERE legacy_header.supplier_id=po.supplier_id
                           AND legacy.inventory_item_id=pol.inventory_item_id
                           AND legacy.purchase_receipt_line_id IS NULL
                           AND legacy_header.status='posted'),0) >= ?
         ORDER BY pr.received_at_utc, prl.id
         LIMIT 1",
    )
    .bind(supplier_id)
    .bind(inventory_item_id)
    .bind(unit_cost_minor)
    .bind(quantity)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or_else(AppError::invalid_input)?;
    Ok((row.try_get("order_line_id")?, row.try_get("receipt_line_id")?))
}

async fn load_supplier_return(
    connection: &mut sqlx::SqliteConnection,
    return_id: &str,
) -> Result<SupplierReturnRecord, AppError> {
    let row = sqlx::query("SELECT sr.id, sr.return_number, sr.supplier_id, s.name AS supplier_name, sr.status, sr.notes, sr.version FROM supplier_returns sr JOIN suppliers s ON s.id = sr.supplier_id WHERE sr.id = ?")
        .bind(return_id)
        .fetch_one(&mut *connection)
        .await?;
    let lines = sqlx::query("SELECT id, inventory_item_id, sku_snapshot, name_snapshot, returned_quantity, unit_cost_minor FROM supplier_return_lines WHERE supplier_return_id = ? ORDER BY id")
        .bind(return_id)
        .fetch_all(&mut *connection)
        .await?
        .into_iter()
        .map(|row| Ok(SupplierReturnLineRecord {
            id: row.try_get("id")?,
            inventory_item_id: row.try_get("inventory_item_id")?,
            sku_snapshot: row.try_get("sku_snapshot")?,
            name_snapshot: row.try_get("name_snapshot")?,
            returned_quantity: row.try_get("returned_quantity")?,
            unit_cost_minor: row.try_get("unit_cost_minor")?,
        }))
        .collect::<Result<Vec<_>, sqlx::Error>>()?;
    Ok(SupplierReturnRecord {
        id: row.try_get("id")?,
        return_number: row.try_get("return_number")?,
        supplier_id: row.try_get("supplier_id")?,
        supplier_name: row.try_get("supplier_name")?,
        status: row.try_get("status")?,
        notes: row.try_get("notes")?,
        version: row.try_get("version")?,
        lines,
    })
}

#[tauri::command]
pub async fn create_supplier_return(
    startup: State<'_, AppStartupState>,
    token: String,
    input: CreateSupplierReturnInput,
) -> Result<SupplierReturnRecord, AppError> {
    if !valid_text(&input.return_number, 40)
        || input.supplier_id.len() != 36
        || input.lines.is_empty()
        || input.lines.len() > 200
        || input.notes.as_deref().is_some_and(|value| value.chars().count() > 2000)
    {
        return Err(AppError::invalid_input());
    }
    let token = Zeroizing::new(token);
    let database = startup.database().ok_or_else(AppError::database_unavailable)?;
    let mut operation = database.acquire_operation().await?;
    let session = auth_service::require_permission(
        operation.connection(),
        &token,
        "purchasing.manage",
    )
    .await
    .map_err(AppError::from_auth)?;
    let id = new_id()?;
    let mut tx = operation.connection().begin().await?;
    let supplier_active: i64 = sqlx::query_scalar("SELECT is_active FROM suppliers WHERE id = ?")
        .bind(&input.supplier_id)
        .fetch_one(&mut *tx)
        .await?;
    if supplier_active != 1 {
        tx.rollback().await?;
        return Err(AppError::invalid_input());
    }
    sqlx::query("INSERT INTO supplier_returns (id, return_number, supplier_id, notes, created_by_user_id) VALUES (?, ?, ?, ?, ?)")
        .bind(&id)
        .bind(input.return_number.trim())
        .bind(&input.supplier_id)
        .bind(input.notes.as_deref())
        .bind(&session.user.id)
        .execute(&mut *tx)
        .await?;
    let mut seen_items = std::collections::HashSet::new();
    for line in &input.lines {
        if line.inventory_item_id.len() != 36
            || line.returned_quantity < 1
            || line.unit_cost_minor < 0
            || !seen_items.insert(line.inventory_item_id.clone())
        {
            tx.rollback().await?;
            return Err(AppError::invalid_input());
        }
        let item = sqlx::query("SELECT sku, name, is_active FROM inventory_items WHERE id = ?")
            .bind(&line.inventory_item_id)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or_else(AppError::invalid_input)?;
        if item.try_get::<i64, _>("is_active")? != 1 {
            tx.rollback().await?;
            return Err(AppError::invalid_input());
        }
        let (order_line_id, receipt_line_id) = resolve_unbilled_receipt_source(
            &mut tx, &input.supplier_id, &line.inventory_item_id,
            line.returned_quantity, line.unit_cost_minor,
        ).await?;
        let line_id = new_id()?;
        sqlx::query("INSERT INTO supplier_return_lines (id, supplier_return_id, inventory_item_id, sku_snapshot, name_snapshot, returned_quantity, unit_cost_minor, purchase_order_line_id, purchase_receipt_line_id) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)")
            .bind(line_id)
            .bind(&id)
            .bind(&line.inventory_item_id)
            .bind(item.try_get::<String, _>("sku")?)
            .bind(item.try_get::<String, _>("name")?)
            .bind(line.returned_quantity)
            .bind(line.unit_cost_minor)
            .bind(order_line_id)
            .bind(receipt_line_id)
            .execute(&mut *tx)
            .await?;
    }
    auth_service::insert_audit(
        &mut tx,
        Some(&session.user.id),
        None,
        "purchasing.supplier_return.create",
        "supplier_return",
        Some(&id),
        "success",
        None,
    )
    .await?;
    let record = load_supplier_return(&mut tx, &id).await?;
    tx.commit().await?;
    Ok(record)
}

#[tauri::command]
pub async fn list_supplier_returns(
    startup: State<'_, AppStartupState>,
    token: String,
    supplier_id: Option<String>,
    limit: i64,
    offset: i64,
) -> Result<Vec<SupplierReturnRecord>, AppError> {
    if !(1..=100).contains(&limit)
        || offset < 0
        || supplier_id.as_ref().is_some_and(|value| value.len() != 36)
    {
        return Err(AppError::invalid_input());
    }
    let token = Zeroizing::new(token);
    let database = startup.database().ok_or_else(AppError::database_unavailable)?;
    let mut operation = database.acquire_operation().await?;
    auth_service::require_permission(
        operation.connection(),
        &token,
        "purchasing.read",
    )
    .await
    .map_err(AppError::from_auth)?;
    let ids = sqlx::query_scalar::<_, String>("SELECT id FROM supplier_returns WHERE (? IS NULL OR supplier_id = ?) ORDER BY created_at_utc DESC, id DESC LIMIT ? OFFSET ?")
        .bind(supplier_id.as_deref())
        .bind(supplier_id.as_deref())
        .bind(limit)
        .bind(offset)
        .fetch_all(operation.connection())
        .await?;
    let mut records = Vec::with_capacity(ids.len());
    for id in ids {
        records.push(load_supplier_return(operation.connection(), &id).await?);
    }
    Ok(records)
}

#[tauri::command]
pub async fn post_supplier_return(
    startup: State<'_, AppStartupState>,
    token: String,
    return_id: String,
    expected_version: i64,
) -> Result<SupplierReturnRecord, AppError> {
    if return_id.len() != 36 || expected_version < 1 {
        return Err(AppError::invalid_input());
    }
    let token = Zeroizing::new(token);
    let database = startup.database().ok_or_else(AppError::database_unavailable)?;
    let mut operation = database.acquire_operation().await?;
    let session = auth_service::require_permission(
        operation.connection(),
        &token,
        "purchasing.manage",
    )
    .await
    .map_err(AppError::from_auth)?;
    let mut tx = operation.connection().begin().await?;
    let header = sqlx::query("SELECT supplier_id, status, version FROM supplier_returns WHERE id = ?")
        .bind(&return_id)
        .fetch_one(&mut *tx)
        .await?;
    let supplier_id: String = header.try_get("supplier_id")?;
    if header.try_get::<String, _>("status")? != "draft"
        || header.try_get::<i64, _>("version")? != expected_version
    {
        tx.rollback().await?;
        return Err(AppError::invalid_input());
    }
    let lines = sqlx::query("SELECT id, inventory_item_id, returned_quantity, unit_cost_minor FROM supplier_return_lines WHERE supplier_return_id = ?")
        .bind(&return_id)
        .fetch_all(&mut *tx)
        .await?;
    if lines.is_empty() {
        tx.rollback().await?;
        return Err(AppError::invalid_input());
    }
    let mut return_value_minor = 0_i64;
    for line in lines {
        let line_id: String = line.try_get("id")?;
        let item_id: String = line.try_get("inventory_item_id")?;
        let quantity: i64 = line.try_get("returned_quantity")?;
        let cost: i64 = line.try_get("unit_cost_minor")?;
        let line_value = quantity.checked_mul(cost).ok_or_else(AppError::invalid_input)?;
        return_value_minor = return_value_minor.checked_add(line_value).ok_or_else(AppError::invalid_input)?;
        let current_quantity: i64 = sqlx::query_scalar(
            "SELECT quantity_on_hand FROM inventory_items WHERE id = ?",
        )
        .bind(&item_id)
        .fetch_one(&mut *tx)
        .await?;
        if current_quantity.checked_sub(quantity).is_none_or(|next| next < 0) {
            tx.rollback().await?;
            return Err(AppError::invalid_input());
        }
        let movement_id = new_id()?;
        sqlx::query("INSERT INTO inventory_movements (id, inventory_item_id, quantity_delta, movement_type, reference_type, reference_id, unit_cost_minor, note, created_by_user_id) VALUES (?, ?, ?, 'adjustment', 'supplier_return_line', ?, ?, ?, ?)")
            .bind(movement_id)
            .bind(item_id)
            .bind(-quantity)
            .bind(&line_id)
            .bind(cost)
            .bind(format!("Supplier return {}", return_id))
            .bind(&session.user.id)
            .execute(&mut *tx)
            .await?;
    }
    if return_value_minor > 0 {
        let available_grni: i64 = sqlx::query_scalar(
            "SELECT COALESCE(SUM(jl.credit_minor-jl.debit_minor),0) FROM journal_lines jl JOIN journal_entries je ON je.id=jl.journal_entry_id JOIN financial_accounts fa ON fa.id=jl.account_id LEFT JOIN purchase_receipts pr ON je.source_type='purchase_receipt' AND pr.id=je.source_id LEFT JOIN purchase_orders po ON po.id=pr.purchase_order_id LEFT JOIN supplier_bills sb ON je.source_type='supplier_bill' AND sb.id=je.source_id LEFT JOIN supplier_returns sr ON je.source_type='supplier_return' AND sr.id=je.source_id WHERE fa.code='2200' AND je.status='posted' AND (po.supplier_id=? OR sb.supplier_id=? OR sr.supplier_id=?)",
        )
        .bind(&supplier_id)
        .bind(&supplier_id)
        .bind(&supplier_id)
        .fetch_one(&mut *tx)
        .await?;
        if available_grni < return_value_minor {
            tx.rollback().await?;
            return Err(AppError::invalid_input());
        }
        post_journal(
            &mut tx,
            &format!("J-SUPPLIER-RETURN-{}", return_id),
            "supplier_return",
            &return_id,
            "Supplier return against unbilled goods",
            &session.user.id,
            &[
                JournalLine { code: "2200", debit: return_value_minor, credit: 0, memo: "Reduce goods received not invoiced" },
                JournalLine { code: "1200", debit: 0, credit: return_value_minor, memo: "Inventory returned to supplier" },
            ],
        )
        .await?;
    }
    let updated = sqlx::query("UPDATE supplier_returns SET status = 'posted', posted_by_user_id = ?, version = version + 1 WHERE id = ? AND status = 'draft' AND version = ?")
        .bind(&session.user.id)
        .bind(&return_id)
        .bind(expected_version)
        .execute(&mut *tx)
        .await?;
    if updated.rows_affected() != 1 {
        tx.rollback().await?;
        return Err(AppError::invalid_input());
    }
    auth_service::insert_audit(
        &mut tx,
        Some(&session.user.id),
        None,
        "purchasing.supplier_return.post",
        "supplier_return",
        Some(&return_id),
        "success",
        None,
    )
    .await?;
    let record = load_supplier_return(&mut tx, &return_id).await?;
    tx.commit().await?;
    Ok(record)
}

#[tauri::command]
pub async fn cancel_supplier_return(
    startup: State<'_, AppStartupState>,
    token: String,
    return_id: String,
    expected_version: i64,
) -> Result<SupplierReturnRecord, AppError> {
    if return_id.len() != 36 || expected_version < 1 {
        return Err(AppError::invalid_input());
    }
    let token = Zeroizing::new(token);
    let database = startup.database().ok_or_else(AppError::database_unavailable)?;
    let mut operation = database.acquire_operation().await?;
    let session = auth_service::require_permission(
        operation.connection(),
        &token,
        "purchasing.manage",
    )
    .await
    .map_err(AppError::from_auth)?;
    let mut tx = operation.connection().begin().await?;
    let updated = sqlx::query("UPDATE supplier_returns SET status = 'cancelled', version = version + 1 WHERE id = ? AND version = ? AND status = 'draft'")
        .bind(&return_id)
        .bind(expected_version)
        .execute(&mut *tx)
        .await?;
    if updated.rows_affected() != 1 {
        tx.rollback().await?;
        return Err(AppError::invalid_input());
    }
    auth_service::insert_audit(
        &mut tx,
        Some(&session.user.id),
        None,
        "purchasing.supplier_return.cancel",
        "supplier_return",
        Some(&return_id),
        "success",
        None,
    )
    .await?;
    let record = load_supplier_return(&mut tx, &return_id).await?;
    tx.commit().await?;
    Ok(record)
}


#[tauri::command]
pub async fn adjust_purchase_order_line_quantity(
    startup: State<'_, AppStartupState>,
    token: String,
    purchase_order_line_id: String,
    expected_version: i64,
    ordered_quantity: i64,
) -> Result<PurchaseOrderRecord, AppError> {
    if purchase_order_line_id.len() != 36 || expected_version < 1 || ordered_quantity < 1 {
        return Err(AppError::invalid_input());
    }
    let token = Zeroizing::new(token);
    let database = startup.database().ok_or_else(AppError::database_unavailable)?;
    let mut operation = database.acquire_operation().await?;
    let session = auth_service::require_permission(
        operation.connection(),
        &token,
        "purchasing.manage",
    )
    .await
    .map_err(AppError::from_auth)?;
    let mut tx = operation.connection().begin().await?;
    let line = sqlx::query("SELECT purchase_order_id, received_quantity FROM purchase_order_lines WHERE id = ?")
        .bind(&purchase_order_line_id)
        .fetch_one(&mut *tx)
        .await?;
    let order_id: String = line.try_get("purchase_order_id")?;
    let received: i64 = line.try_get("received_quantity")?;
    if ordered_quantity < received {
        tx.rollback().await?;
        return Err(AppError::invalid_input());
    }
    let updated = sqlx::query("UPDATE purchase_order_lines SET ordered_quantity = ?, version = version + 1 WHERE id = ? AND version = ? AND EXISTS (SELECT 1 FROM purchase_orders WHERE id = purchase_order_lines.purchase_order_id AND status IN ('ordered', 'partially_received'))")
        .bind(ordered_quantity)
        .bind(&purchase_order_line_id)
        .bind(expected_version)
        .execute(&mut *tx)
        .await?;
    if updated.rows_affected() != 1 {
        tx.rollback().await?;
        return Err(AppError::invalid_input());
    }
    let outstanding: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM purchase_order_lines WHERE purchase_order_id = ? AND received_quantity < ordered_quantity")
        .bind(&order_id)
        .fetch_one(&mut *tx)
        .await?;
    let next_status = if outstanding == 0 { "received" } else { "partially_received" };
    sqlx::query("UPDATE purchase_orders SET status = ?, updated_at_utc = strftime('%Y-%m-%dT%H:%M:%fZ','now'), version = version + 1 WHERE id = ? AND status IN ('ordered', 'partially_received')")
        .bind(next_status)
        .bind(&order_id)
        .execute(&mut *tx)
        .await?;
    auth_service::insert_audit(
        &mut tx,
        Some(&session.user.id),
        None,
        "purchasing.order_line.quantity_adjust",
        "purchase_order_line",
        Some(&purchase_order_line_id),
        "success",
        None,
    )
    .await?;
    let record = load_purchase_order(&mut tx, &order_id).await?;
    tx.commit().await?;
    Ok(record)
}


#[derive(Debug, Clone, Deserialize)]
pub struct UpdateSupplierReturnInput {
    pub return_id: String,
    pub expected_version: i64,
    pub notes: Option<String>,
    pub lines: Vec<SupplierReturnLineInput>,
}

#[tauri::command]
pub async fn update_supplier_return(
    startup: State<'_, AppStartupState>,
    token: String,
    input: UpdateSupplierReturnInput,
) -> Result<SupplierReturnRecord, AppError> {
    if input.return_id.len() != 36
        || input.expected_version < 1
        || input.lines.is_empty()
        || input.lines.len() > 200
        || input.notes.as_deref().is_some_and(|value| value.chars().count() > 2000)
    {
        return Err(AppError::invalid_input());
    }
    let token = Zeroizing::new(token);
    let database = startup.database().ok_or_else(AppError::database_unavailable)?;
    let mut operation = database.acquire_operation().await?;
    let session = auth_service::require_permission(
        operation.connection(),
        &token,
        "purchasing.manage",
    )
    .await
    .map_err(AppError::from_auth)?;
    let mut tx = operation.connection().begin().await?;
    let result = sqlx::query("UPDATE supplier_returns SET notes = ?, version = version + 1 WHERE id = ? AND status = 'draft' AND version = ?")
        .bind(input.notes.as_deref())
        .bind(&input.return_id)
        .bind(input.expected_version)
        .execute(&mut *tx)
        .await?;
    if result.rows_affected() != 1 {
        tx.rollback().await?;
        return Err(AppError::invalid_input());
    }
    sqlx::query("DELETE FROM supplier_return_lines WHERE supplier_return_id = ?")
        .bind(&input.return_id)
        .execute(&mut *tx)
        .await?;
    let supplier_id: String = sqlx::query_scalar(
        "SELECT supplier_id FROM supplier_returns WHERE id=?",
    ).bind(&input.return_id).fetch_one(&mut *tx).await?;
    let mut seen_items = std::collections::HashSet::new();
    for line in &input.lines {
        if line.inventory_item_id.len() != 36
            || line.returned_quantity < 1
            || line.unit_cost_minor < 0
            || !seen_items.insert(line.inventory_item_id.clone())
        {
            tx.rollback().await?;
            return Err(AppError::invalid_input());
        }
        let item = sqlx::query("SELECT sku, name FROM inventory_items WHERE id = ?")
            .bind(&line.inventory_item_id)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or_else(AppError::invalid_input)?;
        let (order_line_id, receipt_line_id) = resolve_unbilled_receipt_source(
            &mut tx, &supplier_id, &line.inventory_item_id,
            line.returned_quantity, line.unit_cost_minor,
        ).await?;
        let line_id = new_id()?;
        sqlx::query("INSERT INTO supplier_return_lines (id, supplier_return_id, inventory_item_id, sku_snapshot, name_snapshot, returned_quantity, unit_cost_minor, purchase_order_line_id, purchase_receipt_line_id) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)")
            .bind(line_id)
            .bind(&input.return_id)
            .bind(&line.inventory_item_id)
            .bind(item.try_get::<String, _>("sku")?)
            .bind(item.try_get::<String, _>("name")?)
            .bind(line.returned_quantity)
            .bind(line.unit_cost_minor)
            .bind(order_line_id)
            .bind(receipt_line_id)
            .execute(&mut *tx)
            .await?;
    }
    auth_service::insert_audit(
        &mut tx,
        Some(&session.user.id),
        None,
        "purchasing.supplier_return.update",
        "supplier_return",
        Some(&input.return_id),
        "success",
        None,
    )
    .await?;
    let record = load_supplier_return(&mut tx, &input.return_id).await?;
    tx.commit().await?;
    Ok(record)
}


#[cfg(test)]
mod purchasing_command_rbac_tests {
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
    fn purchasing_mutation_commands_deny_salesperson_on_direct_invocation() {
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
                "purchasing-rbac-owner".to_owned(),
                "Purchasing RBAC Owner".to_owned(),
                "test-only-password-with-sufficient-length".to_owned(),
                None,
            )
            .await
            .expect("test Super Admin should be created");

            create_employee(
                startup.clone(),
                owner.token,
                "purchasing-rbac-salesperson".to_owned(),
                "Purchasing RBAC Salesperson".to_owned(),
                "salesperson-test-password-with-sufficient-length".to_owned(),
                "salesperson".to_owned(),
            )
            .await
            .expect("salesperson should be created");

            let salesperson = login(
                startup.clone(),
                "purchasing-rbac-salesperson".to_owned(),
                "salesperson-test-password-with-sufficient-length".to_owned(),
                None,
            )
            .await
            .expect("salesperson should be able to sign in");

            let denied = create_supplier(
                startup.clone(),
                salesperson.token,
                CreateSupplierInput {
                    supplier_code: "RBAC-DENIED-SUP".to_owned(),
                    name: "Must Not Be Created".to_owned(),
                    phone: None,
                    email: None,
                    address: None,
                    notes: None,
                },
            )
            .await
            .expect_err("salesperson must not create suppliers by direct invocation");
            assert_eq!(denied.code, AppErrorCode::PermissionDenied);

            let database = startup
                .database()
                .expect("test database should remain available");
            let persisted_count: i64 = sqlx::query_scalar(
                "SELECT COUNT(*) FROM suppliers WHERE supplier_code = 'RBAC-DENIED-SUP'",
            )
            .fetch_one(database.test_pool())
            .await
            .expect("test database should be queryable after the denied command");
            assert_eq!(
                persisted_count, 0,
                "a denied direct mutation must not persist a supplier"
            );

            if let Some(database) = startup.database() {
                database.shutdown().await;
            }
        });
    }
}
