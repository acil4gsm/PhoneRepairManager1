use sqlx::{migrate::Migrator, sqlite::SqlitePoolOptions};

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

async fn migrated_pool() -> sqlx::SqlitePool {
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .expect("isolated SQLite pool should open");
    MIGRATOR.run(&pool).await.expect("all migrations should apply");
    pool
}

async fn seed_supplier_order(pool: &sqlx::SqlitePool) {
    sqlx::query("INSERT INTO suppliers(id,supplier_code,name) VALUES('00000000-0000-4000-8000-000000000601','SUP-1','Test Supplier')")
        .execute(pool).await.unwrap();
    sqlx::query("INSERT INTO inventory_items(id,sku,name,category,cost_minor,sale_price_minor) VALUES('00000000-0000-4000-8000-000000000602','SKU-1','Test Cable','Cables',100,200)")
        .execute(pool).await.unwrap();
    sqlx::query("INSERT INTO purchase_orders(id,po_number,supplier_id,status) VALUES('00000000-0000-4000-8000-000000000603','PO-1','00000000-0000-4000-8000-000000000601','ordered')")
        .execute(pool).await.unwrap();
    sqlx::query("INSERT INTO purchase_order_lines(id,purchase_order_id,inventory_item_id,sku_snapshot,name_snapshot,unit_cost_minor,ordered_quantity) VALUES('00000000-0000-4000-8000-000000000604','00000000-0000-4000-8000-000000000603','00000000-0000-4000-8000-000000000602','SKU-1','Test Cable',100,10)")
        .execute(pool).await.unwrap();
}

#[test]
fn purchasing_migration_creates_supplier_and_receipt_schema() {
    run(async {
        let pool = migrated_pool().await;
        let version: i64 = sqlx::query_scalar("SELECT schema_version FROM app_info WHERE id=1").fetch_one(&pool).await.unwrap();
        assert_eq!(version, 4);
        for table in ["suppliers","purchase_orders","purchase_order_lines","purchase_receipts","purchase_receipt_lines"] {
            let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name=?").bind(table).fetch_one(&pool).await.unwrap();
            assert_eq!(count, 1, "missing table {table}");
        }
        for permission in ["purchasing.read","purchasing.manage"] {
            let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM permissions WHERE code=?").bind(permission).fetch_one(&pool).await.unwrap();
            assert_eq!(count, 1);
        }
        pool.close().await;
    });
}

#[test]
fn receipt_lines_cannot_over_receive_and_posted_receipts_are_immutable() {
    run(async {
        let pool = migrated_pool().await;
        seed_supplier_order(&pool).await;
        sqlx::query("INSERT INTO purchase_receipts(id,receipt_number,purchase_order_id) VALUES('00000000-0000-4000-8000-000000000605','GRN-1','00000000-0000-4000-8000-000000000603')")
            .execute(&pool).await.unwrap();

        let over_receipt = sqlx::query("INSERT INTO purchase_receipt_lines(id,receipt_id,purchase_order_line_id,received_quantity,unit_cost_minor) VALUES('00000000-0000-4000-8000-000000000606','00000000-0000-4000-8000-000000000605','00000000-0000-4000-8000-000000000604',11,100)")
            .execute(&pool).await;
        assert!(over_receipt.is_err(), "receipt quantity must not exceed remaining PO quantity");

        sqlx::query("INSERT INTO purchase_receipt_lines(id,receipt_id,purchase_order_line_id,received_quantity,unit_cost_minor) VALUES('00000000-0000-4000-8000-000000000607','00000000-0000-4000-8000-000000000605','00000000-0000-4000-8000-000000000604',4,100)")
            .execute(&pool).await.unwrap();
        sqlx::query("UPDATE purchase_receipts SET status='posted' WHERE id='00000000-0000-4000-8000-000000000605'")
            .execute(&pool).await.unwrap();

        let edit_line = sqlx::query("UPDATE purchase_receipt_lines SET received_quantity=3 WHERE id='00000000-0000-4000-8000-000000000607'")
            .execute(&pool).await;
        assert!(edit_line.is_err(), "posted receipt lines must be immutable");
        let edit_header = sqlx::query("UPDATE purchase_receipts SET notes='rewritten' WHERE id='00000000-0000-4000-8000-000000000605'")
            .execute(&pool).await;
        assert!(edit_header.is_err(), "posted receipt header must be immutable");
        pool.close().await;
    });
}

#[test]
fn received_po_line_snapshot_is_locked_and_stock_source_is_unique() {
    run(async {
        let pool = migrated_pool().await;
        seed_supplier_order(&pool).await;
        sqlx::query("UPDATE purchase_order_lines SET received_quantity=2 WHERE id='00000000-0000-4000-8000-000000000604'")
            .execute(&pool).await.unwrap();
        let change_cost = sqlx::query("UPDATE purchase_order_lines SET unit_cost_minor=125 WHERE id='00000000-0000-4000-8000-000000000604'")
            .execute(&pool).await;
        assert!(change_cost.is_err(), "received line cost snapshot must not be rewritten");

        sqlx::query("INSERT INTO inventory_movements(id,inventory_item_id,quantity_delta,movement_type,reference_type,reference_id) VALUES('00000000-0000-4000-8000-000000000608','00000000-0000-4000-8000-000000000602',2,'purchase','purchase_receipt_line','00000000-0000-4000-8000-000000000607')")
            .execute(&pool).await.unwrap();
        let duplicate_source = sqlx::query("INSERT INTO inventory_movements(id,inventory_item_id,quantity_delta,movement_type,reference_type,reference_id) VALUES('00000000-0000-4000-8000-000000000609','00000000-0000-4000-8000-000000000602',2,'purchase','purchase_receipt_line','00000000-0000-4000-8000-000000000607')")
            .execute(&pool).await;
        assert!(duplicate_source.is_err(), "a posted receipt line can create only one source movement");
        pool.close().await;
    });
}
