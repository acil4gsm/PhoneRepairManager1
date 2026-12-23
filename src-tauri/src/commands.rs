use serde::Serialize;
use sqlx::Row;
use tauri::State;

use crate::{
    app_error::AppError,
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
