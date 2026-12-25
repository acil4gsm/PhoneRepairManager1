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

async fn migrated_memory_pool() -> sqlx::SqlitePool {
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .expect("in-memory SQLite pool should initialize");

    MIGRATOR
        .run(&pool)
        .await
        .expect("all bundled migrations should apply to the isolated in-memory database");

    pool
}

#[test]
fn migration_applies_and_seeds_default_roles_and_permissions() {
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

        assert_eq!(schema_version, 17);
        assert_eq!(role_count, 7);
        assert_eq!(permission_count, 30);
        assert_eq!(administrator_permission_count, permission_count);

        pool.close().await;
    });
}

#[test]
fn every_seeded_role_has_the_exact_approved_permission_set() {
    run(async {
        use std::collections::BTreeSet;

        let pool = migrated_memory_pool().await;
        let expected: [(&str, &[&str]); 7] = [
            (
                "administrator",
                &[
                    "users.read",
                    "users.manage",
                    "roles.manage",
                    "customers.read",
                    "customers.write",
                    "devices.read",
                    "devices.write",
                    "repairs.read",
                    "repairs.manage",
                    "inventory.read",
                    "inventory.manage",
                    "purchasing.read",
                    "purchasing.manage",
                    "sales.read",
                    "sales.create",
                    "sales.return",
                    "payments.read",
                    "payments.manage",
                    "cash.manage",
                    "documents.issue",
                    "reports.read",
                    "audit.read",
                    "settings.manage",
                    "backup.manage",
                    "lan.manage",
                    "expenses.manage",
                    "supplier_payables.read",
                    "supplier_payables.manage",
                    "fx.manage",
                    "cash.read",
                ],
            ),
            (
                "manager",
                &[
                    "users.read",
                    "customers.read",
                    "customers.write",
                    "devices.read",
                    "devices.write",
                    "repairs.read",
                    "repairs.manage",
                    "inventory.read",
                    "inventory.manage",
                    "purchasing.read",
                    "purchasing.manage",
                    "sales.read",
                    "sales.create",
                    "sales.return",
                    "payments.read",
                    "payments.manage",
                    "cash.manage",
                    "documents.issue",
                    "reports.read",
                    "audit.read",
                    "backup.manage",
                    "expenses.manage",
                    "supplier_payables.read",
                    "supplier_payables.manage",
                    "cash.read",
                    "fx.manage",
                ],
            ),
            (
                "technician",
                &[
                    "customers.read",
                    "devices.read",
                    "devices.write",
                    "repairs.read",
                    "repairs.manage",
                    "inventory.read",
                ],
            ),
            (
                "salesperson",
                &[
                    "customers.read",
                    "customers.write",
                    "devices.read",
                    "devices.write",
                    "inventory.read",
                    "sales.read",
                    "sales.create",
                    "documents.issue",
                    "reports.read",
                ],
            ),
            (
                "cashier",
                &[
                    "customers.read",
                    "sales.read",
                    "sales.create",
                    "sales.return",
                    "payments.read",
                    "payments.manage",
                    "cash.manage",
                    "documents.issue",
                    "reports.read",
                    "cash.read",
                    "inventory.read",
                ],
            ),
            (
                "inventory_clerk",
                &[
                    "inventory.read",
                    "inventory.manage",
                    "purchasing.read",
                    "purchasing.manage",
                    "reports.read",
                ],
            ),
            (
                "viewer",
                &[
                    "customers.read",
                    "devices.read",
                    "repairs.read",
                    "inventory.read",
                    "purchasing.read",
                    "sales.read",
                    "payments.read",
                    "reports.read",
                    "supplier_payables.read",
                    "cash.read",
                ],
            ),
        ];

        for (role, expected_permissions) in expected {
            let actual: Vec<String> = sqlx::query_scalar(
                "SELECT p.code FROM permissions p
                 JOIN role_permissions rp ON rp.permission_id = p.id
                 JOIN roles r ON r.id = rp.role_id
                 WHERE r.code = ? ORDER BY p.code",
            )
            .bind(role)
            .fetch_all(&pool)
            .await
            .unwrap();
            let actual: BTreeSet<_> = actual.into_iter().collect();
            let expected: BTreeSet<_> = expected_permissions
                .iter()
                .map(|permission| (*permission).to_owned())
                .collect();
            assert_eq!(
                actual, expected,
                "permission grants changed for role {role}"
            );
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

        let deletion =
            sqlx::query("DELETE FROM users WHERE id = '00000000-0000-4000-8000-000000000201'")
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
fn login_attempts_are_append_only_and_session_revocation_is_terminal() {
    run(async {
        let pool = migrated_memory_pool().await;

        sqlx::query(
            "INSERT INTO users (id, username, username_normalized, display_name, password_hash) VALUES (?, ?, ?, ?, ?)",
        )
        .bind("00000000-0000-4000-8000-000000000601")
        .bind("shop.user")
        .bind("shop.user")
        .bind("Shop User")
        .bind("$argon2id$test-phc-placeholder")
        .execute(&pool)
        .await
        .unwrap();

        sqlx::query(
            "INSERT INTO login_attempts (id, username_normalized, succeeded, failure_code) VALUES (?, ?, 0, ?)",
        )
        .bind("00000000-0000-4000-8000-000000000602")
        .bind("shop.user")
        .bind("invalid_credentials")
        .execute(&pool)
        .await
        .unwrap();

        let attempt_update = sqlx::query(
            "UPDATE login_attempts SET succeeded = 1, failure_code = NULL WHERE id = '00000000-0000-4000-8000-000000000602'",
        )
        .execute(&pool)
        .await;
        assert!(
            attempt_update.is_err(),
            "login evidence must not be mutable"
        );

        let attempt_delete = sqlx::query(
            "DELETE FROM login_attempts WHERE id = '00000000-0000-4000-8000-000000000602'",
        )
        .execute(&pool)
        .await;
        assert!(
            attempt_delete.is_err(),
            "login evidence must not be deletable"
        );

        sqlx::query(
            "INSERT INTO sessions (id, user_id, token_hash, expires_at_utc) VALUES (?, ?, ?, '2099-01-01T00:00:00.000Z')",
        )
        .bind("00000000-0000-4000-8000-000000000603")
        .bind("00000000-0000-4000-8000-000000000601")
        .bind("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")
        .execute(&pool)
        .await
        .unwrap();

        let token_change = sqlx::query(
            "UPDATE sessions SET token_hash = ? WHERE id = '00000000-0000-4000-8000-000000000603'",
        )
        .bind("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb")
        .execute(&pool)
        .await;
        assert!(
            token_change.is_err(),
            "session token digest must be immutable"
        );

        sqlx::query(
            "UPDATE sessions SET revoked_at_utc = '2026-12-23T00:00:00.000Z', revocation_reason = 'user_logout' WHERE id = '00000000-0000-4000-8000-000000000603'",
        )
        .execute(&pool)
        .await
        .unwrap();

        let un_revoke = sqlx::query(
            "UPDATE sessions SET revoked_at_utc = NULL, revocation_reason = NULL WHERE id = '00000000-0000-4000-8000-000000000603'",
        )
        .execute(&pool)
        .await;
        assert!(
            un_revoke.is_err(),
            "a revoked session must never become active again"
        );

        pool.close().await;
    });
}
