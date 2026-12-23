//! Database-backed authentication workflows for the standalone MVP.
//!
//! The browser receives an opaque bearer token once; SQLite stores only its
//! SHA-256 digest. Every database call is made by a Tauri command while holding
//! the database lifecycle permit.

use std::sync::OnceLock;

use serde::Serialize;
use sqlx::{Connection, Row, SqliteConnection};
use zeroize::Zeroizing;

use crate::auth::{generate_session_token, hash_password, hash_session_token, verify_password};

const ADMIN_ROLE_ID: &str = "00000000-0000-4000-8000-000000000001";
const IDLE_TIMEOUT_SQL: &str = "-30 minutes";
const SESSION_LENGTH_SQL: &str = "+30 minutes";

static DUMMY_PASSWORD_HASH: OnceLock<Option<String>> = OnceLock::new();

#[derive(Debug)]
pub(crate) enum AuthServiceError {
    InvalidInput,
    SetupAlreadyCompleted,
    SetupRequired,
    InvalidCredentials,
    InvalidSession,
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
    let (username, username_normalized, display_name) =
        validate_identity(username, display_name)?;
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

    sqlx::query(
        "INSERT INTO user_roles (user_id, role_id, granted_by) VALUES (?, ?, ?)",
    )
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
    let expires_at_utc: String = sqlx::query_scalar(
        "SELECT expires_at_utc FROM sessions WHERE id = ?",
    )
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
            dummy_hash
                .as_deref()
                .is_some_and(|encoded_hash| verify_password(password, encoded_hash))
                && false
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
        "UPDATE users SET last_login_at_utc = strftime('%Y-%m-%dT%H:%M:%fZ', 'now'), updated_at_utc = strftime('%Y-%m-%dT%H:%M:%fZ', 'now'), version = version + 1 WHERE id = ? AND is_active = 1 AND archived_at_utc IS NULL",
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
    let expires_at_utc: String = sqlx::query_scalar(
        "SELECT expires_at_utc FROM sessions WHERE id = ?",
    )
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

async fn insert_audit(
    transaction: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    actor_user_id: Option<&str>,
    client_instance_id: Option<&str>,
    action_code: &str,
    entity_type: &str,
    entity_id: Option<&str>,
    result: &str,
    reason_code: Option<&str>,
) -> Result<(), sqlx::Error> {
    let id = new_id().map_err(|_| sqlx::Error::Protocol("secure random source unavailable".into()))?;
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
        || !normalized
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || b"._-".contains(&byte))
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
        bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
        bytes[8], bytes[9], bytes[10], bytes[11], bytes[12], bytes[13], bytes[14], bytes[15]
    ))
}
