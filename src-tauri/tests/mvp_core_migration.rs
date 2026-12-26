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
            "financial_accounts",
            "journal_entries",
            "journal_lines",
            "fx_rates",
            "sales",
            "invoices",
            "invoice_lines",
            "payments",
            "payment_allocations",
            "credit_notes",
            "credit_note_lines",
            "payment_refunds",
            "cash_register_sessions",
            "cash_register_transactions",
            "expenses",
            "supplier_bills",
            "supplier_bill_lines",
            "supplier_payments",
            "supplier_payment_allocations",
            "bank_transactions",
            "daily_closings",
            "bank_transactions",
            "bank_reconciliations",
            "bank_reconciliation_items",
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
        assert_eq!(schema_version, 22);
        let supplier_credit_account: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM financial_accounts WHERE code='1300' AND account_type='asset' AND normal_side='debit' AND is_active=1",
        ).fetch_one(&pool).await.unwrap();
        assert_eq!(
            supplier_credit_account, 1,
            "supplier credit balance account must be seeded"
        );
        for trigger in [
            "trg_supplier_credit_note_post_validate",
            "trg_supplier_credit_note_post_exact_source",
        ] {
            let exists: i64 = sqlx::query_scalar(
                "SELECT COUNT(*) FROM sqlite_master WHERE type='trigger' AND name=?",
            )
            .bind(trigger)
            .fetch_one(&pool)
            .await
            .unwrap();
            assert_eq!(exists, 1, "missing supplier credit-note guard: {trigger}");
        }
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

        // A supplier return must reference a real posted receipt and its exact order line.
        sqlx::query(
            "INSERT INTO purchase_orders (id, po_number, supplier_id, status) VALUES (?, ?, ?, 'draft')",
        )
        .bind("00000000-0000-4000-8000-000000000707")
        .bind("PO-RET-1")
        .bind("00000000-0000-4000-8000-000000000701")
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO purchase_order_lines (id, purchase_order_id, inventory_item_id, sku_snapshot, name_snapshot, unit_cost_minor, ordered_quantity) VALUES (?, ?, ?, ?, ?, ?, ?)",
        )
        .bind("00000000-0000-4000-8000-000000000708")
        .bind("00000000-0000-4000-8000-000000000707")
        .bind("00000000-0000-4000-8000-000000000702")
        .bind("RET-ITEM")
        .bind("Return Test Item")
        .bind(100_i64)
        .bind(3_i64)
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query("UPDATE purchase_orders SET status = 'ordered' WHERE id = ?")
            .bind("00000000-0000-4000-8000-000000000707")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO purchase_receipts (id, receipt_number, purchase_order_id) VALUES (?, ?, ?)",
        )
        .bind("00000000-0000-4000-8000-000000000709")
        .bind("GRN-RET-1")
        .bind("00000000-0000-4000-8000-000000000707")
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO purchase_receipt_lines (id, receipt_id, purchase_order_line_id, received_quantity, unit_cost_minor) VALUES (?, ?, ?, ?, ?)",
        )
        .bind("00000000-0000-4000-8000-00000000070a")
        .bind("00000000-0000-4000-8000-000000000709")
        .bind("00000000-0000-4000-8000-000000000708")
        .bind(3_i64)
        .bind(100_i64)
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query("UPDATE purchase_receipts SET status = 'posted' WHERE id = ?")
            .bind("00000000-0000-4000-8000-000000000709")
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
        sqlx::query("INSERT INTO supplier_return_lines (id, supplier_return_id, inventory_item_id, purchase_order_line_id, purchase_receipt_line_id, sku_snapshot, name_snapshot, returned_quantity, unit_cost_minor) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)")
            .bind("00000000-0000-4000-8000-000000000705")
            .bind("00000000-0000-4000-8000-000000000704")
            .bind("00000000-0000-4000-8000-000000000702")
            .bind("00000000-0000-4000-8000-000000000708")
            .bind("00000000-0000-4000-8000-00000000070a")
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

#[test]
fn phase_six_journal_requires_balanced_entries_and_locks_posted_history() {
    run(async {
        let pool = migrated_pool().await;
        let user = "00000000-0000-4000-8000-000000000901";
        sqlx::query("INSERT INTO users(id,username,username_normalized,display_name,password_hash) VALUES(?,?,?,?,?)")
            .bind(user).bind("finance.test").bind("finance.test").bind("Finance Test").bind("$argon2id$test-phc-placeholder")
            .execute(&pool).await.unwrap();

        let unbalanced = "00000000-0000-4000-8000-000000000902";
        sqlx::query("INSERT INTO journal_entries(id,entry_number,source_type,source_id,description) VALUES(?,?,?,?,?)")
            .bind(unbalanced).bind("J-TEST-UNBALANCED").bind("test").bind("00000000-0000-4000-8000-000000000903").bind("Unbalanced test")
            .execute(&pool).await.unwrap();
        sqlx::query("INSERT INTO journal_lines(id,journal_entry_id,account_id,debit_minor,credit_minor) VALUES(?,?,?,?,?)")
            .bind("00000000-0000-4000-8000-000000000904").bind(unbalanced).bind("20000000-0000-4000-8000-000000000001").bind(100_i64).bind(0_i64)
            .execute(&pool).await.unwrap();
        sqlx::query("INSERT INTO journal_lines(id,journal_entry_id,account_id,debit_minor,credit_minor) VALUES(?,?,?,?,?)")
            .bind("00000000-0000-4000-8000-000000000905").bind(unbalanced).bind("20000000-0000-4000-8000-000000000008").bind(0_i64).bind(90_i64)
            .execute(&pool).await.unwrap();
        let rejected = sqlx::query("UPDATE journal_entries SET status='posted',posted_by_user_id=?,posted_at_utc=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id=?")
            .bind(user).bind(unbalanced).execute(&pool).await;
        assert!(rejected.is_err(), "unbalanced journals must never post");

        let balanced = "00000000-0000-4000-8000-000000000906";
        sqlx::query("INSERT INTO journal_entries(id,entry_number,source_type,source_id,description) VALUES(?,?,?,?,?)")
            .bind(balanced).bind("J-TEST-BALANCED").bind("test").bind("00000000-0000-4000-8000-000000000907").bind("Balanced test")
            .execute(&pool).await.unwrap();
        sqlx::query("INSERT INTO journal_lines(id,journal_entry_id,account_id,debit_minor,credit_minor) VALUES(?,?,?,?,?)")
            .bind("00000000-0000-4000-8000-000000000908").bind(balanced).bind("20000000-0000-4000-8000-000000000001").bind(125_i64).bind(0_i64)
            .execute(&pool).await.unwrap();
        sqlx::query("INSERT INTO journal_lines(id,journal_entry_id,account_id,debit_minor,credit_minor) VALUES(?,?,?,?,?)")
            .bind("00000000-0000-4000-8000-000000000909").bind(balanced).bind("20000000-0000-4000-8000-000000000008").bind(0_i64).bind(125_i64)
            .execute(&pool).await.unwrap();
        sqlx::query("UPDATE journal_entries SET status='posted',posted_by_user_id=?,posted_at_utc=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id=?")
            .bind(user).bind(balanced).execute(&pool).await.unwrap();
        let edit = sqlx::query("UPDATE journal_lines SET debit_minor=124 WHERE id='00000000-0000-4000-8000-000000000908'")
            .execute(&pool).await;
        assert!(edit.is_err(), "posted journal lines must be immutable");
        pool.close().await;
    });
}

#[test]
fn phase_six_payment_allocations_cannot_overpay_invoice() {
    run(async {
        let pool = migrated_pool().await;
        let user = "00000000-0000-4000-8000-000000000911";
        sqlx::query("INSERT INTO users(id,username,username_normalized,display_name,password_hash) VALUES(?,?,?,?,?)")
            .bind(user).bind("finance.test2").bind("finance.test2").bind("Finance Test 2").bind("$argon2id$test-phc-placeholder")
            .execute(&pool).await.unwrap();
        let sale = "00000000-0000-4000-8000-000000000912";
        let invoice = "00000000-0000-4000-8000-000000000913";
        sqlx::query("INSERT INTO sales(id,operation_uuid,sale_number,currency_code,fx_rate_micros,subtotal_minor,discount_minor,total_minor,base_total_minor,created_by_user_id) VALUES(?,?,?,'DZD',1000000,100,0,100,100,?)")
            .bind(sale).bind("phase6-operation-0001").bind("SALE-TEST-1").bind(user).execute(&pool).await.unwrap();
        sqlx::query("INSERT INTO invoices(id,invoice_number,sale_id,currency_code,fx_rate_micros,subtotal_minor,discount_minor,total_minor,base_total_minor,issued_by_user_id) VALUES(?,?,?,'DZD',1000000,100,0,100,100,?)")
            .bind(invoice).bind("INV-TEST-1").bind(sale).bind(user).execute(&pool).await.unwrap();
        sqlx::query("UPDATE invoices SET status='issued' WHERE id=?")
            .bind(invoice)
            .execute(&pool)
            .await
            .unwrap();

        let payment1 = "00000000-0000-4000-8000-000000000914";
        sqlx::query("INSERT INTO payments(id,operation_uuid,payment_number,currency_code,fx_rate_micros,amount_minor,base_amount_minor,method,created_by_user_id) VALUES(?,?,?,'DZD',1000000,80,80,'other',?)")
            .bind(payment1).bind("phase6-payment-0001").bind("PAY-TEST-1").bind(user).execute(&pool).await.unwrap();
        sqlx::query("INSERT INTO payment_allocations(id,payment_id,invoice_id,amount_base_minor) VALUES(?,?,?,80)")
            .bind("00000000-0000-4000-8000-000000000915").bind(payment1).bind(invoice).execute(&pool).await.unwrap();

        let payment2 = "00000000-0000-4000-8000-000000000916";
        sqlx::query("INSERT INTO payments(id,operation_uuid,payment_number,currency_code,fx_rate_micros,amount_minor,base_amount_minor,method,created_by_user_id) VALUES(?,?,?,'DZD',1000000,30,30,'other',?)")
            .bind(payment2).bind("phase6-payment-0002").bind("PAY-TEST-2").bind(user).execute(&pool).await.unwrap();
        let overpayment = sqlx::query("INSERT INTO payment_allocations(id,payment_id,invoice_id,amount_base_minor) VALUES(?,?,?,30)")
            .bind("00000000-0000-4000-8000-000000000917").bind(payment2).bind(invoice).execute(&pool).await;
        assert!(
            overpayment.is_err(),
            "invoice allocations must never exceed the remaining invoice balance"
        );
        pool.close().await;
    });
}

#[test]
fn phase_six_bank_reconciliation_matches_statement_and_locks_cleared_transactions() {
    run(async {
        let pool = migrated_pool().await;
        let user = "00000000-0000-4000-8000-000000000921";
        sqlx::query(
            "INSERT INTO users(id,username,username_normalized,display_name,password_hash) VALUES(?,?,?,?,?)",
        )
        .bind(user)
        .bind("bank.recon.test")
        .bind("bank.recon.test")
        .bind("Bank Recon Test")
        .bind("$argon2id$test-phc-placeholder")
        .execute(&pool)
        .await
        .unwrap();

        let incoming = "00000000-0000-4000-8000-000000000922";
        let outgoing = "00000000-0000-4000-8000-000000000923";
        sqlx::query("INSERT INTO bank_transactions(id,transaction_number,direction,amount_minor,description,created_by_user_id,created_at_utc) VALUES(?,?,'in',150,'Incoming bank transfer',?,'2026-12-24T10:00:00.000Z')")
            .bind(incoming)
            .bind("BT-RECON-IN")
            .bind(user)
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("INSERT INTO bank_transactions(id,transaction_number,direction,amount_minor,description,created_by_user_id,created_at_utc) VALUES(?,?,'out',50,'Outgoing bank transfer',?,'2026-12-24T11:00:00.000Z')")
            .bind(outgoing)
            .bind("BT-RECON-OUT")
            .bind(user)
            .execute(&pool)
            .await
            .unwrap();
        let immutable_bank_transaction =
            sqlx::query("UPDATE bank_transactions SET amount_minor=151 WHERE id=?")
                .bind(incoming)
                .execute(&pool)
                .await;
        assert!(
            immutable_bank_transaction.is_err(),
            "bank book transactions must be immutable"
        );

        let reconciliation = "00000000-0000-4000-8000-000000000924";
        sqlx::query("INSERT INTO bank_reconciliations(id,reconciliation_number,period_start_utc,period_end_utc,statement_opening_minor,statement_closing_minor,statement_movement_minor,book_movement_minor,created_by_user_id) VALUES(?,'BR-TEST-1','2026-12-24T00:00:00.000Z','2026-12-25T00:00:00.000Z',1000,1100,100,100,?)")
            .bind(reconciliation)
            .bind(user)
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("INSERT INTO bank_reconciliation_items(id,reconciliation_id,bank_transaction_id,transaction_number_snapshot,direction,amount_minor) VALUES(?,?,?,'BT-RECON-IN','in',150)")
            .bind("00000000-0000-4000-8000-000000000925")
            .bind(reconciliation)
            .bind(incoming)
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("INSERT INTO bank_reconciliation_items(id,reconciliation_id,bank_transaction_id,transaction_number_snapshot,direction,amount_minor) VALUES(?,?,?,'BT-RECON-OUT','out',50)")
            .bind("00000000-0000-4000-8000-000000000926")
            .bind(reconciliation)
            .bind(outgoing)
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("UPDATE bank_reconciliations SET status='posted' WHERE id=?")
            .bind(reconciliation)
            .execute(&pool)
            .await
            .unwrap();

        let immutable =
            sqlx::query("DELETE FROM bank_reconciliation_items WHERE bank_transaction_id=?")
                .bind(incoming)
                .execute(&pool)
                .await;
        assert!(
            immutable.is_err(),
            "cleared bank statement items must be immutable"
        );
        let duplicate = sqlx::query("INSERT INTO bank_reconciliation_items(id,reconciliation_id,bank_transaction_id,transaction_number_snapshot,direction,amount_minor) VALUES('00000000-0000-4000-8000-000000000927',? ,?,'BT-RECON-IN','in',150)")
            .bind(reconciliation)
            .bind(incoming)
            .execute(&pool)
            .await;
        assert!(
            duplicate.is_err(),
            "a bank transaction must not be reconciled twice"
        );

        let third = "00000000-0000-4000-8000-000000000928";
        sqlx::query("INSERT INTO bank_transactions(id,transaction_number,direction,amount_minor,description,created_by_user_id,created_at_utc) VALUES(?,'BT-RECON-THIRD','in',70,'Third bank transfer',?,'2026-12-24T12:00:00.000Z')")
            .bind(third)
            .bind(user)
            .execute(&pool)
            .await
            .unwrap();
        let second_reconciliation = "00000000-0000-4000-8000-000000000929";
        sqlx::query("INSERT INTO bank_reconciliations(id,reconciliation_number,period_start_utc,period_end_utc,statement_opening_minor,statement_closing_minor,statement_movement_minor,book_movement_minor,created_by_user_id) VALUES(?,'BR-TEST-2','2026-12-24T00:00:00.000Z','2026-12-25T00:00:00.000Z',1000,1070,70,70,?)")
            .bind(second_reconciliation)
            .bind(user)
            .execute(&pool)
            .await
            .unwrap();
        let mismatched_snapshot = sqlx::query("INSERT INTO bank_reconciliation_items(id,reconciliation_id,bank_transaction_id,transaction_number_snapshot,direction,amount_minor) VALUES('00000000-0000-4000-8000-000000000930',? ,?,'BT-RECON-THIRD','in',69)")
            .bind(second_reconciliation)
            .bind(third)
            .execute(&pool)
            .await;
        assert!(
            mismatched_snapshot.is_err(),
            "reconciliation item snapshots must match the immutable bank transaction"
        );
        pool.close().await;
    });
}

#[test]
fn supplier_credit_note_lines_must_belong_to_the_exact_source_bill() {
    run(async {
        let pool = migrated_pool().await;
        let user_id = "00000000-0000-4000-8000-000000000901";
        let supplier_id = "00000000-0000-4000-8000-000000000902";
        let item_id = "00000000-0000-4000-8000-000000000903";
        let bill_a = "00000000-0000-4000-8000-000000000904";
        let bill_b = "00000000-0000-4000-8000-000000000905";
        let line_a = "00000000-0000-4000-8000-000000000906";
        let line_b = "00000000-0000-4000-8000-000000000907";
        let note_id = "00000000-0000-4000-8000-000000000908";

        sqlx::query("INSERT INTO users(id,username,username_normalized,display_name,password_hash) VALUES(?,?,?,?,?)")
            .bind(user_id).bind("migration-test").bind("migration-test")
            .bind("Migration Test").bind("$argon2id$test-hash")
            .execute(&pool).await.unwrap();
        sqlx::query("INSERT INTO suppliers(id,supplier_code,name) VALUES(?,?,?)")
            .bind(supplier_id)
            .bind("SUP-CN-TEST")
            .bind("Credit Note Test Supplier")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("INSERT INTO inventory_items(id,sku,name,category,cost_minor,sale_price_minor) VALUES(?,?,?,?,?,?)")
            .bind(item_id).bind("CN-ITEM").bind("Credit Note Item").bind("spares")
            .bind(500_i64).bind(750_i64).execute(&pool).await.unwrap();

        for (bill_id, bill_number) in [(bill_a, "CN-BILL-A"), (bill_b, "CN-BILL-B")] {
            sqlx::query("INSERT INTO supplier_bills(id,bill_number,supplier_id,currency_code,fx_rate_micros,total_minor,base_total_minor,created_by_user_id) VALUES(?,?,?,'DZD',1000000,1000,1000,?)")
                .bind(bill_id).bind(bill_number).bind(supplier_id).bind(user_id)
                .execute(&pool).await.unwrap();
        }
        for (line_id, bill_id) in [(line_a, bill_a), (line_b, bill_b)] {
            sqlx::query("INSERT INTO supplier_bill_lines(id,bill_id,description,amount_minor,inventory_item_id,invoiced_quantity,unit_cost_minor,base_amount_minor) VALUES(?,?,?,1000,?,1,500,1000)")
                .bind(line_id).bind(bill_id).bind("Test item line").bind(item_id)
                .execute(&pool).await.unwrap();
        }

        sqlx::query("INSERT INTO supplier_credit_notes(id,credit_note_number,supplier_bill_id,supplier_id,currency_code,fx_rate_micros,total_minor,base_total_minor,reason,created_by_user_id) VALUES(?,?,?,?,'DZD',1000000,500,500,'Returned goods',?)")
            .bind(note_id).bind("CN-EXACT-SOURCE").bind(bill_a).bind(supplier_id).bind(user_id)
            .execute(&pool).await.unwrap();

        let cross_bill = sqlx::query("INSERT INTO supplier_credit_note_lines(id,supplier_credit_note_id,supplier_bill_line_id,inventory_item_id,sku_snapshot,name_snapshot,credited_quantity,unit_cost_minor,amount_minor,base_amount_minor) VALUES(?,?,?,?,?,?,1,500,500,500)")
            .bind("00000000-0000-4000-8000-000000000909")
            .bind(note_id).bind(line_b).bind(item_id).bind("CN-ITEM").bind("Credit Note Item")
            .execute(&pool).await;
        assert!(
            cross_bill.is_err(),
            "a credit note must not consume a line from another bill, even for the same supplier"
        );

        let exact_bill = sqlx::query("INSERT INTO supplier_credit_note_lines(id,supplier_credit_note_id,supplier_bill_line_id,inventory_item_id,sku_snapshot,name_snapshot,credited_quantity,unit_cost_minor,amount_minor,base_amount_minor) VALUES(?,?,?,?,?,?,1,500,500,500)")
            .bind("00000000-0000-4000-8000-000000000910")
            .bind(note_id).bind(line_a).bind(item_id).bind("CN-ITEM").bind("Credit Note Item")
            .execute(&pool).await;
        assert!(
            exact_bill.is_ok(),
            "a credit note line from its own source bill should be accepted"
        );

        // Prepare both drafts before either is posted. The second draft may be
        // assembled independently, but posting it after the first must fail.
        let second_note_id = "00000000-0000-4000-8000-000000000911";
        sqlx::query("INSERT INTO supplier_credit_notes(id,credit_note_number,supplier_bill_id,supplier_id,currency_code,fx_rate_micros,total_minor,base_total_minor,reason,created_by_user_id) VALUES(?,?,?,?,'DZD',1000000,500,500,'Quantity over-credit test',?)")
            .bind(second_note_id).bind("CN-OVER-CREDIT").bind(bill_a).bind(supplier_id).bind(user_id)
            .execute(&pool).await.unwrap();
        sqlx::query("INSERT INTO supplier_credit_note_lines(id,supplier_credit_note_id,supplier_bill_line_id,inventory_item_id,sku_snapshot,name_snapshot,credited_quantity,unit_cost_minor,amount_minor,base_amount_minor) VALUES(?,?,?,?,?,?,1,500,500,500)")
            .bind("00000000-0000-4000-8000-000000000912")
            .bind(second_note_id).bind(line_a).bind(item_id).bind("CN-ITEM").bind("Credit Note Item")
            .execute(&pool).await.unwrap();

        sqlx::query("UPDATE supplier_credit_notes SET status='posted',posted_by_user_id=?,posted_at_utc=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id=?")
            .bind(user_id).bind(note_id).execute(&pool).await.unwrap();

        let over_credit_post = sqlx::query("UPDATE supplier_credit_notes SET status='posted',posted_by_user_id=?,posted_at_utc=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id=?")
            .bind(user_id).bind(second_note_id).execute(&pool).await;
        assert!(
            over_credit_post.is_err(),
            "posting must reject cumulative credits above the invoiced quantity and amount"
        );

        pool.close().await;
    });
}

#[test]
fn supplier_bill_line_provenance_requires_exact_posted_receipt_and_available_quantity() {
    run(async {
        let pool = migrated_pool().await;
        let user_id = "00000000-0000-4000-8000-000000000930";
        let supplier_id = "00000000-0000-4000-8000-000000000931";
        let item_id = "00000000-0000-4000-8000-000000000932";
        let order_id = "00000000-0000-4000-8000-000000000933";
        let order_line_id = "00000000-0000-4000-8000-000000000934";
        let receipt_id = "00000000-0000-4000-8000-000000000935";
        let receipt_line_id = "00000000-0000-4000-8000-000000000936";
        let bill_id = "00000000-0000-4000-8000-000000000937";
        let second_bill_id = "00000000-0000-4000-8000-000000000938";

        sqlx::query("INSERT INTO users(id,username,username_normalized,display_name,password_hash) VALUES(?,?,?,?,?)")
            .bind(user_id).bind("bill-provenance-test").bind("bill-provenance-test")
            .bind("Bill Provenance Test").bind("$argon2id$test-hash")
            .execute(&pool).await.unwrap();
        sqlx::query("INSERT INTO suppliers(id,supplier_code,name) VALUES(?,?,?)")
            .bind(supplier_id)
            .bind("SUP-BILL-PROV")
            .bind("Bill Provenance Supplier")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("INSERT INTO inventory_items(id,sku,name,category,cost_minor,sale_price_minor) VALUES(?,?,?,?,?,?)")
            .bind(item_id).bind("BILL-PROV-ITEM").bind("Bill Provenance Item")
            .bind("spares").bind(500_i64).bind(750_i64)
            .execute(&pool).await.unwrap();

        sqlx::query("INSERT INTO purchase_orders(id,po_number,supplier_id,created_by_user_id) VALUES(?,?,?,?)")
            .bind(order_id).bind("PO-BILL-PROV").bind(supplier_id).bind(user_id)
            .execute(&pool).await.unwrap();
        sqlx::query("INSERT INTO purchase_order_lines(id,purchase_order_id,inventory_item_id,sku_snapshot,name_snapshot,unit_cost_minor,ordered_quantity) VALUES(?,?,?,?,?,?,?)")
            .bind(order_line_id).bind(order_id).bind(item_id).bind("BILL-PROV-ITEM")
            .bind("Bill Provenance Item").bind(500_i64).bind(2_i64)
            .execute(&pool).await.unwrap();
        sqlx::query("UPDATE purchase_orders SET status='ordered',ordered_at_utc=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id=?")
            .bind(order_id).execute(&pool).await.unwrap();
        sqlx::query("INSERT INTO purchase_receipts(id,receipt_number,purchase_order_id,created_by_user_id) VALUES(?,?,?,?)")
            .bind(receipt_id).bind("RCPT-BILL-PROV").bind(order_id).bind(user_id)
            .execute(&pool).await.unwrap();
        sqlx::query("INSERT INTO purchase_receipt_lines(id,receipt_id,purchase_order_line_id,received_quantity,unit_cost_minor) VALUES(?,?,?,?,?)")
            .bind(receipt_line_id).bind(receipt_id).bind(order_line_id).bind(2_i64).bind(500_i64)
            .execute(&pool).await.unwrap();
        sqlx::query("UPDATE purchase_receipts SET status='posted',received_at_utc=strftime('%Y-%m-%dT%H:%M:%fZ','now'),posted_by_user_id=? WHERE id=?")
            .bind(user_id).bind(receipt_id).execute(&pool).await.unwrap();
        sqlx::query("UPDATE purchase_order_lines SET received_quantity=2 WHERE id=?")
            .bind(order_line_id)
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("UPDATE purchase_orders SET status='partially_received' WHERE id=?")
            .bind(order_id)
            .execute(&pool)
            .await
            .unwrap();

        for (id, number, total) in [
            (bill_id, "BILL-PROV-A", 1_000_i64),
            (second_bill_id, "BILL-PROV-B", 500_i64),
        ] {
            sqlx::query("INSERT INTO supplier_bills(id,bill_number,supplier_id,purchase_order_id,currency_code,fx_rate_micros,total_minor,base_total_minor,created_by_user_id) VALUES(?,?,?,?,'DZD',1000000,?,?,?)")
                .bind(id).bind(number).bind(supplier_id).bind(order_id).bind(total).bind(total).bind(user_id)
                .execute(&pool).await.unwrap();
        }

        let incomplete = sqlx::query("INSERT INTO supplier_bill_lines(id,bill_id,description,amount_minor,purchase_order_line_id) VALUES(?,?,?,500,?)")
            .bind("00000000-0000-4000-8000-000000000939")
            .bind(bill_id).bind("Incomplete provenance").bind(order_line_id)
            .execute(&pool).await;
        assert!(incomplete.is_err(), "partial provenance must be rejected");

        let valid = sqlx::query("INSERT INTO supplier_bill_lines(id,bill_id,description,amount_minor,purchase_order_line_id,purchase_receipt_line_id,inventory_item_id,invoiced_quantity,unit_cost_minor,base_amount_minor) VALUES(?,?,?,?,?,?,?,?,?,?)")
            .bind("00000000-0000-4000-8000-000000000940")
            .bind(bill_id).bind("Received goods").bind(1_000_i64)
            .bind(order_line_id).bind(receipt_line_id).bind(item_id)
            .bind(2_i64).bind(500_i64).bind(1_000_i64)
            .execute(&pool).await;
        assert!(
            valid.is_ok(),
            "complete provenance matching the posted receipt should be accepted"
        );

        let duplicate_quantity = sqlx::query("INSERT INTO supplier_bill_lines(id,bill_id,description,amount_minor,purchase_order_line_id,purchase_receipt_line_id,inventory_item_id,invoiced_quantity,unit_cost_minor,base_amount_minor) VALUES(?,?,?,?,?,?,?,?,?,?)")
            .bind("00000000-0000-4000-8000-000000000941")
            .bind(second_bill_id).bind("Already invoiced goods").bind(500_i64)
            .bind(order_line_id).bind(receipt_line_id).bind(item_id)
            .bind(1_i64).bind(500_i64).bind(500_i64)
            .execute(&pool).await;
        assert!(
            duplicate_quantity.is_err(),
            "cumulative invoiced quantity must not exceed the posted receipt quantity"
        );

        pool.close().await;
    });
}
