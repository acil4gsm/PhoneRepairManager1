use serde::Serialize;
use sqlx::Row;
use tauri::State;
use zeroize::Zeroizing;

use crate::{
    app_error::AppError,
    auth_service::{self, AuthenticatedSession, SessionContext},
    startup::{AppStartupState, StartupStatus},
};

/// Read-only diagnostic response. It deliberately exposes no filesystem paths,
/// encryption material, SQL text, or database contents.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DatabaseHealth {
    pub status: &'static str,
    pub schema_version: i64,
}

#[tauri::command]
pub fn get_startup_status(startup: State<'_, AppStartupState>) -> StartupStatus {
    startup.status()
}

#[tauri::command]
pub async fn get_database_health(
    startup: State<'_, AppStartupState>,
) -> Result<DatabaseHealth, AppError> {
    let database = startup
        .database()
        .ok_or_else(AppError::database_unavailable)?;

    // The operation guard remains alive across the complete awaited query.
    let mut operation = database.acquire_operation().await?;
    let row = sqlx::query("SELECT schema_version FROM app_info WHERE id = 1")
        .fetch_one(operation.connection())
        .await?;

    Ok(DatabaseHealth {
        status: "ok",
        schema_version: row.try_get("schema_version")?,
    })
}


#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AuthSetupStatus {
    pub setup_required: bool,
}

#[tauri::command]
pub async fn get_auth_setup_status(
    startup: State<'_, AppStartupState>,
) -> Result<AuthSetupStatus, AppError> {
    let database = startup
        .database()
        .ok_or_else(AppError::database_unavailable)?;
    let mut operation = database.acquire_operation().await?;
    let setup_required = auth_service::setup_required(operation.connection())
        .await
        .map_err(AppError::from_auth)?;
    Ok(AuthSetupStatus { setup_required })
}

#[tauri::command]
pub async fn bootstrap_super_admin(
    startup: State<'_, AppStartupState>,
    username: String,
    display_name: String,
    password: String,
    client_instance_id: Option<String>,
) -> Result<AuthenticatedSession, AppError> {
    let password = Zeroizing::new(password);
    let database = startup
        .database()
        .ok_or_else(AppError::database_unavailable)?;
    let mut operation = database.acquire_operation().await?;
    auth_service::bootstrap_super_admin(
        operation.connection(),
        &username,
        &display_name,
        &password,
        client_instance_id.as_deref(),
    )
    .await
    .map_err(AppError::from_auth)
}

#[tauri::command]
pub async fn login(
    startup: State<'_, AppStartupState>,
    username: String,
    password: String,
    client_instance_id: Option<String>,
) -> Result<AuthenticatedSession, AppError> {
    let password = Zeroizing::new(password);
    let database = startup
        .database()
        .ok_or_else(AppError::database_unavailable)?;
    let mut operation = database.acquire_operation().await?;
    auth_service::login(
        operation.connection(),
        &username,
        &password,
        client_instance_id.as_deref(),
    )
    .await
    .map_err(AppError::from_auth)
}

#[tauri::command]
pub async fn logout(
    startup: State<'_, AppStartupState>,
    token: String,
    client_instance_id: Option<String>,
) -> Result<(), AppError> {
    let token = Zeroizing::new(token);
    let database = startup
        .database()
        .ok_or_else(AppError::database_unavailable)?;
    let mut operation = database.acquire_operation().await?;
    auth_service::logout(
        operation.connection(),
        &token,
        client_instance_id.as_deref(),
    )
    .await
    .map_err(AppError::from_auth)
}

#[tauri::command]
pub async fn get_current_session(
    startup: State<'_, AppStartupState>,
    token: String,
) -> Result<SessionContext, AppError> {
    let token = Zeroizing::new(token);
    let database = startup
        .database()
        .ok_or_else(AppError::database_unavailable)?;
    let mut operation = database.acquire_operation().await?;
    auth_service::validate_session(operation.connection(), &token)
        .await
        .map_err(AppError::from_auth)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn health_response_contains_only_safe_diagnostic_fields() {
        let health = DatabaseHealth {
            status: "ok",
            schema_version: 1,
        };
        let value = serde_json::to_value(health).unwrap();
        assert_eq!(value["status"], "ok");
        assert_eq!(value["schema_version"], 1);
        assert!(value.get("database_path").is_none());
        assert!(value.get("encryption_key").is_none());
    }
}
