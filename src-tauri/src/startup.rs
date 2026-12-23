use serde::Serialize;
use std::{io, path::{Path, PathBuf}};

use crate::database::DatabaseState;

/// Public startup failure categories. These values are stable and contain no
/// filesystem paths, database diagnostics, or encryption-related information.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StartupErrorCode {
    AnotherInstanceRunning,
    AppDataUnavailable,
    DatabaseUnavailable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StartupStatusKind {
    Ready,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct StartupStatus {
    pub status: StartupStatusKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_code: Option<StartupErrorCode>,
}

/// Application startup state is always registered, even if database
/// initialization fails, so the frontend can present a localized recovery
/// message instead of terminating during Tauri's setup phase.
pub struct AppStartupState {
    database: Option<DatabaseState>,
    database_path: Option<PathBuf>,
    error_code: Option<StartupErrorCode>,
}

impl AppStartupState {
    pub fn ready(database: DatabaseState) -> Self {
        let database_path = database.database_path().to_path_buf();
        Self {
            database: Some(database),
            database_path: Some(database_path),
            error_code: None,
        }
    }

    pub fn failed(error_code: StartupErrorCode) -> Self {
        Self {
            database: None,
            database_path: None,
            error_code: Some(error_code),
        }
    }

    pub fn database(&self) -> Option<&DatabaseState> {
        self.database.as_ref()
    }

    pub fn failed_with_database_path(
        error_code: StartupErrorCode,
        database_path: PathBuf,
    ) -> Self {
        Self {
            database: None,
            database_path: Some(database_path),
            error_code: Some(error_code),
        }
    }

    pub fn recovery_database_path(&self) -> Option<&Path> {
        self.database_path.as_deref()
    }

    pub fn error_code(&self) -> Option<StartupErrorCode> {
        self.error_code
    }

    pub fn status(&self) -> StartupStatus {
        match self.error_code {
            Some(error_code) => StartupStatus {
                status: StartupStatusKind::Failed,
                error_code: Some(error_code),
            },
            None => StartupStatus {
                status: StartupStatusKind::Ready,
                error_code: None,
            },
        }
    }
}

/// Classify only the known OS-level lock conflict specially. All other
/// initialization failures remain deliberately generic to the UI.
pub fn classify_database_error(error: &(dyn std::error::Error + 'static)) -> StartupErrorCode {
    if error
        .downcast_ref::<io::Error>()
        .is_some_and(|io_error| io_error.kind() == io::ErrorKind::AlreadyExists)
    {
        StartupErrorCode::AnotherInstanceRunning
    } else {
        StartupErrorCode::DatabaseUnavailable
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lock_conflict_maps_to_another_instance_error() {
        let error = io::Error::new(
            io::ErrorKind::AlreadyExists,
            "private lock diagnostic that must not reach the UI",
        );

        assert_eq!(
            classify_database_error(&error),
            StartupErrorCode::AnotherInstanceRunning
        );
    }

    #[test]
    fn unrelated_database_errors_remain_generic() {
        let error = io::Error::other("private database diagnostic");

        assert_eq!(
            classify_database_error(&error),
            StartupErrorCode::DatabaseUnavailable
        );
    }

    #[test]
    fn failed_startup_status_exposes_only_a_stable_error_code() {
        let status = StartupStatus {
            status: StartupStatusKind::Failed,
            error_code: Some(StartupErrorCode::AnotherInstanceRunning),
        };
        let value = serde_json::to_value(status).unwrap();

        assert_eq!(value["status"], "failed");
        assert_eq!(value["error_code"], "another_instance_running");
        assert_eq!(value.as_object().unwrap().len(), 2);
    }
}
