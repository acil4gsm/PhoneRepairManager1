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
        .expect("isolated in-memory SQLite pool should open");
    MIGRATOR
        .run(&pool)
        .await
        .expect("all migrations should apply");
    pool
}

#[test]
fn core_mvp_tables_are_created_by_additive_migrations() {
    run(async {
        let pool = migrated_pool().await;
        for table in [
            "customers",
            "devices",
            "repair_orders",
            "repair_order_status_history",
            "inventory_items",
            "inventory_movements",
            "suppliers",
            "purchase_orders",
            "purchase_order_lines",
            "purchase_receipts",
            "purchase_receipt_lines",
            "supplier_returns",
            "supplier_return_lines",
        ] {
            let exists: i64 = sqlx::query_scalar(
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?",
            )
            .bind(table)
            .fetch_one(&pool)
            .await
            .unwrap();
            assert_eq!(exists, 1, "missing MVP table: {table}");
        }

        let schema_version: i64 =
            sqlx::query_scalar("SELECT schema_version FROM app_info WHERE id = 1")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(schema_version, 9);
        pool.close().await;
    });
}

#[test]
fn repair_records_require_existing_customer_and_device() {
    run(async {
        let pool = migrated_pool().await;
        sqlx::query(
            "INSERT INTO customers (id, customer_number, full_name, phone) VALUES (?, ?, ?, ?)",
        )
        .bind("00000000-0000-4000-8000-000000000410")
        .bind("C-0001")
        .bind("Test Customer")
        .bind("0550000000")
        .execute(&pool)
        .await
        .unwrap();

        let invalid = sqlx::query(
            "INSERT INTO devices (id, customer_id, device_type, brand, model) VALUES (?, ?, 'phone', 'Test', 'Model')",
        )
        .bind("00000000-0000-4000-8000-000000000401")
        .bind("00000000-0000-4000-8000-000000000499")
        .execute(&pool)
        .await;
        assert!(
            invalid.is_err(),
            "device must reference an existing customer"
        );

        sqlx::query(
            "INSERT INTO devices (id, customer_id, device_type, brand, model) VALUES (?, ?, 'phone', 'Test', 'Model')",
        )
        .bind("00000000-0000-4000-8000-000000000411")
        .bind("00000000-0000-4000-8000-000000000410")
        .execute(&pool)
        .await
        .unwrap();

        let mismatched_repair = sqlx::query(
            "INSERT INTO repair_orders (id, job_number, customer_id, device_id, problem_description) VALUES (?, ?, ?, ?, ?)",
        )
        .bind("00000000-0000-4000-8000-000000000412")
        .bind("R-0001")
        .bind("00000000-0000-4000-8000-000000000499")
        .bind("00000000-0000-4000-8000-000000000411")
        .bind("Screen damaged")
        .execute(&pool)
        .await;
        assert!(
            mismatched_repair.is_err(),
            "repair customer must own its selected device"
        );

        sqlx::query(
            "INSERT INTO repair_orders (id, job_number, customer_id, device_id, problem_description) VALUES (?, ?, ?, ?, ?)",
        )
        .bind("00000000-0000-4000-8000-000000000413")
        .bind("R-0002")
        .bind("00000000-0000-4000-8000-000000000410")
        .bind("00000000-0000-4000-8000-000000000411")
        .bind("Charging port damaged")
        .execute(&pool)
        .await
        .unwrap();

        let reassignment = sqlx::query(
            "UPDATE devices SET customer_id = '00000000-0000-4000-8000-000000000499' WHERE id = '00000000-0000-4000-8000-000000000411'",
        )
        .execute(&pool)
        .await;
        assert!(
            reassignment.is_err(),
            "device ownership cannot change after repair history exists"
        );

        sqlx::query(
            "INSERT INTO repair_order_status_history (id, repair_order_id, new_status) VALUES (?, ?, 'received')",
        )
        .bind("00000000-0000-4000-8000-000000000414")
        .bind("00000000-0000-4000-8000-000000000413")
        .execute(&pool)
        .await
        .unwrap();

        let history_update = sqlx::query(
            "UPDATE repair_order_status_history SET note = 'rewritten' WHERE id = '00000000-0000-4000-8000-000000000414'",
        )
        .execute(&pool)
        .await;
        assert!(
            history_update.is_err(),
            "repair status history must not be editable"
        );

        let history_delete = sqlx::query(
            "DELETE FROM repair_order_status_history WHERE id = '00000000-0000-4000-8000-000000000414'",
        )
        .execute(&pool)
        .await;
        assert!(
            history_delete.is_err(),
            "repair status history must not be deletable"
        );
        pool.close().await;
    });
}

#[test]
fn inventory_movements_are_append_only_and_money_uses_integer_minor_units() {
    run(async {
        let pool = migrated_pool().await;

        sqlx::query(
            "INSERT INTO inventory_items (id, sku, name, category, cost_minor, sale_price_minor) VALUES (?, ?, ?, ?, ?, ?)",
        )
        .bind("00000000-0000-4000-8000-000000000501")
        .bind("CASE-001")
        .bind("Phone case")
        .bind("accessories")
        .bind(12500_i64)
        .bind(20000_i64)
        .execute(&pool)
        .await
        .unwrap();

        let stored_type: String = sqlx::query_scalar(
            "SELECT typeof(sale_price_minor) FROM inventory_items WHERE sku = 'CASE-001'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(stored_type, "integer");

        sqlx::query(
            "INSERT INTO inventory_movements (id, inventory_item_id, quantity_delta, movement_type) VALUES (?, ?, ?, 'opening')",
        )
        .bind("00000000-0000-4000-8000-000000000502")
        .bind("00000000-0000-4000-8000-000000000501")
        .bind(10_i64)
        .execute(&pool)
        .await
        .unwrap();

        let quantity: i64 = sqlx::query_scalar(
            "SELECT quantity_on_hand FROM inventory_items WHERE sku = 'CASE-001'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(quantity, 10, "movement insertion must update on-hand stock");

        let overdraw = sqlx::query(
            "INSERT INTO inventory_movements (id, inventory_item_id, quantity_delta, movement_type) VALUES (?, ?, ?, 'sale')",
        )
        .bind("00000000-0000-4000-8000-000000000503")
        .bind("00000000-0000-4000-8000-000000000501")
        .bind(-11_i64)
        .execute(&pool)
        .await;
        assert!(overdraw.is_err(), "stock must never become negative");

        // A later failure in the same transaction must roll back both the
        // append-only movement row and the trigger-maintained stock projection.
        let mut transaction = pool.begin().await.unwrap();
        sqlx::query(
            "INSERT INTO inventory_movements (id, inventory_item_id, quantity_delta, movement_type) VALUES (?, ?, ?, 'adjustment')",
        )
        .bind("00000000-0000-4000-8000-000000000504")
        .bind("00000000-0000-4000-8000-000000000501")
        .bind(-4_i64)
        .execute(&mut *transaction)
        .await
        .unwrap();

        let duplicate_after_movement = sqlx::query(
            "INSERT INTO inventory_movements (id, inventory_item_id, quantity_delta, movement_type) VALUES (?, ?, ?, 'adjustment')",
        )
        .bind("00000000-0000-4000-8000-000000000502")
        .bind("00000000-0000-4000-8000-000000000501")
        .bind(1_i64)
        .execute(&mut *transaction)
        .await;
        assert!(duplicate_after_movement.is_err());
        transaction.rollback().await.unwrap();

        let quantity_after_rollback: i64 = sqlx::query_scalar(
            "SELECT quantity_on_hand FROM inventory_items WHERE sku = 'CASE-001'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(
            quantity_after_rollback, 10,
            "trigger-applied quantity changes must roll back with their movement transaction"
        );

        let movement_count: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM inventory_movements WHERE inventory_item_id = ?",
        )
        .bind("00000000-0000-4000-8000-000000000501")
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(
            movement_count, 1,
            "failed transaction must leave no partial movement"
        );

        let update = sqlx::query(
            "UPDATE inventory_movements SET quantity_delta = 9 WHERE id = '00000000-0000-4000-8000-000000000502'",
        )
        .execute(&pool)
        .await;
        assert!(
            update.is_err(),
            "stock movement history must not be mutable"
        );

        let delete = sqlx::query(
            "DELETE FROM inventory_movements WHERE id = '00000000-0000-4000-8000-000000000502'",
        )
        .execute(&pool)
        .await;
        assert!(
            delete.is_err(),
            "stock movement history must not be deletable"
        );

        pool.close().await;
    });
}

#[test]
fn customer_versioning_archival_and_audit_are_transactional() {
    run(async {
        let pool = migrated_pool().await;
        let customer_id = "00000000-0000-4000-8000-000000000710";

        // Create the customer and its audit evidence in one transaction.
        let mut create = pool.begin().await.unwrap();
        sqlx::query(
            "INSERT INTO customers (id, customer_number, full_name, phone) VALUES (?, ?, ?, ?)",
        )
        .bind(customer_id)
        .bind("C-0710")
        .bind("Customer One")
        .bind("0550000710")
        .execute(&mut *create)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO audit_events (id, action_code, entity_type, entity_id, result) VALUES (?, 'customer.create', 'customer', ?, 'success')",
        )
        .bind("00000000-0000-4000-8000-000000000711")
        .bind(customer_id)
        .execute(&mut *create)
        .await
        .unwrap();
        create.commit().await.unwrap();

        let version: i64 = sqlx::query_scalar("SELECT version FROM customers WHERE id = ?")
            .bind(customer_id)
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(version, 1);

        // Optimistic update increments the version; a stale version changes nothing.
        let update = sqlx::query(
            "UPDATE customers SET full_name = ?, version = version + 1 WHERE id = ? AND version = 1 AND is_archived = 0",
        )
        .bind("Customer One Updated")
        .bind(customer_id)
        .execute(&pool)
        .await
        .unwrap();
        assert_eq!(update.rows_affected(), 1);

        let stale = sqlx::query(
            "UPDATE customers SET full_name = ?, version = version + 1 WHERE id = ? AND version = 1 AND is_archived = 0",
        )
        .bind("Stale Update")
        .bind(customer_id)
        .execute(&pool)
        .await
        .unwrap();
        assert_eq!(stale.rows_affected(), 0);

        let current_name: String =
            sqlx::query_scalar("SELECT full_name FROM customers WHERE id = ?")
                .bind(customer_id)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(current_name, "Customer One Updated");

        // A failed audit insert must roll back the associated customer change.
        let mut failed_operation = pool.begin().await.unwrap();
        sqlx::query(
            "UPDATE customers SET full_name = ?, version = version + 1 WHERE id = ? AND version = 2",
        )
        .bind("Must Roll Back")
        .bind(customer_id)
        .execute(&mut *failed_operation)
        .await
        .unwrap();
        let failed_audit = sqlx::query(
            "INSERT INTO audit_events (id, action_code, entity_type, entity_id, result) VALUES (?, 'customer.update', 'customer', ?, 'not-a-valid-result')",
        )
        .bind("00000000-0000-4000-8000-000000000712")
        .bind(customer_id)
        .execute(&mut *failed_operation)
        .await;
        assert!(failed_audit.is_err());
        failed_operation.rollback().await.unwrap();

        let after_rollback: (String, i64) =
            sqlx::query_as("SELECT full_name, version FROM customers WHERE id = ?")
                .bind(customer_id)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(after_rollback, ("Customer One Updated".to_owned(), 2));

        // Archive is soft: default lists exclude it, explicit archived lists retain it.
        let archive = sqlx::query(
            "UPDATE customers SET is_archived = 1, version = version + 1 WHERE id = ? AND version = 2 AND is_archived = 0",
        )
        .bind(customer_id)
        .execute(&pool)
        .await
        .unwrap();
        assert_eq!(archive.rows_affected(), 1);

        let active_count: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM customers WHERE is_archived = 0")
                .fetch_one(&pool)
                .await
                .unwrap();
        let archived_count: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM customers WHERE is_archived = 1")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(active_count, 0);
        assert_eq!(archived_count, 1);

        let audit_count: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM audit_events WHERE entity_type = 'customer' AND entity_id = ?",
        )
        .bind(customer_id)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(audit_count, 1);

        pool.close().await;
    });
}

#[test]
fn purchasing_receipts_reject_over_receipt_and_posted_edits() {
    run(async {
        let pool = migrated_pool().await;
        sqlx::query("INSERT INTO suppliers (id, supplier_code, name) VALUES (?, ?, ?)")
            .bind("00000000-0000-4000-8000-000000000601")
            .bind("SUP-1")
            .bind("Test Supplier")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("INSERT INTO inventory_items (id, sku, name, category) VALUES (?, ?, ?, ?)")
            .bind("00000000-0000-4000-8000-000000000602")
            .bind("SKU-1")
            .bind("Test Cable")
            .bind("Cables")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO purchase_orders (id, po_number, supplier_id, status) VALUES (?, ?, ?, 'draft')",
        )
        .bind("00000000-0000-4000-8000-000000000603")
        .bind("PO-1")
        .bind("00000000-0000-4000-8000-000000000601")
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO purchase_order_lines (id, purchase_order_id, inventory_item_id, sku_snapshot, name_snapshot, unit_cost_minor, ordered_quantity) VALUES (?, ?, ?, ?, ?, ?, ?)",
        )
        .bind("00000000-0000-4000-8000-000000000604")
        .bind("00000000-0000-4000-8000-000000000603")
        .bind("00000000-0000-4000-8000-000000000602")
        .bind("SKU-1")
        .bind("Test Cable")
        .bind(100_i64)
        .bind(10_i64)
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query("UPDATE purchase_orders SET status = 'ordered' WHERE id = ?")
            .bind("00000000-0000-4000-8000-000000000603")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO purchase_receipts (id, receipt_number, purchase_order_id) VALUES (?, ?, ?)",
        )
        .bind("00000000-0000-4000-8000-000000000605")
        .bind("GRN-1")
        .bind("00000000-0000-4000-8000-000000000603")
        .execute(&pool)
        .await
        .unwrap();

        let over_receipt = sqlx::query(
            "INSERT INTO purchase_receipt_lines (id, receipt_id, purchase_order_line_id, received_quantity, unit_cost_minor) VALUES (?, ?, ?, ?, ?)",
        )
        .bind("00000000-0000-4000-8000-000000000606")
        .bind("00000000-0000-4000-8000-000000000605")
        .bind("00000000-0000-4000-8000-000000000604")
        .bind(11_i64)
        .bind(100_i64)
        .execute(&pool)
        .await;
        assert!(over_receipt.is_err());

        sqlx::query(
            "INSERT INTO purchase_receipt_lines (id, receipt_id, purchase_order_line_id, received_quantity, unit_cost_minor) VALUES (?, ?, ?, ?, ?)",
        )
        .bind("00000000-0000-4000-8000-000000000607")
        .bind("00000000-0000-4000-8000-000000000605")
        .bind("00000000-0000-4000-8000-000000000604")
        .bind(4_i64)
        .bind(100_i64)
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query("UPDATE purchase_receipts SET status = 'posted' WHERE id = ?")
            .bind("00000000-0000-4000-8000-000000000605")
            .execute(&pool)
            .await
            .unwrap();

        let edit_line =
            sqlx::query("UPDATE purchase_receipt_lines SET received_quantity = 3 WHERE id = ?")
                .bind("00000000-0000-4000-8000-000000000607")
                .execute(&pool)
                .await;
        assert!(edit_line.is_err());
        let edit_header =
            sqlx::query("UPDATE purchase_receipts SET notes = 'rewritten' WHERE id = ?")
                .bind("00000000-0000-4000-8000-000000000605")
                .execute(&pool)
                .await;
        assert!(edit_header.is_err());

        let advance_received =
            sqlx::query("UPDATE purchase_order_lines SET received_quantity = 4 WHERE id = ?")
                .bind("00000000-0000-4000-8000-000000000604")
                .execute(&pool)
                .await;
        assert!(
            advance_received.is_ok(),
            "receipt posting must be allowed to advance the received quantity"
        );
        let increase_ordered_quantity =
            sqlx::query("UPDATE purchase_order_lines SET ordered_quantity = 12 WHERE id = ?")
                .bind("00000000-0000-4000-8000-000000000604")
                .execute(&pool)
                .await;
        assert!(
            increase_ordered_quantity.is_ok(),
            "an open order may increase its remaining quantity"
        );
        let reduce_below_received =
            sqlx::query("UPDATE purchase_order_lines SET ordered_quantity = 3 WHERE id = ?")
                .bind("00000000-0000-4000-8000-000000000604")
                .execute(&pool)
                .await;
        assert!(reduce_below_received.is_err());

        let rewrite_snapshot =
            sqlx::query("UPDATE purchase_order_lines SET unit_cost_minor = 125 WHERE id = ?")
                .bind("00000000-0000-4000-8000-000000000604")
                .execute(&pool)
                .await;
        assert!(rewrite_snapshot.is_err());

        pool.close().await;
    });
}

#[test]
fn supplier_return_documents_are_immutable_and_cannot_overdraw_stock() {
    run(async {
        let pool = migrated_pool().await;
        sqlx::query("INSERT INTO suppliers (id, supplier_code, name) VALUES (?, ?, ?)")
            .bind("00000000-0000-4000-8000-000000000701")
            .bind("SUP-RET")
            .bind("Return Supplier")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("INSERT INTO inventory_items (id, sku, name, category) VALUES (?, ?, ?, ?)")
            .bind("00000000-0000-4000-8000-000000000702")
            .bind("RET-ITEM")
            .bind("Return Test Item")
            .bind("Accessories")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("INSERT INTO inventory_movements (id, inventory_item_id, quantity_delta, movement_type) VALUES (?, ?, ?, 'opening')")
            .bind("00000000-0000-4000-8000-000000000703")
            .bind("00000000-0000-4000-8000-000000000702")
            .bind(3_i64)
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO supplier_returns (id, return_number, supplier_id) VALUES (?, ?, ?)",
        )
        .bind("00000000-0000-4000-8000-000000000704")
        .bind("SR-1")
        .bind("00000000-0000-4000-8000-000000000701")
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query("INSERT INTO supplier_return_lines (id, supplier_return_id, inventory_item_id, sku_snapshot, name_snapshot, returned_quantity, unit_cost_minor) VALUES (?, ?, ?, ?, ?, ?, ?)")
            .bind("00000000-0000-4000-8000-000000000705")
            .bind("00000000-0000-4000-8000-000000000704")
            .bind("00000000-0000-4000-8000-000000000702")
            .bind("RET-ITEM")
            .bind("Return Test Item")
            .bind(2_i64)
            .bind(100_i64)
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("UPDATE supplier_returns SET status = 'posted' WHERE id = ?")
            .bind("00000000-0000-4000-8000-000000000704")
            .execute(&pool)
            .await
            .unwrap();

        let edit =
            sqlx::query("UPDATE supplier_return_lines SET returned_quantity = 1 WHERE id = ?")
                .bind("00000000-0000-4000-8000-000000000705")
                .execute(&pool)
                .await;
        assert!(edit.is_err());

        let overdraw = sqlx::query("INSERT INTO inventory_movements (id, inventory_item_id, quantity_delta, movement_type) VALUES (?, ?, ?, 'adjustment')")
            .bind("00000000-0000-4000-8000-000000000706")
            .bind("00000000-0000-4000-8000-000000000702")
            .bind(-4_i64)
            .execute(&pool)
            .await;
        assert!(
            overdraw.is_err(),
            "supplier returns must never allow negative stock"
        );
        pool.close().await;
    });
}

#[test]
fn purchase_order_lifecycle_and_submitted_terms_are_guarded() {
    run(async {
        let pool = migrated_pool().await;
        sqlx::query("INSERT INTO suppliers (id, supplier_code, name) VALUES (?, ?, ?)")
            .bind("00000000-0000-4000-8000-000000000801")
            .bind("SUP-STATE")
            .bind("Lifecycle Supplier")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("INSERT INTO purchase_orders (id, po_number, supplier_id) VALUES (?, ?, ?)")
            .bind("00000000-0000-4000-8000-000000000802")
            .bind("PO-STATE")
            .bind("00000000-0000-4000-8000-000000000801")
            .execute(&pool)
            .await
            .unwrap();

        let invalid_skip =
            sqlx::query("UPDATE purchase_orders SET status = 'received' WHERE id = ?")
                .bind("00000000-0000-4000-8000-000000000802")
                .execute(&pool)
                .await;
        assert!(invalid_skip.is_err());

        sqlx::query("UPDATE purchase_orders SET status = 'ordered' WHERE id = ?")
            .bind("00000000-0000-4000-8000-000000000802")
            .execute(&pool)
            .await
            .unwrap();
        let rewrite_terms =
            sqlx::query("UPDATE purchase_orders SET po_number = 'PO-REWRITTEN' WHERE id = ?")
                .bind("00000000-0000-4000-8000-000000000802")
                .execute(&pool)
                .await;
        assert!(rewrite_terms.is_err());

        sqlx::query("UPDATE purchase_orders SET status = 'cancelled' WHERE id = ?")
            .bind("00000000-0000-4000-8000-000000000802")
            .execute(&pool)
            .await
            .unwrap();
        let reopen = sqlx::query("UPDATE purchase_orders SET status = 'ordered' WHERE id = ?")
            .bind("00000000-0000-4000-8000-000000000802")
            .execute(&pool)
            .await;
        assert!(reopen.is_err());
        pool.close().await;
    });
}
