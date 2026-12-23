use sqlx::{migrate::Migrator, sqlite::{SqliteConnectOptions, SqlitePoolOptions}};

static MIGRATOR: Migrator = sqlx::migrate!("./migrations");

fn run<F>(future: F)
where
    F: std::future::Future<Output = ()> + Send + 'static,
{
    tokio::runtime::Builder::new_multi_thread()
        .build()
        .expect("test runtime should initialize")
        .block_on(future);
}

async fn migrated_memory_pool() -> sqlx::SqlitePool {
    let options = SqliteConnectOptions::new()
        .filename(":memory:")
        .create_if_missing(true)
        .foreign_keys(true);
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(options)
        .await
        .expect("in-memory SQLite pool should initialize with foreign keys enabled");

    MIGRATOR
        .run(&pool)
        .await
        .expect("all bundled migrations should apply to the isolated in-memory database");

    pool
}

#[test]
fn migrations_apply_and_seed_roles_permissions_and_mvp_schema() {
    run(async {
        let pool = migrated_memory_pool().await;

        let schema_version: i64 =
            sqlx::query_scalar("SELECT schema_version FROM app_info WHERE id = 1")
                .fetch_one(&pool)
                .await
                .unwrap();
        let role_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM roles")
            .fetch_one(&pool)
            .await
            .unwrap();
        let permission_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM permissions")
            .fetch_one(&pool)
            .await
            .unwrap();
        let administrator_permission_count: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM role_permissions WHERE role_id = '00000000-0000-4000-8000-000000000001'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();

        assert_eq!(schema_version, 3);
        assert_eq!(role_count, 7);
        assert_eq!(permission_count, 25);
        assert_eq!(administrator_permission_count, permission_count);

        for table in [
            "customers",
            "devices",
            "repair_jobs",
            "repair_job_events",
            "inventory_categories",
            "inventory_items",
            "stock_movements",
        ] {
            let exists: i64 = sqlx::query_scalar(
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?",
            )
            .bind(table)
            .fetch_one(&pool)
            .await
            .unwrap();
            assert_eq!(exists, 1, "MVP table {table} must exist");
        }

        pool.close().await;
    });
}

#[test]
fn normalized_username_is_unique() {
    run(async {
        let pool = migrated_memory_pool().await;

        sqlx::query(
            "INSERT INTO users (id, username, username_normalized, display_name, password_hash) VALUES (?, ?, ?, ?, ?)",
        )
        .bind("00000000-0000-4000-8000-000000000101")
        .bind("Repair.Admin")
        .bind("repair.admin")
        .bind("Repair Admin")
        .bind("$argon2id$test-phc-placeholder")
        .execute(&pool)
        .await
        .unwrap();

        let duplicate = sqlx::query(
            "INSERT INTO users (id, username, username_normalized, display_name, password_hash) VALUES (?, ?, ?, ?, ?)",
        )
        .bind("00000000-0000-4000-8000-000000000102")
        .bind("repair.admin")
        .bind("repair.admin")
        .bind("Duplicate")
        .bind("$argon2id$test-phc-placeholder")
        .execute(&pool)
        .await;

        assert!(duplicate.is_err(), "normalized username must be unique");
        pool.close().await;
    });
}

#[test]
fn super_admin_cannot_be_deleted_or_demoted_and_last_active_one_cannot_be_disabled() {
    run(async {
        let pool = migrated_memory_pool().await;

        let inactive_super_admin = sqlx::query(
            "INSERT INTO users (id, username, username_normalized, display_name, password_hash, is_active, is_super_admin) VALUES (?, ?, ?, ?, ?, 0, 1)",
        )
        .bind("00000000-0000-4000-8000-000000000200")
        .bind("inactive.root")
        .bind("inactive.root")
        .bind("Inactive Root")
        .bind("$argon2id$test-phc-placeholder")
        .execute(&pool)
        .await;
        assert!(
            inactive_super_admin.is_err(),
            "Super Admin identity must be active and not archived"
        );

        sqlx::query(
            "INSERT INTO users (id, username, username_normalized, display_name, password_hash, is_super_admin) VALUES (?, ?, ?, ?, ?, 1)",
        )
        .bind("00000000-0000-4000-8000-000000000201")
        .bind("root.admin")
        .bind("root.admin")
        .bind("Root Admin")
        .bind("$argon2id$test-phc-placeholder")
        .execute(&pool)
        .await
        .unwrap();

        let second_super_admin = sqlx::query(
            "INSERT INTO users (id, username, username_normalized, display_name, password_hash, is_super_admin) VALUES (?, ?, ?, ?, ?, 1)",
        )
        .bind("00000000-0000-4000-8000-000000000202")
        .bind("root.backup")
        .bind("root.backup")
        .bind("Second Root")
        .bind("$argon2id$test-phc-placeholder")
        .execute(&pool)
        .await;
        assert!(
            second_super_admin.is_err(),
            "V1.0 must have only one Super Admin identity"
        );

        let demotion = sqlx::query(
            "UPDATE users SET is_super_admin = 0 WHERE id = '00000000-0000-4000-8000-000000000201'",
        )
        .execute(&pool)
        .await;
        assert!(demotion.is_err(), "Super Admin must not be demoted");

        let deletion = sqlx::query(
            "DELETE FROM users WHERE id = '00000000-0000-4000-8000-000000000201'",
        )
        .execute(&pool)
        .await;
        assert!(deletion.is_err(), "Super Admin must not be deleted");

        let deactivation = sqlx::query(
            "UPDATE users SET is_active = 0 WHERE id = '00000000-0000-4000-8000-000000000201'",
        )
        .execute(&pool)
        .await;
        assert!(
            deactivation.is_err(),
            "the last active Super Admin must not be disabled"
        );

        pool.close().await;
    });
}

#[test]
fn audit_events_are_append_only() {
    run(async {
        let pool = migrated_memory_pool().await;

        sqlx::query(
            "INSERT INTO audit_events (id, action_code, result, details_json) VALUES (?, ?, ?, ?)",
        )
        .bind("00000000-0000-4000-8000-000000000301")
        .bind("auth.login.denied")
        .bind("denied")
        .bind(r#"{"reason":"invalid_credentials"}"#)
        .execute(&pool)
        .await
        .unwrap();

        let update = sqlx::query(
            "UPDATE audit_events SET result = 'success' WHERE id = '00000000-0000-4000-8000-000000000301'",
        )
        .execute(&pool)
        .await;
        assert!(update.is_err(), "audit events must not be mutable");

        let delete = sqlx::query(
            "DELETE FROM audit_events WHERE id = '00000000-0000-4000-8000-000000000301'",
        )
        .execute(&pool)
        .await;
        assert!(delete.is_err(), "audit events must not be deletable");

        pool.close().await;
    });
}

#[test]
fn repair_jobs_require_a_device_owned_by_the_selected_customer() {
    run(async {
        let pool = migrated_memory_pool().await;
        let customer_id = "00000000-0000-4000-8000-000000000401";
        let other_customer_id = "00000000-0000-4000-8000-000000000402";
        let device_id = "00000000-0000-4000-8000-000000000403";

        for (id, name) in [(customer_id, "Customer One"), (other_customer_id, "Customer Two")] {
            sqlx::query("INSERT INTO customers (id, full_name) VALUES (?, ?)")
                .bind(id)
                .bind(name)
                .execute(&pool)
                .await
                .unwrap();
        }

        sqlx::query(
            "INSERT INTO devices (id, customer_id, device_type, brand, model, imei) VALUES (?, ?, 'phone', 'TestBrand', 'Model A', ?)",
        )
        .bind(device_id)
        .bind(customer_id)
        .bind("123456789012345")
        .execute(&pool)
        .await
        .unwrap();

        sqlx::query(
            "INSERT INTO repair_jobs (id, job_number, customer_id, device_id, title, problem_description) VALUES (?, 1, ?, ?, ?, ?)",
        )
        .bind("00000000-0000-4000-8000-000000000404")
        .bind(customer_id)
        .bind(device_id)
        .bind("Screen replacement")
        .bind("The display is cracked")
        .execute(&pool)
        .await
        .unwrap();

        let mismatched_job = sqlx::query(
            "INSERT INTO repair_jobs (id, job_number, customer_id, device_id, title, problem_description) VALUES (?, 2, ?, ?, ?, ?)",
        )
        .bind("00000000-0000-4000-8000-000000000405")
        .bind(other_customer_id)
        .bind(device_id)
        .bind("Invalid association")
        .bind("This device belongs to another customer")
        .execute(&pool)
        .await;
        assert!(mismatched_job.is_err(), "repair job must match the device owner");

        let invalid_imei = sqlx::query(
            "INSERT INTO devices (id, customer_id, device_type, brand, model, imei) VALUES (?, ?, 'phone', 'TestBrand', 'Model B', 'not-an-imei')",
        )
        .bind("00000000-0000-4000-8000-000000000406")
        .bind(customer_id)
        .execute(&pool)
        .await;
        assert!(invalid_imei.is_err(), "IMEI must contain exactly 15 digits");

        pool.close().await;
    });
}

#[test]
fn stock_movement_ledger_updates_balance_and_rejects_negative_stock() {
    run(async {
        let pool = migrated_memory_pool().await;
        let item_id = "00000000-0000-4000-8000-000000000501";

        sqlx::query("INSERT INTO inventory_items (id, sku, name) VALUES (?, ?, ?)")
            .bind(item_id)
            .bind("CASE-001")
            .bind("Protective case")
            .execute(&pool)
            .await
            .unwrap();

        sqlx::query(
            "INSERT INTO stock_movements (id, inventory_item_id, movement_type, quantity_delta, balance_after) VALUES (?, ?, 'opening_balance', 10, 10)",
        )
        .bind("00000000-0000-4000-8000-000000000502")
        .bind(item_id)
        .execute(&pool)
        .await
        .unwrap();

        sqlx::query(
            "INSERT INTO stock_movements (id, inventory_item_id, movement_type, quantity_delta, balance_after) VALUES (?, ?, 'adjustment_out', -3, 7)",
        )
        .bind("00000000-0000-4000-8000-000000000503")
        .bind(item_id)
        .execute(&pool)
        .await
        .unwrap();

        let balance: i64 = sqlx::query_scalar(
            "SELECT quantity_on_hand FROM inventory_items WHERE id = ?",
        )
        .bind(item_id)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(balance, 7);

        let oversell = sqlx::query(
            "INSERT INTO stock_movements (id, inventory_item_id, movement_type, quantity_delta, balance_after) VALUES (?, ?, 'sale', -8, 2)",
        )
        .bind("00000000-0000-4000-8000-000000000504")
        .bind(item_id)
        .execute(&pool)
        .await;
        assert!(oversell.is_err(), "stock ledger must reject negative on-hand quantity");

        let balance_after_rejection: i64 = sqlx::query_scalar(
            "SELECT quantity_on_hand FROM inventory_items WHERE id = ?",
        )
        .bind(item_id)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(balance_after_rejection, 7);

        let ledger_update = sqlx::query(
            "UPDATE stock_movements SET quantity_delta = 1 WHERE id = '00000000-0000-4000-8000-000000000502'",
        )
        .execute(&pool)
        .await;
        assert!(ledger_update.is_err(), "stock movement history must be immutable");

        pool.close().await;
    });
}
