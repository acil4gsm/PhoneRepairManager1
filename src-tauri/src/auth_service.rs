//! Database-backed authentication workflows for the standalone MVP.
//!
//! The browser receives an opaque bearer token once; SQLite stores only its
//! SHA-256 digest. Every database call is made by a Tauri command while holding
//! the database lifecycle permit.

use std::sync::OnceLock;

use crate::auth::{generate_session_token, hash_password, hash_session_token, verify_password};
use serde::Serialize;
use sqlx::{Connection, Row, SqliteConnection};

const ADMIN_ROLE_ID: &str = "00000000-0000-4000-8000-000000000001";
static DUMMY_PASSWORD_HASH: OnceLock<Option<String>> = OnceLock::new();

#[derive(Debug)]
pub(crate) enum AuthServiceError {
    InvalidInput,
    SetupAlreadyCompleted,
    InvalidCredentials,
    InvalidSession,
    PermissionDenied,
    RandomSourceUnavailable,
    PasswordPolicy,
    PasswordHashFailure,
    Database(sqlx::Error),
}

impl From<sqlx::Error> for AuthServiceError {
    fn from(error: sqlx::Error) -> Self {
        Self::Database(error)
    }
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct AuthUser {
    pub id: String,
    pub username: String,
    pub display_name: String,
    pub is_super_admin: bool,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct AuthenticatedSession {
    /// Returned once at creation. The database stores only its digest.
    pub token: String,
    pub user: AuthUser,
    pub permissions: Vec<String>,
    pub expires_at_utc: String,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct SessionContext {
    pub user: AuthUser,
    pub permissions: Vec<String>,
    pub expires_at_utc: String,
}

pub(crate) async fn setup_required(
    connection: &mut SqliteConnection,
) -> Result<bool, AuthServiceError> {
    let user_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM users")
        .fetch_one(connection)
        .await?;
    Ok(user_count == 0)
}

pub(crate) async fn bootstrap_super_admin(
    connection: &mut SqliteConnection,
    username: &str,
    display_name: &str,
    password: &str,
    client_instance_id: Option<&str>,
) -> Result<AuthenticatedSession, AuthServiceError> {
    let (username, username_normalized, display_name) = validate_identity(username, display_name)?;
    if !(12..=1024).contains(&password.len()) {
        return Err(AuthServiceError::PasswordPolicy);
    }

    let password_hash =
        hash_password(password).map_err(|_| AuthServiceError::PasswordHashFailure)?;
    let user_id = new_id()?;
    let session_id = new_id()?;
    let token = generate_session_token().map_err(|_| AuthServiceError::RandomSourceUnavailable)?;
    let token_hash = hash_session_token(&token).ok_or(AuthServiceError::RandomSourceUnavailable)?;
    let client_instance_id = sanitize_client_id(client_instance_id);

    let mut transaction = connection.begin().await?;
    let user_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM users")
        .fetch_one(&mut *transaction)
        .await?;
    if user_count != 0 {
        transaction.rollback().await?;
        return Err(AuthServiceError::SetupAlreadyCompleted);
    }

    sqlx::query(
        "INSERT INTO users (id, username, username_normalized, display_name, password_hash, is_super_admin) VALUES (?, ?, ?, ?, ?, 1)",
    )
    .bind(&user_id)
    .bind(&username)
    .bind(&username_normalized)
    .bind(&display_name)
    .bind(password_hash)
    .execute(&mut *transaction)
    .await?;

    sqlx::query("INSERT INTO user_roles (user_id, role_id, granted_by) VALUES (?, ?, ?)")
        .bind(&user_id)
        .bind(ADMIN_ROLE_ID)
        .bind(&user_id)
        .execute(&mut *transaction)
        .await?;

    sqlx::query(
        "INSERT INTO sessions (id, user_id, token_hash, client_instance_id, expires_at_utc) VALUES (?, ?, ?, ?, strftime('%Y-%m-%dT%H:%M:%fZ', 'now', '+30 minutes'))",
    )
    .bind(&session_id)
    .bind(&user_id)
    .bind(&token_hash)
    .bind(&client_instance_id)
    .execute(&mut *transaction)
    .await?;

    insert_audit(
        &mut transaction,
        Some(&user_id),
        client_instance_id.as_deref(),
        "auth.super_admin.bootstrap",
        "user",
        Some(&user_id),
        "success",
        None,
    )
    .await?;

    let permissions = fetch_permissions(&mut transaction, &user_id).await?;
    let expires_at_utc: String =
        sqlx::query_scalar("SELECT expires_at_utc FROM sessions WHERE id = ?")
            .bind(&session_id)
            .fetch_one(&mut *transaction)
            .await?;

    transaction.commit().await?;

    Ok(AuthenticatedSession {
        token,
        user: AuthUser {
            id: user_id,
            username,
            display_name,
            is_super_admin: true,
        },
        permissions,
        expires_at_utc,
    })
}

pub(crate) async fn login(
    connection: &mut SqliteConnection,
    username: &str,
    password: &str,
    client_instance_id: Option<&str>,
) -> Result<AuthenticatedSession, AuthServiceError> {
    let normalized = normalize_username(username);
    let audit_username = normalized
        .as_deref()
        .unwrap_or("invalid")
        .chars()
        .take(64)
        .collect::<String>();
    let client_instance_id = sanitize_client_id(client_instance_id);

    let user_row = if let Some(username_normalized) = normalized.as_deref() {
        sqlx::query(
            "SELECT id, username, display_name, password_hash, is_active, is_super_admin, archived_at_utc FROM users WHERE username_normalized = ?",
        )
        .bind(username_normalized)
        .fetch_optional(&mut *connection)
        .await?
    } else {
        None
    };

    let candidate_hash = user_row
        .as_ref()
        .and_then(|row| row.try_get::<String, _>("password_hash").ok());
    let verified = match candidate_hash.as_deref() {
        Some(encoded_hash) => verify_password(password, encoded_hash),
        None => {
            let dummy_hash = DUMMY_PASSWORD_HASH.get_or_init(|| {
                hash_password("dummy-password-used-only-for-timing-equalization").ok()
            });
            if let Some(encoded_hash) = dummy_hash.as_deref() {
                let _ = verify_password(password, encoded_hash);
            }
            false
        }
    };

    let user_is_eligible = user_row.as_ref().is_some_and(|row| {
        row.try_get::<i64, _>("is_active").unwrap_or(0) == 1
            && row
                .try_get::<Option<String>, _>("archived_at_utc")
                .ok()
                .flatten()
                .is_none()
    });
    let authenticated = verified && user_is_eligible;

    let mut transaction = connection.begin().await?;
    let attempt_id = new_id()?;
    sqlx::query(
        "INSERT INTO login_attempts (id, username_normalized, client_instance_id, succeeded, failure_code) VALUES (?, ?, ?, ?, ?)",
    )
    .bind(&attempt_id)
    .bind(&audit_username)
    .bind(&client_instance_id)
    .bind(if authenticated { 1_i64 } else { 0_i64 })
    .bind(if authenticated {
        None::<&str>
    } else {
        Some("invalid_credentials")
    })
    .execute(&mut *transaction)
    .await?;

    if !authenticated {
        insert_audit(
            &mut transaction,
            None,
            client_instance_id.as_deref(),
            "auth.login",
            "session",
            None,
            "denied",
            Some("invalid_credentials"),
        )
        .await?;
        transaction.commit().await?;
        return Err(AuthServiceError::InvalidCredentials);
    }

    let row = user_row.expect("authenticated users must have a user row");
    let user_id: String = row.try_get("id")?;
    let username: String = row.try_get("username")?;
    let display_name: String = row.try_get("display_name")?;
    let is_super_admin: i64 = row.try_get("is_super_admin")?;

    let update = sqlx::query(
        "UPDATE users SET last_login_at_utc = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') WHERE id = ? AND is_active = 1 AND archived_at_utc IS NULL",
    )
    .bind(&user_id)
    .execute(&mut *transaction)
    .await?;
    if update.rows_affected() != 1 {
        insert_audit(
            &mut transaction,
            None,
            client_instance_id.as_deref(),
            "auth.login",
            "session",
            None,
            "denied",
            Some("invalid_credentials"),
        )
        .await?;
        transaction.commit().await?;
        return Err(AuthServiceError::InvalidCredentials);
    }

    let session_id = new_id()?;
    let token = generate_session_token().map_err(|_| AuthServiceError::RandomSourceUnavailable)?;
    let token_hash = hash_session_token(&token).ok_or(AuthServiceError::RandomSourceUnavailable)?;

    sqlx::query(
        "INSERT INTO sessions (id, user_id, token_hash, client_instance_id, expires_at_utc) VALUES (?, ?, ?, ?, strftime('%Y-%m-%dT%H:%M:%fZ', 'now', '+30 minutes'))",
    )
    .bind(&session_id)
    .bind(&user_id)
    .bind(&token_hash)
    .bind(&client_instance_id)
    .execute(&mut *transaction)
    .await?;

    insert_audit(
        &mut transaction,
        Some(&user_id),
        client_instance_id.as_deref(),
        "auth.login",
        "session",
        Some(&session_id),
        "success",
        None,
    )
    .await?;

    let permissions = fetch_permissions(&mut transaction, &user_id).await?;
    let expires_at_utc: String =
        sqlx::query_scalar("SELECT expires_at_utc FROM sessions WHERE id = ?")
            .bind(&session_id)
            .fetch_one(&mut *transaction)
            .await?;

    transaction.commit().await?;

    Ok(AuthenticatedSession {
        token,
        user: AuthUser {
            id: user_id,
            username,
            display_name,
            is_super_admin: is_super_admin == 1,
        },
        permissions,
        expires_at_utc,
    })
}

pub(crate) async fn logout(
    connection: &mut SqliteConnection,
    token: &str,
    client_instance_id: Option<&str>,
) -> Result<(), AuthServiceError> {
    let Some(token_hash) = hash_session_token(token) else {
        return Ok(());
    };
    let client_instance_id = sanitize_client_id(client_instance_id);
    let mut transaction = connection.begin().await?;

    let session = sqlx::query(
        "SELECT id, user_id FROM sessions WHERE token_hash = ? AND revoked_at_utc IS NULL",
    )
    .bind(&token_hash)
    .fetch_optional(&mut *transaction)
    .await?;

    if let Some(row) = session {
        let session_id: String = row.try_get("id")?;
        let user_id: String = row.try_get("user_id")?;
        sqlx::query(
            "UPDATE sessions SET revoked_at_utc = strftime('%Y-%m-%dT%H:%M:%fZ', 'now'), revocation_reason = 'user_logout' WHERE id = ? AND revoked_at_utc IS NULL",
        )
        .bind(&session_id)
        .execute(&mut *transaction)
        .await?;
        insert_audit(
            &mut transaction,
            Some(&user_id),
            client_instance_id.as_deref(),
            "auth.logout",
            "session",
            Some(&session_id),
            "success",
            None,
        )
        .await?;
    }

    transaction.commit().await?;
    Ok(())
}

pub(crate) async fn validate_session(
    connection: &mut SqliteConnection,
    token: &str,
) -> Result<SessionContext, AuthServiceError> {
    let token_hash = hash_session_token(token).ok_or(AuthServiceError::InvalidSession)?;
    let mut transaction = connection.begin().await?;
    let row = sqlx::query(
        "SELECT s.id AS session_id, s.user_id, s.revoked_at_utc, s.expires_at_utc, s.last_activity_at_utc, u.username, u.display_name, u.is_super_admin, u.is_active, u.archived_at_utc FROM sessions s JOIN users u ON u.id = s.user_id WHERE s.token_hash = ?",
    )
    .bind(&token_hash)
    .fetch_optional(&mut *transaction)
    .await?
    .ok_or(AuthServiceError::InvalidSession)?;

    let session_id: String = row.try_get("session_id")?;
    let user_id: String = row.try_get("user_id")?;
    let revoked_at: Option<String> = row.try_get("revoked_at_utc")?;
    let active: i64 = row.try_get("is_active")?;
    let archived_at: Option<String> = row.try_get("archived_at_utc")?;
    let valid: i64 = sqlx::query_scalar(
        "SELECT CASE WHEN ? IS NULL AND ? = 1 AND ? IS NULL AND ? > strftime('%Y-%m-%dT%H:%M:%fZ', 'now') AND ? > strftime('%Y-%m-%dT%H:%M:%fZ', 'now', '-30 minutes') THEN 1 ELSE 0 END",
    )
    .bind(&revoked_at)
    .bind(active)
    .bind(&archived_at)
    .bind(row.try_get::<String, _>("expires_at_utc")?)
    .bind(row.try_get::<String, _>("last_activity_at_utc")?)
    .fetch_one(&mut *transaction)
    .await?;

    if valid != 1 {
        sqlx::query(
            "UPDATE sessions SET revoked_at_utc = COALESCE(revoked_at_utc, strftime('%Y-%m-%dT%H:%M:%fZ', 'now')), revocation_reason = COALESCE(revocation_reason, 'idle_timeout') WHERE id = ? AND revoked_at_utc IS NULL",
        )
        .bind(&session_id)
        .execute(&mut *transaction)
        .await?;
        transaction.commit().await?;
        return Err(AuthServiceError::InvalidSession);
    }

    sqlx::query(
        "UPDATE sessions SET last_activity_at_utc = strftime('%Y-%m-%dT%H:%M:%fZ', 'now'), expires_at_utc = strftime('%Y-%m-%dT%H:%M:%fZ', 'now', '+30 minutes') WHERE id = ? AND revoked_at_utc IS NULL",
    )
    .bind(&session_id)
    .execute(&mut *transaction)
    .await?;

    let username: String = row.try_get("username")?;
    let display_name: String = row.try_get("display_name")?;
    let is_super_admin: i64 = row.try_get("is_super_admin")?;
    let permissions = fetch_permissions(&mut transaction, &user_id).await?;
    let expires_at_utc: String =
        sqlx::query_scalar("SELECT expires_at_utc FROM sessions WHERE id = ?")
            .bind(&session_id)
            .fetch_one(&mut *transaction)
            .await?;

    transaction.commit().await?;

    Ok(SessionContext {
        user: AuthUser {
            id: user_id,
            username,
            display_name,
            is_super_admin: is_super_admin == 1,
        },
        permissions,
        expires_at_utc,
    })
}

/// Validate a bearer session and enforce a named permission in one shared policy path.
/// Super Admin bypass is explicit and limited to the protected account flag.
pub(crate) async fn require_permission(
    connection: &mut SqliteConnection,
    token: &str,
    permission: &str,
) -> Result<SessionContext, AuthServiceError> {
    let session = validate_session(connection, token).await?;
    if session.user.is_super_admin || session.permissions.iter().any(|value| value == permission) {
        Ok(session)
    } else {
        Err(AuthServiceError::PermissionDenied)
    }
}

async fn fetch_permissions(
    connection: &mut SqliteConnection,
    user_id: &str,
) -> Result<Vec<String>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT DISTINCT p.code FROM permissions p JOIN role_permissions rp ON rp.permission_id = p.id JOIN user_roles ur ON ur.role_id = rp.role_id JOIN roles r ON r.id = ur.role_id WHERE ur.user_id = ? AND r.is_active = 1 ORDER BY p.code",
    )
    .bind(user_id)
    .fetch_all(connection)
    .await
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn insert_audit(
    transaction: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    actor_user_id: Option<&str>,
    client_instance_id: Option<&str>,
    action_code: &str,
    entity_type: &str,
    entity_id: Option<&str>,
    result: &str,
    reason_code: Option<&str>,
) -> Result<(), sqlx::Error> {
    let id =
        new_id().map_err(|_| sqlx::Error::Protocol("secure random source unavailable".into()))?;
    sqlx::query(
        "INSERT INTO audit_events (id, actor_user_id, client_instance_id, action_code, entity_type, entity_id, result, reason_code) VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(id)
    .bind(actor_user_id)
    .bind(client_instance_id)
    .bind(action_code)
    .bind(entity_type)
    .bind(entity_id)
    .bind(result)
    .bind(reason_code)
    .execute(&mut **transaction)
    .await?;
    Ok(())
}

fn validate_identity(
    username: &str,
    display_name: &str,
) -> Result<(String, String, String), AuthServiceError> {
    let username = username.trim();
    let normalized = normalize_username(username).ok_or(AuthServiceError::InvalidInput)?;
    let display_name = display_name.trim();
    if display_name.is_empty() || display_name.len() > 120 {
        return Err(AuthServiceError::InvalidInput);
    }
    Ok((username.to_owned(), normalized, display_name.to_owned()))
}

fn normalize_username(username: &str) -> Option<String> {
    let normalized = username.trim().to_ascii_lowercase();
    if !(3..=64).contains(&normalized.len())
        || !normalized.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || b"._-".contains(&byte)
        })
    {
        return None;
    }
    Some(normalized)
}

fn sanitize_client_id(client_instance_id: Option<&str>) -> Option<String> {
    client_instance_id
        .map(str::trim)
        .filter(|value| !value.is_empty() && value.len() <= 128)
        .map(ToOwned::to_owned)
}

fn new_id() -> Result<String, AuthServiceError> {
    let mut bytes = [0_u8; 16];
    getrandom::fill(&mut bytes).map_err(|_| AuthServiceError::RandomSourceUnavailable)?;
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

#[cfg(test)]
mod tests {
    use super::*;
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
            .expect("all migrations should apply to the isolated test database");
        pool
    }

    #[test]
    fn bootstrap_login_and_session_idle_expiry_work_end_to_end() {
        run(async {
            let pool = migrated_memory_pool().await;
            let mut connection = pool.acquire().await.unwrap();

            assert!(setup_required(&mut connection).await.unwrap());

            let bootstrap = bootstrap_super_admin(
                &mut connection,
                "Root.Admin",
                "Shop Owner",
                "a-strong-bootstrap-password",
                Some("test-client"),
            )
            .await
            .unwrap();

            assert!(bootstrap.user.is_super_admin);
            assert_eq!(bootstrap.user.username, "Root.Admin");
            assert_eq!(bootstrap.permissions.len(), 30);
            assert!(!setup_required(&mut connection).await.unwrap());

            let stored_bootstrap_digest: String =
                sqlx::query_scalar("SELECT token_hash FROM sessions WHERE user_id = ?")
                    .bind(&bootstrap.user.id)
                    .fetch_one(&mut *connection)
                    .await
                    .unwrap();
            assert_eq!(
                Some(stored_bootstrap_digest),
                hash_session_token(&bootstrap.token),
                "only the digest of the opaque bearer token may be persisted"
            );

            let failed_login = login(
                &mut connection,
                "root.admin",
                "incorrect-password",
                Some("test-client"),
            )
            .await;
            assert!(matches!(
                failed_login,
                Err(AuthServiceError::InvalidCredentials)
            ));

            let authenticated = login(
                &mut connection,
                "ROOT.ADMIN",
                "a-strong-bootstrap-password",
                Some("test-client"),
            )
            .await
            .unwrap();
            assert!(authenticated.user.is_super_admin);
            assert_eq!(authenticated.permissions.len(), 30);

            let context = validate_session(&mut connection, &authenticated.token)
                .await
                .unwrap();
            assert_eq!(context.user.id, authenticated.user.id);
            assert_eq!(context.permissions.len(), 30);

            let attempt_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM login_attempts")
                .fetch_one(&mut *connection)
                .await
                .unwrap();
            assert_eq!(attempt_count, 2);

            let authenticated_digest = hash_session_token(&authenticated.token).unwrap();
            sqlx::query(
                "UPDATE sessions SET last_activity_at_utc = strftime('%Y-%m-%dT%H:%M:%fZ', 'now', '-31 minutes') WHERE token_hash = ?",
            )
            .bind(&authenticated_digest)
            .execute(&mut *connection)
            .await
            .unwrap();

            let expired = validate_session(&mut connection, &authenticated.token).await;
            assert!(matches!(expired, Err(AuthServiceError::InvalidSession)));

            let revoked_reason: Option<String> =
                sqlx::query_scalar("SELECT revocation_reason FROM sessions WHERE token_hash = ?")
                    .bind(&authenticated_digest)
                    .fetch_one(&mut *connection)
                    .await
                    .unwrap();
            assert_eq!(revoked_reason.as_deref(), Some("idle_timeout"));

            logout(&mut connection, &bootstrap.token, Some("test-client"))
                .await
                .unwrap();
            assert!(matches!(
                validate_session(&mut connection, &bootstrap.token).await,
                Err(AuthServiceError::InvalidSession)
            ));

            drop(connection);
            pool.close().await;
        });
    }

    #[test]
    fn username_validation_rejects_non_ascii_and_out_of_range_values() {
        assert_eq!(
            normalize_username("  Repair.Admin  ").as_deref(),
            Some("repair.admin")
        );
        assert!(normalize_username("ab").is_none());
        assert!(normalize_username("repair admin").is_none());
        assert!(normalize_username("مستخدم").is_none());
        assert!(normalize_username(&"a".repeat(65)).is_none());
    }
}

#[cfg(test)]
mod permission_matrix_tests {
    use super::*;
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

    #[test]
    fn role_permissions_are_enforced_and_super_admin_has_explicit_override() {
        run(async {
            let pool = SqlitePoolOptions::new()
                .max_connections(1)
                .connect("sqlite::memory:")
                .await
                .expect("isolated in-memory database should open");
            MIGRATOR.run(&pool).await.expect("migrations should apply");
            let mut connection = pool.acquire().await.unwrap();

            let owner = bootstrap_super_admin(
                &mut connection,
                "permission.owner",
                "Permission Test Owner",
                "owner-test-password-with-sufficient-length",
                None,
            )
            .await
            .expect("test Super Admin should bootstrap");

            assert!(
                require_permission(&mut connection, &owner.token, "permission.not.seeded")
                    .await
                    .is_ok(),
                "the protected Super Admin override must be explicit and independent of role grants"
            );

            let technician_id = new_id().expect("secure user id should be generated");
            let technician_password = "technician-test-password-0001";
            let technician_hash =
                crate::auth::hash_password(technician_password).expect("test password should hash");
            sqlx::query(
                "INSERT INTO users (id, username, username_normalized, display_name, password_hash) VALUES (?, 'permission.tech', 'permission.tech', 'Permission Technician', ?)",
            )
            .bind(&technician_id)
            .bind(technician_hash)
            .execute(&mut *connection)
            .await
            .expect("technician test user should be inserted");

            sqlx::query(
                "INSERT INTO user_roles (user_id, role_id, granted_by) SELECT ?, id, ? FROM roles WHERE code = 'technician'",
            )
            .bind(&technician_id)
            .bind(&owner.user.id)
            .execute(&mut *connection)
            .await
            .expect("technician role should be assigned");

            let technician = login(
                &mut connection,
                "PERMISSION.TECH",
                technician_password,
                None,
            )
            .await
            .expect("technician should authenticate");

            // Exercise every seeded role against the complete static permission
            // catalogue, not just a few representative technician denials.
            let permission_codes = [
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
                "cash.read",
                "documents.issue",
                "expenses.manage",
                "fx.manage",
                "reports.read",
                "audit.read",
                "settings.manage",
                "supplier_payables.read",
                "supplier_payables.manage",
                "backup.manage",
                "lan.manage",
            ];
            let role_matrix: [(&str, &[&str]); 7] = [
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
                        "cash.read",
                        "documents.issue",
                        "expenses.manage",
                        "fx.manage",
                        "reports.read",
                        "audit.read",
                        "settings.manage",
                        "supplier_payables.read",
                        "supplier_payables.manage",
                        "backup.manage",
                        "lan.manage",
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
                        "cash.read",
                        "documents.issue",
                        "expenses.manage",
                        "fx.manage",
                        "reports.read",
                        "audit.read",
                        "backup.manage",
                        "supplier_payables.read",
                        "supplier_payables.manage",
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
                        "cash.read",
                        "inventory.read",
                        "documents.issue",
                        "reports.read",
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
                        "cash.read",
                        "supplier_payables.read",
                        "reports.read",
                    ],
                ),
            ];

            for (role_code, granted_permissions) in role_matrix {
                sqlx::query("DELETE FROM user_roles WHERE user_id = ?")
                    .bind(&technician_id)
                    .execute(&mut *connection)
                    .await
                    .expect("previous role assignment should be removed");
                sqlx::query(
                    "INSERT INTO user_roles (user_id, role_id, granted_by) SELECT ?, id, ? FROM roles WHERE code = ?",
                )
                .bind(&technician_id)
                .bind(&owner.user.id)
                .bind(role_code)
                .execute(&mut *connection)
                .await
                .expect("current matrix role should be assigned");

                let assigned_roles: Vec<String> = sqlx::query_scalar(
                    "SELECT r.code FROM user_roles ur JOIN roles r ON r.id = ur.role_id WHERE ur.user_id = ? ORDER BY r.code",
                )
                .bind(&technician_id)
                .fetch_all(&mut *connection)
                .await
                .expect("assigned role codes should be readable");
                assert_eq!(
                    assigned_roles,
                    vec![role_code],
                    "role assignment should be exclusive for {role_code}"
                );

                let session = validate_session(&mut connection, &technician.token)
                    .await
                    .expect("the role session should remain valid");

                for permission in permission_codes {
                    let is_granted = session
                        .permissions
                        .iter()
                        .any(|granted| granted == permission);
                    assert_eq!(
                        is_granted,
                        granted_permissions.contains(&permission),
                        "role {role_code} permission {permission}; actual permissions: {:?}",
                        session.permissions
                    );
                }

                let allowed_permission = granted_permissions[0];
                assert!(
                    require_permission(
                        &mut connection,
                        &technician.token,
                        allowed_permission
                    )
                    .await
                    .is_ok(),
                    "role {role_code} should pass the enforcement path for {allowed_permission}"
                );

                let denied_permission = permission_codes
                    .iter()
                    .copied()
                    .find(|permission| !granted_permissions.contains(permission))
                    .expect("every role must have at least one denied permission");
                assert!(
                    matches!(
                        require_permission(
                            &mut connection,
                            &technician.token,
                            denied_permission
                        )
                        .await,
                        Err(AuthServiceError::PermissionDenied)
                    ),
                    "role {role_code} must be denied {denied_permission}"
                );
            }

            assert!(
                require_permission(&mut connection, &owner.token, "permission.not.seeded")
                    .await
                    .is_ok(),
                "the protected Super Admin override must remain independent of role grants"
            );

            let demotion = sqlx::query("UPDATE users SET is_super_admin = 0 WHERE id = ?")
                .bind(&owner.user.id)
                .execute(&mut *connection)
                .await;
            assert!(
                demotion.is_err(),
                "the Super Admin identity must not be demoted"
            );

            let deactivation = sqlx::query("UPDATE users SET is_active = 0 WHERE id = ?")
                .bind(&owner.user.id)
                .execute(&mut *connection)
                .await;
            assert!(
                deactivation.is_err(),
                "the only Super Admin must not be deactivated"
            );

            let deletion = sqlx::query("DELETE FROM users WHERE id = ?")
                .bind(&owner.user.id)
                .execute(&mut *connection)
                .await;
            assert!(
                deletion.is_err(),
                "the Super Admin identity must not be deleted"
            );

            let second_super_admin = sqlx::query(
                "INSERT INTO users (id, username, username_normalized, display_name, password_hash, is_super_admin) VALUES (?, 'second.owner', 'second.owner', 'Second Owner', '$argon2id$fixture', 1)",
            )
            .bind("33333333-3333-4333-8333-333333333333")
            .execute(&mut *connection)
            .await;
            assert!(
                second_super_admin.is_err(),
                "the database must enforce exactly one Super Admin identity"
            );

            logout(&mut connection, &technician.token, None)
                .await
                .expect("technician logout should succeed");
            assert!(matches!(
                validate_session(&mut connection, &technician.token).await,
                Err(AuthServiceError::InvalidSession)
            ));

            drop(connection);
            pool.close().await;
        });
    }
}
