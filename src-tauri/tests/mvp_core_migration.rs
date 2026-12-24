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
        assert_eq!(schema_version, 3);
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
