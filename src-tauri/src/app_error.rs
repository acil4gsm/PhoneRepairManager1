use serde::Serialize;

/// Stable, non-sensitive error contract returned by Tauri commands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AppErrorCode {
    DatabaseUnavailable,
    DatabaseClosing,
    AuthenticationFailed,
    SetupAlreadyCompleted,
    InvalidInput,
    InvalidSession,
    PermissionDenied,
    BackupFailed,
    // Reserved for non-database command failures as command coverage expands.
    #[allow(dead_code)]
    Internal,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AppError {
    pub code: AppErrorCode,
    pub message: &'static str,
}

impl AppError {
    pub const fn database_unavailable() -> Self {
        Self {
            code: AppErrorCode::DatabaseUnavailable,
            message: "The database is unavailable.",
        }
    }

    pub const fn database_closing() -> Self {
        Self {
            code: AppErrorCode::DatabaseClosing,
            message: "The application is closing. Try again after restarting it.",
        }
    }

    // Kept as the stable generic command-error constructor for upcoming commands.
    #[allow(dead_code)]
    pub const fn authentication_failed() -> Self {
        Self {
            code: AppErrorCode::AuthenticationFailed,
            message: "The username or password is incorrect.",
        }
    }

    pub const fn setup_already_completed() -> Self {
        Self {
            code: AppErrorCode::SetupAlreadyCompleted,
            message: "Initial setup has already been completed.",
        }
    }

    pub const fn invalid_input() -> Self {
        Self {
            code: AppErrorCode::InvalidInput,
            message: "The supplied information is invalid.",
        }
    }

    pub const fn invalid_session() -> Self {
        Self {
            code: AppErrorCode::InvalidSession,
            message: "Your session is no longer valid. Please sign in again.",
        }
    }

    pub const fn permission_denied() -> Self {
        Self {
            code: AppErrorCode::PermissionDenied,
            message: "You do not have permission to perform this operation.",
        }
    }

    pub const fn backup_failed() -> Self {
        Self {
            code: AppErrorCode::BackupFailed,
            message: "The backup operation failed. Check the selected file and recovery password.",
        }
    }

    pub const fn internal() -> Self {
        Self {
            code: AppErrorCode::Internal,
            message: "An internal error occurred.",
        }
    }
}

impl AppError {
    pub(crate) fn from_auth(error: crate::auth_service::AuthServiceError) -> Self {
        use crate::auth_service::AuthServiceError;
        match error {
            AuthServiceError::InvalidCredentials => Self::authentication_failed(),
            AuthServiceError::SetupAlreadyCompleted => Self::setup_already_completed(),
            AuthServiceError::InvalidInput | AuthServiceError::PasswordPolicy => {
                Self::invalid_input()
            }
            AuthServiceError::InvalidSession => Self::invalid_session(),
            AuthServiceError::PermissionDenied => Self::permission_denied(),
            AuthServiceError::RandomSourceUnavailable | AuthServiceError::PasswordHashFailure => {
                Self::internal()
            }
            AuthServiceError::Database(error) => Self::from(error),
        }
    }
}

impl From<sqlx::Error> for AppError {
    fn from(error: sqlx::Error) -> Self {
        // Test-only diagnostics identify integration-fixture failures without
        // exposing SQL details through the public command error contract.
        #[cfg(test)]
        eprintln!("test-only SQLx diagnostic: {error:?}");
        // Keep diagnostic details in the protected application log only.
        let _ = error;
        log::error!(
            "database operation failed; detailed database diagnostics are not exposed to the UI"
        );
        Self::database_unavailable()
    }
}

impl From<crate::lifecycle::LifecycleError> for AppError {
    fn from(_: crate::lifecycle::LifecycleError) -> Self {
        Self::database_closing()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serialized_error_exposes_stable_code_without_internal_details() {
        let error = AppError::database_unavailable();
        let value = serde_json::to_value(error).unwrap();
        assert_eq!(value["code"], "database_unavailable");
        assert_eq!(value["message"], "The database is unavailable.");
        assert!(value.get("sql").is_none());
    }

    #[test]
    fn closing_lifecycle_error_maps_to_public_closing_code() {
        let error = AppError::from(crate::lifecycle::LifecycleError::Closing);
        assert_eq!(error.code, AppErrorCode::DatabaseClosing);
    }
}
