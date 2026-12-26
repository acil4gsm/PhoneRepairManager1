use serde::{Deserialize, Serialize};
use sqlx::{Connection, Row};
use std::path::PathBuf;
use tauri::State;
use zeroize::Zeroizing;

use crate::auth::hash_password;

use crate::{
    app_error::AppError,
    auth_service::{self, AuthenticatedSession, SessionContext},
    backup::{self, BackupReport, BackupValidationReport, RestoreStagingReport},
    backup_automation,
    startup::{AppStartupState, StartupErrorCode, StartupStatus},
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CustomerRecord {
    pub id: String,
    pub customer_number: String,
    pub full_name: String,
    pub phone: String,
    pub email: Option<String>,
    pub address: Option<String>,
    pub notes: Option<String>,
    pub is_archived: bool,
    pub created_at_utc: String,
    pub updated_at_utc: String,
    pub version: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct CreateCustomerInput {
    pub customer_number: String,
    pub full_name: String,
    pub phone: String,
    pub email: Option<String>,
    pub address: Option<String>,
    pub notes: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct UpdateCustomerInput {
    pub customer_id: String,
    pub expected_version: i64,
    pub customer_number: String,
    pub full_name: String,
    pub phone: String,
    pub email: Option<String>,
    pub address: Option<String>,
    pub notes: Option<String>,
}

fn customer_from_row(row: sqlx::sqlite::SqliteRow) -> Result<CustomerRecord, sqlx::Error> {
    Ok(CustomerRecord {
        id: row.try_get("id")?,
        customer_number: row.try_get("customer_number")?,
        full_name: row.try_get("full_name")?,
        phone: row.try_get("phone")?,
        email: row.try_get("email")?,
        address: row.try_get("address")?,
        notes: row.try_get("notes")?,
        is_archived: row.try_get::<i64, _>("is_archived")? == 1,
        created_at_utc: row.try_get("created_at_utc")?,
        updated_at_utc: row.try_get("updated_at_utc")?,
        version: row.try_get("version")?,
    })
}

fn validate_customer_fields(
    customer_number: &str,
    full_name: &str,
    phone: &str,
    email: Option<&str>,
    address: Option<&str>,
    notes: Option<&str>,
) -> Result<(), AppError> {
    let optional_valid = |value: Option<&str>, max: usize| {
        value.is_none_or(|item| item.trim().is_empty() || item.len() <= max)
    };
    if !(1..=32).contains(&customer_number.trim().len())
        || !(1..=160).contains(&full_name.trim().len())
        || !(3..=40).contains(&phone.trim().len())
        || !optional_valid(email, 254)
        || !optional_valid(address, 500)
        || !optional_valid(notes, 2000)
        || email.is_some_and(|value| !value.trim().is_empty() && !value.contains('@'))
    {
        return Err(AppError::invalid_input());
    }
    Ok(())
}

fn new_customer_id() -> Result<String, AppError> {
    let mut bytes = [0_u8; 16];
    getrandom::fill(&mut bytes).map_err(|_| AppError::internal())?;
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

/// List customers. Archived records are excluded unless explicitly requested.
#[tauri::command]
pub async fn list_customers(
    startup: State<'_, AppStartupState>,
    token: String,
    include_archived: bool,
    limit: i64,
    offset: i64,
) -> Result<Vec<CustomerRecord>, AppError> {
    let token = Zeroizing::new(token);
    if !(1..=100).contains(&limit) || offset < 0 {
        return Err(AppError::invalid_input());
    }
    let database = startup
        .database()
        .ok_or_else(AppError::database_unavailable)?;
    let mut operation = database.acquire_operation().await?;
    auth_service::require_permission(operation.connection(), &token, "customers.read")
        .await
        .map_err(AppError::from_auth)?;
    let rows = sqlx::query(
        "SELECT id, customer_number, full_name, phone, email, address, notes, is_archived, created_at_utc, updated_at_utc, version FROM customers WHERE (? = 1 OR is_archived = 0) ORDER BY full_name COLLATE NOCASE, customer_number LIMIT ? OFFSET ?",
    )
    .bind(if include_archived { 1_i64 } else { 0_i64 })
    .bind(limit)
    .bind(offset)
    .fetch_all(operation.connection())
    .await?;
    rows.into_iter()
        .map(customer_from_row)
        .collect::<Result<Vec<_>, _>>()
        .map_err(AppError::from)
}

/// Retrieve one customer by its stable ID.
#[tauri::command]
pub async fn get_customer(
    startup: State<'_, AppStartupState>,
    token: String,
    customer_id: String,
) -> Result<CustomerRecord, AppError> {
    let token = Zeroizing::new(token);
    if customer_id.len() != 36 {
        return Err(AppError::invalid_input());
    }
    let database = startup
        .database()
        .ok_or_else(AppError::database_unavailable)?;
    let mut operation = database.acquire_operation().await?;
    auth_service::require_permission(operation.connection(), &token, "customers.read")
        .await
        .map_err(AppError::from_auth)?;
    let row = sqlx::query(
        "SELECT id, customer_number, full_name, phone, email, address, notes, is_archived, created_at_utc, updated_at_utc, version FROM customers WHERE id = ?",
    )
    .bind(&customer_id)
    .fetch_optional(operation.connection())
    .await?
    .ok_or_else(AppError::invalid_input)?;
    customer_from_row(row).map_err(AppError::from)
}

/// Create a customer and its audit event atomically.
#[tauri::command]
pub async fn create_customer(
    startup: State<'_, AppStartupState>,
    token: String,
    input: CreateCustomerInput,
) -> Result<CustomerRecord, AppError> {
    let CreateCustomerInput {
        customer_number,
        full_name,
        phone,
        email,
        address,
        notes,
    } = input;
    let token = Zeroizing::new(token);
    validate_customer_fields(
        &customer_number,
        &full_name,
        &phone,
        email.as_deref(),
        address.as_deref(),
        notes.as_deref(),
    )?;
    let database = startup
        .database()
        .ok_or_else(AppError::database_unavailable)?;
    let mut operation = database.acquire_operation().await?;
    let session =
        auth_service::require_permission(operation.connection(), &token, "customers.write")
            .await
            .map_err(AppError::from_auth)?;
    let id = new_customer_id()?;
    let mut transaction = operation.connection().begin().await?;
    sqlx::query(
        "INSERT INTO customers (id, customer_number, full_name, phone, email, address, notes) VALUES (?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&id)
    .bind(customer_number.trim())
    .bind(full_name.trim())
    .bind(phone.trim())
    .bind(email.as_deref().map(str::trim).filter(|v| !v.is_empty()))
    .bind(address.as_deref().map(str::trim).filter(|v| !v.is_empty()))
    .bind(notes.as_deref().map(str::trim).filter(|v| !v.is_empty()))
    .execute(&mut *transaction)
    .await?;
    auth_service::insert_audit(
        &mut transaction,
        Some(&session.user.id),
        None,
        "customer.create",
        "customer",
        Some(&id),
        "success",
        None,
    )
    .await?;
    let row = sqlx::query(
        "SELECT id, customer_number, full_name, phone, email, address, notes, is_archived, created_at_utc, updated_at_utc, version FROM customers WHERE id = ?",
    )
    .bind(&id)
    .fetch_one(&mut *transaction)
    .await?;
    let customer = customer_from_row(row)?;
    transaction.commit().await?;
    Ok(customer)
}

/// Update a customer using optimistic concurrency; stale edits are rejected.
#[tauri::command]
pub async fn update_customer(
    startup: State<'_, AppStartupState>,
    token: String,
    input: UpdateCustomerInput,
) -> Result<CustomerRecord, AppError> {
    let UpdateCustomerInput {
        customer_id,
        expected_version,
        customer_number,
        full_name,
        phone,
        email,
        address,
        notes,
    } = input;
    let token = Zeroizing::new(token);
    if customer_id.len() != 36 || expected_version < 1 {
        return Err(AppError::invalid_input());
    }
    validate_customer_fields(
        &customer_number,
        &full_name,
        &phone,
        email.as_deref(),
        address.as_deref(),
        notes.as_deref(),
    )?;
    let database = startup
        .database()
        .ok_or_else(AppError::database_unavailable)?;
    let mut operation = database.acquire_operation().await?;
    let session =
        auth_service::require_permission(operation.connection(), &token, "customers.write")
            .await
            .map_err(AppError::from_auth)?;
    let mut transaction = operation.connection().begin().await?;
    let result = sqlx::query(
        "UPDATE customers SET customer_number = ?, full_name = ?, phone = ?, email = ?, address = ?, notes = ?, updated_at_utc = strftime('%Y-%m-%dT%H:%M:%fZ', 'now'), version = version + 1 WHERE id = ? AND version = ? AND is_archived = 0",
    )
    .bind(customer_number.trim())
    .bind(full_name.trim())
    .bind(phone.trim())
    .bind(email.as_deref().map(str::trim).filter(|v| !v.is_empty()))
    .bind(address.as_deref().map(str::trim).filter(|v| !v.is_empty()))
    .bind(notes.as_deref().map(str::trim).filter(|v| !v.is_empty()))
    .bind(&customer_id)
    .bind(expected_version)
    .execute(&mut *transaction)
    .await?;
    if result.rows_affected() != 1 {
        transaction.rollback().await?;
        return Err(AppError::invalid_input());
    }
    auth_service::insert_audit(
        &mut transaction,
        Some(&session.user.id),
        None,
        "customer.update",
        "customer",
        Some(&customer_id),
        "success",
        None,
    )
    .await?;
    let row = sqlx::query(
        "SELECT id, customer_number, full_name, phone, email, address, notes, is_archived, created_at_utc, updated_at_utc, version FROM customers WHERE id = ?",
    )
    .bind(&customer_id)
    .fetch_one(&mut *transaction)
    .await?;
    let customer = customer_from_row(row)?;
    transaction.commit().await?;
    Ok(customer)
}

/// Archive a customer without deleting historical repair/customer relationships.
#[tauri::command]
pub async fn archive_customer(
    startup: State<'_, AppStartupState>,
    token: String,
    customer_id: String,
    expected_version: i64,
) -> Result<(), AppError> {
    let token = Zeroizing::new(token);
    if customer_id.len() != 36 || expected_version < 1 {
        return Err(AppError::invalid_input());
    }
    let database = startup
        .database()
        .ok_or_else(AppError::database_unavailable)?;
    let mut operation = database.acquire_operation().await?;
    let session =
        auth_service::require_permission(operation.connection(), &token, "customers.write")
            .await
            .map_err(AppError::from_auth)?;
    let mut transaction = operation.connection().begin().await?;
    let result = sqlx::query(
        "UPDATE customers SET is_archived = 1, updated_at_utc = strftime('%Y-%m-%dT%H:%M:%fZ', 'now'), version = version + 1 WHERE id = ? AND version = ? AND is_archived = 0",
    )
    .bind(&customer_id)
    .bind(expected_version)
    .execute(&mut *transaction)
    .await?;
    if result.rows_affected() != 1 {
        transaction.rollback().await?;
        return Err(AppError::invalid_input());
    }
    auth_service::insert_audit(
        &mut transaction,
        Some(&session.user.id),
        None,
        "customer.archive",
        "customer",
        Some(&customer_id),
        "success",
        None,
    )
    .await?;
    transaction.commit().await?;
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AutomaticBackupSetupStatus {
    pub configured: bool,
}

/// Return whether the derived automatic-backup master key is available in Windows Credential Manager.
#[tauri::command]
pub async fn get_automatic_backup_setup_status(
    startup: State<'_, AppStartupState>,
    token: String,
) -> Result<AutomaticBackupSetupStatus, AppError> {
    let token = Zeroizing::new(token);
    let database = startup
        .database()
        .ok_or_else(AppError::database_unavailable)?;
    let mut operation = database.acquire_operation().await?;
    auth_service::require_permission(operation.connection(), &token, "backup.manage")
        .await
        .map_err(AppError::from_auth)?;
    let configured = crate::key_manager::load_automatic_backup_master(database.database_path())
        .map_err(|_| AppError::backup_failed())?
        .is_some();
    Ok(AutomaticBackupSetupStatus { configured })
}

/// Generate the recovery code for first-time automatic-backup setup.
/// The returned plaintext is shown once; only its derived key remains in volatile state.
#[tauri::command]
pub async fn begin_automatic_backup_setup(
    startup: State<'_, AppStartupState>,
    setup: State<'_, crate::backup_recovery::RecoverySetupState>,
    token: String,
) -> Result<String, AppError> {
    let token = Zeroizing::new(token);
    let database = startup
        .database()
        .ok_or_else(AppError::database_unavailable)?;
    let mut operation = database.acquire_operation().await?;
    auth_service::require_permission(operation.connection(), &token, "backup.manage")
        .await
        .map_err(AppError::from_auth)?;
    if crate::key_manager::load_automatic_backup_master(database.database_path())
        .map_err(|_| AppError::backup_failed())?
        .is_some()
    {
        return Err(AppError::setup_already_completed());
    }
    setup.begin().map_err(|_| AppError::backup_failed())
}

/// Persist the derived master key only after the operator confirms that the one-time code
/// has been stored outside this computer.
#[tauri::command]
pub async fn confirm_automatic_backup_setup(
    startup: State<'_, AppStartupState>,
    setup: State<'_, crate::backup_recovery::RecoverySetupState>,
    token: String,
    acknowledged_saved_offline: bool,
) -> Result<AutomaticBackupSetupStatus, AppError> {
    if !acknowledged_saved_offline {
        return Err(AppError::invalid_input());
    }
    let token = Zeroizing::new(token);
    let database = startup
        .database()
        .ok_or_else(AppError::database_unavailable)?;
    let mut operation = database.acquire_operation().await?;
    auth_service::require_permission(operation.connection(), &token, "backup.manage")
        .await
        .map_err(AppError::from_auth)?;
    if crate::key_manager::load_automatic_backup_master(database.database_path())
        .map_err(|_| AppError::backup_failed())?
        .is_some()
    {
        return Err(AppError::setup_already_completed());
    }
    let pending = setup
        .snapshot()
        .map_err(|_| AppError::backup_failed())?
        .ok_or_else(AppError::invalid_input)?;
    crate::key_manager::store_automatic_backup_master(
        database.database_path(),
        &pending.salt,
        &pending.master_key,
    )
    .map_err(|_| AppError::backup_failed())?;
    // Clear the volatile setup only after Windows Credential Manager confirms the write.
    let _ = setup.take().map_err(|_| AppError::backup_failed())?;
    Ok(AutomaticBackupSetupStatus { configured: true })
}

/// Creates a password-protected, independently encrypted backup.
/// The recovery password is never persisted or logged.
#[tauri::command]
pub async fn create_backup(
    startup: State<'_, AppStartupState>,
    token: String,
    destination_path: String,
    recovery_password: String,
) -> Result<BackupReport, AppError> {
    let token = Zeroizing::new(token);
    let recovery_password = Zeroizing::new(recovery_password);
    let database = startup
        .database()
        .ok_or_else(AppError::database_unavailable)?;
    let mut operation = database.acquire_maintenance_operation().await?;
    let session = auth_service::require_permission(operation.connection(), &token, "backup.manage")
        .await
        .map_err(AppError::from_auth)?;

    let destination = PathBuf::from(destination_path);
    match backup::create_backup(operation.connection(), &destination, &recovery_password).await {
        Ok(report) => {
            record_backup_audit(
                operation.connection(),
                &session.user.id,
                "backup.create",
                "success",
            )
            .await?;
            Ok(report)
        }
        Err(error) => {
            log::error!("backup creation failed: {error}");
            let _ = record_backup_audit(
                operation.connection(),
                &session.user.id,
                "backup.create",
                "failure",
            )
            .await;
            Err(AppError::backup_failed())
        }
    }
}

/// Creates a V2 automatic backup using the OS-protected derived master key.
#[tauri::command]
pub async fn create_automatic_backup(
    startup: State<'_, AppStartupState>,
    token: String,
    destination_path: String,
) -> Result<BackupReport, AppError> {
    let token = Zeroizing::new(token);
    let database = startup
        .database()
        .ok_or_else(AppError::database_unavailable)?;
    let mut operation = database.acquire_maintenance_operation().await?;
    let session = auth_service::require_permission(operation.connection(), &token, "backup.manage")
        .await
        .map_err(AppError::from_auth)?;

    let destination = PathBuf::from(destination_path);
    match backup::create_automatic_backup(
        operation.connection(),
        database.database_path(),
        &destination,
    )
    .await
    {
        Ok(report) => {
            record_backup_audit(
                operation.connection(),
                &session.user.id,
                "backup.create.automatic",
                "success",
            )
            .await?;
            Ok(report)
        }
        Err(error) => {
            log::error!("automatic backup creation failed: {error}");
            let _ = record_backup_audit(
                operation.connection(),
                &session.user.id,
                "backup.create.automatic",
                "failure",
            )
            .await;
            Err(AppError::backup_failed())
        }
    }
}

/// Returns the configured external automatic-backup directory for an authorized user.
#[tauri::command]
pub async fn get_automatic_backup_external_directory(
    startup: State<'_, AppStartupState>,
    token: String,
) -> Result<Option<String>, AppError> {
    let token = Zeroizing::new(token);
    let database = startup
        .database()
        .ok_or_else(AppError::database_unavailable)?;
    let mut operation = database.acquire_operation().await?;
    auth_service::require_permission(operation.connection(), &token, "backup.manage")
        .await
        .map_err(AppError::from_auth)?;
    let app_data_dir = database
        .database_path()
        .parent()
        .ok_or_else(AppError::backup_failed)?;
    backup_automation::external_directory(app_data_dir)
        .map(|path| path.map(|value| value.to_string_lossy().into_owned()))
        .map_err(|error| {
            log::error!("automatic backup settings could not be read: {error}");
            AppError::backup_failed()
        })
}

/// Configures or clears the removable/external destination used for automatic backup copies.
#[tauri::command]
pub async fn set_automatic_backup_external_directory(
    startup: State<'_, AppStartupState>,
    token: String,
    external_directory: Option<String>,
) -> Result<Option<String>, AppError> {
    let token = Zeroizing::new(token);
    let database = startup
        .database()
        .ok_or_else(AppError::database_unavailable)?;
    let mut operation = database.acquire_operation().await?;
    let session = auth_service::require_permission(operation.connection(), &token, "backup.manage")
        .await
        .map_err(AppError::from_auth)?;
    let app_data_dir = database
        .database_path()
        .parent()
        .ok_or_else(AppError::backup_failed)?;
    let requested = external_directory
        .filter(|value| !value.trim().is_empty())
        .map(PathBuf::from);
    match backup_automation::set_external_directory(app_data_dir, requested.as_deref()) {
        Ok(path) => {
            record_backup_audit(
                operation.connection(),
                &session.user.id,
                "backup.automatic.external_directory.configure",
                "success",
            )
            .await?;
            Ok(path.map(|value| value.to_string_lossy().into_owned()))
        }
        Err(error) => {
            log::error!("automatic backup external directory configuration failed: {error}");
            let _ = record_backup_audit(
                operation.connection(),
                &session.user.id,
                "backup.automatic.external_directory.configure",
                "failure",
            )
            .await;
            Err(AppError::backup_failed())
        }
    }
}

/// Verifies a backup before it is offered for recovery. It does not alter the live database.
#[tauri::command]
pub async fn validate_backup(
    startup: State<'_, AppStartupState>,
    token: String,
    archive_path: String,
    recovery_password: String,
) -> Result<BackupValidationReport, AppError> {
    let token = Zeroizing::new(token);
    let recovery_password = Zeroizing::new(recovery_password);
    let database = startup
        .database()
        .ok_or_else(AppError::database_unavailable)?;
    let mut operation = database.acquire_maintenance_operation().await?;
    let session = auth_service::require_permission(operation.connection(), &token, "backup.manage")
        .await
        .map_err(AppError::from_auth)?;

    let path = PathBuf::from(archive_path);
    match backup::validate_backup(&path, database.database_path(), &recovery_password).await {
        Ok(report) => {
            record_backup_audit(
                operation.connection(),
                &session.user.id,
                "backup.validate",
                "success",
            )
            .await?;
            Ok(report)
        }
        Err(error) => {
            log::error!("backup validation failed: {error}");
            let _ = record_backup_audit(
                operation.connection(),
                &session.user.id,
                "backup.validate",
                "failure",
            )
            .await;
            Err(AppError::backup_failed())
        }
    }
}

/// Stages a verified restore. The live database remains untouched until the next launch.
#[tauri::command]
pub async fn stage_backup_restore(
    startup: State<'_, AppStartupState>,
    token: Option<String>,
    archive_path: String,
    recovery_password: String,
) -> Result<RestoreStagingReport, AppError> {
    let recovery_password = Zeroizing::new(recovery_password);
    let archive = PathBuf::from(archive_path);

    if let Some(database) = startup.database() {
        let token = Zeroizing::new(token.ok_or_else(AppError::invalid_session)?);
        let mut operation = database.acquire_maintenance_operation().await?;
        let session =
            auth_service::require_permission(operation.connection(), &token, "backup.manage")
                .await
                .map_err(AppError::from_auth)?;

        match backup::stage_restore(&archive, database.database_path(), &recovery_password).await {
            Ok(report) => {
                record_backup_audit(
                    operation.connection(),
                    &session.user.id,
                    "backup.restore.stage",
                    "success",
                )
                .await?;
                Ok(report)
            }
            Err(error) => {
                log::error!("backup restore staging failed: {error}");
                let _ = record_backup_audit(
                    operation.connection(),
                    &session.user.id,
                    "backup.restore.stage",
                    "failure",
                )
                .await;
                Err(AppError::backup_failed())
            }
        }
    } else {
        // When the local DB cannot open (e.g. lost OS key or corruption), the
        // backup password itself authorizes recovery. Do not offer this path
        // for the "another instance is running" condition.
        if startup.error_code() != Some(StartupErrorCode::DatabaseUnavailable) {
            return Err(AppError::database_unavailable());
        }
        let database_path = startup
            .recovery_database_path()
            .ok_or_else(AppError::database_unavailable)?;
        backup::stage_restore(&archive, database_path, &recovery_password)
            .await
            .map_err(|error| {
                log::error!("startup backup recovery staging failed: {error}");
                AppError::backup_failed()
            })
    }
}

async fn record_backup_audit(
    connection: &mut sqlx::SqliteConnection,
    actor_user_id: &str,
    action_code: &str,
    result: &str,
) -> Result<(), AppError> {
    sqlx::query(
        "INSERT INTO audit_events (id, actor_user_id, action_code, entity_type, result, details_json)
         VALUES (
            lower(hex(randomblob(4))) || '-' || lower(hex(randomblob(2))) || '-4' ||
            substr(lower(hex(randomblob(2))), 2) || '-' ||
            substr('89ab', abs(random()) % 4 + 1, 1) ||
            substr(lower(hex(randomblob(2))), 2) || '-' || lower(hex(randomblob(6))),
            ?, ?, 'backup', ?, '{\"format_version\":1}'
         )"
    )
    .bind(actor_user_id).bind(action_code).bind(result)
    .execute(connection).await?;
    Ok(())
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct InventoryItemRecord {
    pub id: String,
    pub sku: String,
    pub barcode: Option<String>,
    pub name: String,
    pub category: String,
    pub brand: Option<String>,
    pub compatible_models: Option<String>,
    pub quantity_on_hand: i64,
    pub reorder_level: i64,
    pub cost_minor: i64,
    pub sale_price_minor: i64,
    pub is_active: bool,
    pub has_opening_movement: bool,
    pub created_at_utc: String,
    pub updated_at_utc: String,
    pub version: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct CreateInventoryItemInput {
    pub sku: String,
    pub barcode: Option<String>,
    pub name: String,
    pub category: String,
    pub brand: Option<String>,
    pub compatible_models: Option<String>,
    pub reorder_level: i64,
    pub cost_minor: i64,
    pub sale_price_minor: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct UpdateInventoryItemInput {
    pub item_id: String,
    pub expected_version: i64,
    pub sku: String,
    pub barcode: Option<String>,
    pub name: String,
    pub category: String,
    pub brand: Option<String>,
    pub compatible_models: Option<String>,
    pub reorder_level: i64,
    pub cost_minor: i64,
    pub sale_price_minor: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct InventoryMovementRecord {
    pub id: String,
    pub inventory_item_id: String,
    pub quantity_delta: i64,
    pub movement_type: String,
    pub reference_type: Option<String>,
    pub reference_id: Option<String>,
    pub unit_cost_minor: Option<i64>,
    pub note: Option<String>,
    pub created_at_utc: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RepairPartUsageRecord {
    pub id: String,
    pub inventory_item_id: String,
    pub sku: String,
    pub name: String,
    pub quantity: i64,
    pub created_at_utc: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct RecordInventoryMovementInput {
    pub inventory_item_id: String,
    pub quantity_delta: i64,
    pub movement_type: String,
    pub unit_cost_minor: Option<i64>,
    pub note: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct ConsumeRepairPartInput {
    pub operation_uuid: String,
    pub repair_order_id: String,
    pub inventory_item_id: String,
    pub quantity: i64,
}

fn inventory_item_from_row(
    row: sqlx::sqlite::SqliteRow,
) -> Result<InventoryItemRecord, sqlx::Error> {
    Ok(InventoryItemRecord {
        id: row.try_get("id")?,
        sku: row.try_get("sku")?,
        barcode: row.try_get("barcode")?,
        name: row.try_get("name")?,
        category: row.try_get("category")?,
        brand: row.try_get("brand")?,
        compatible_models: row.try_get("compatible_models")?,
        quantity_on_hand: row.try_get("quantity_on_hand")?,
        reorder_level: row.try_get("reorder_level")?,
        cost_minor: row.try_get("cost_minor")?,
        sale_price_minor: row.try_get("sale_price_minor")?,
        is_active: row.try_get::<i64, _>("is_active")? == 1,
        has_opening_movement: row.try_get::<i64, _>("has_opening_movement")? == 1,
        created_at_utc: row.try_get("created_at_utc")?,
        updated_at_utc: row.try_get("updated_at_utc")?,
        version: row.try_get("version")?,
    })
}

// This validator mirrors the persisted inventory item fields; keep the explicit arguments
// visible so validation remains independent of command payload serialization.
#[allow(clippy::too_many_arguments)]
fn validate_inventory_fields(
    sku: &str,
    barcode: Option<&str>,
    name: &str,
    category: &str,
    brand: Option<&str>,
    compatible_models: Option<&str>,
    reorder_level: i64,
    cost_minor: i64,
    sale_price_minor: i64,
) -> Result<(), AppError> {
    let optional_valid = |value: Option<&str>, max: usize| {
        value.is_none_or(|v| v.trim().is_empty() || v.len() <= max)
    };
    if !(1..=64).contains(&sku.trim().len())
        || !(1..=160).contains(&name.trim().len())
        || !(1..=80).contains(&category.trim().len())
        || !optional_valid(barcode, 128)
        || barcode.is_some_and(|v| !v.trim().is_empty() && v.trim().len() < 4)
        || !optional_valid(brand, 80)
        || !optional_valid(compatible_models, 1000)
        || reorder_level < 0
        || cost_minor < 0
        || sale_price_minor < 0
    {
        return Err(AppError::invalid_input());
    }
    Ok(())
}

/// Inventory reads are permission-checked and bounded to a maximum of 100 rows.
// Tauri exposes these filters as individual command arguments for stable frontend invocation.
#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub async fn list_inventory_items(
    startup: State<'_, AppStartupState>,
    token: String,
    search: Option<String>,
    category: Option<String>,
    low_stock_only: bool,
    include_inactive: bool,
    limit: i64,
    offset: i64,
) -> Result<Vec<InventoryItemRecord>, AppError> {
    let token = Zeroizing::new(token);
    if !(1..=100).contains(&limit)
        || offset < 0
        || search.as_ref().is_some_and(|v| v.len() > 120)
        || category.as_ref().is_some_and(|v| v.len() > 80)
    {
        return Err(AppError::invalid_input());
    }
    let database = startup
        .database()
        .ok_or_else(AppError::database_unavailable)?;
    let mut operation = database.acquire_operation().await?;
    auth_service::require_permission(operation.connection(), &token, "inventory.read")
        .await
        .map_err(AppError::from_auth)?;
    let pattern = search
        .as_deref()
        .map(|v| format!("%{}%", v.trim()))
        .filter(|v| v != "%%");
    let rows = sqlx::query(
        "SELECT id, sku, barcode, name, category, brand, compatible_models, quantity_on_hand, reorder_level, cost_minor, sale_price_minor, is_active, EXISTS(SELECT 1 FROM inventory_movements WHERE inventory_item_id = inventory_items.id AND movement_type = 'opening') AS has_opening_movement, created_at_utc, updated_at_utc, version FROM inventory_items WHERE (? IS NULL OR sku LIKE ? COLLATE NOCASE OR barcode LIKE ? OR name LIKE ? COLLATE NOCASE OR brand LIKE ? COLLATE NOCASE) AND (? IS NULL OR category = ?) AND (? = 1 OR is_active = 1) AND (? = 0 OR quantity_on_hand <= reorder_level) ORDER BY name COLLATE NOCASE, sku LIMIT ? OFFSET ?"
    )
        .bind(pattern.as_deref())
        .bind(pattern.as_deref())
        .bind(pattern.as_deref())
        .bind(pattern.as_deref())
        .bind(pattern.as_deref())
        .bind(category.as_deref())
        .bind(category.as_deref())
        .bind(if include_inactive { 1_i64 } else { 0_i64 })
        .bind(if low_stock_only { 1_i64 } else { 0_i64 })
        .bind(limit)
        .bind(offset)
        .fetch_all(operation.connection())
        .await?;
    rows.into_iter()
        .map(inventory_item_from_row)
        .collect::<Result<Vec<_>, _>>()
        .map_err(AppError::from)
}

#[tauri::command]
pub async fn create_inventory_item(
    startup: State<'_, AppStartupState>,
    token: String,
    input: CreateInventoryItemInput,
) -> Result<InventoryItemRecord, AppError> {
    validate_inventory_fields(
        &input.sku,
        input.barcode.as_deref(),
        &input.name,
        &input.category,
        input.brand.as_deref(),
        input.compatible_models.as_deref(),
        input.reorder_level,
        input.cost_minor,
        input.sale_price_minor,
    )?;
    let token = Zeroizing::new(token);
    let database = startup
        .database()
        .ok_or_else(AppError::database_unavailable)?;
    let mut operation = database.acquire_operation().await?;
    let session =
        auth_service::require_permission(operation.connection(), &token, "inventory.manage")
            .await
            .map_err(AppError::from_auth)?;
    let id = new_customer_id()?;
    let mut tx = operation.connection().begin().await?;
    sqlx::query("INSERT INTO inventory_items (id, sku, barcode, name, category, brand, compatible_models, reorder_level, cost_minor, sale_price_minor) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)")
        .bind(&id).bind(input.sku.trim())
        .bind(input.barcode.as_deref().map(str::trim).filter(|v| !v.is_empty()))
        .bind(input.name.trim()).bind(input.category.trim())
        .bind(input.brand.as_deref().map(str::trim).filter(|v| !v.is_empty()))
        .bind(input.compatible_models.as_deref().map(str::trim).filter(|v| !v.is_empty()))
        .bind(input.reorder_level).bind(input.cost_minor).bind(input.sale_price_minor)
        .execute(&mut *tx).await?;
    auth_service::insert_audit(
        &mut tx,
        Some(&session.user.id),
        None,
        "inventory.item.create",
        "inventory_item",
        Some(&id),
        "success",
        None,
    )
    .await?;
    let row = sqlx::query(
        "SELECT id, sku, barcode, name, category, brand, compatible_models, quantity_on_hand, reorder_level, cost_minor, sale_price_minor, is_active, EXISTS(SELECT 1 FROM inventory_movements WHERE inventory_item_id = inventory_items.id AND movement_type = 'opening') AS has_opening_movement, created_at_utc, updated_at_utc, version FROM inventory_items WHERE id = ?"
    )
    .bind(&id)
    .fetch_one(&mut *tx)
    .await?;
    let item = inventory_item_from_row(row)?;
    tx.commit().await?;
    Ok(item)
}

#[tauri::command]
pub async fn update_inventory_item(
    startup: State<'_, AppStartupState>,
    token: String,
    input: UpdateInventoryItemInput,
) -> Result<InventoryItemRecord, AppError> {
    if input.item_id.len() != 36 || input.expected_version < 1 {
        return Err(AppError::invalid_input());
    }
    validate_inventory_fields(
        &input.sku,
        input.barcode.as_deref(),
        &input.name,
        &input.category,
        input.brand.as_deref(),
        input.compatible_models.as_deref(),
        input.reorder_level,
        input.cost_minor,
        input.sale_price_minor,
    )?;
    let token = Zeroizing::new(token);
    let database = startup
        .database()
        .ok_or_else(AppError::database_unavailable)?;
    let mut operation = database.acquire_operation().await?;
    let session =
        auth_service::require_permission(operation.connection(), &token, "inventory.manage")
            .await
            .map_err(AppError::from_auth)?;
    let mut tx = operation.connection().begin().await?;
    let result = sqlx::query("UPDATE inventory_items SET sku = ?, barcode = ?, name = ?, category = ?, brand = ?, compatible_models = ?, reorder_level = ?, cost_minor = ?, sale_price_minor = ?, updated_at_utc = strftime('%Y-%m-%dT%H:%M:%fZ', 'now'), version = version + 1 WHERE id = ? AND version = ? AND is_active = 1")
        .bind(input.sku.trim()).bind(input.barcode.as_deref().map(str::trim).filter(|v| !v.is_empty()))
        .bind(input.name.trim()).bind(input.category.trim())
        .bind(input.brand.as_deref().map(str::trim).filter(|v| !v.is_empty()))
        .bind(input.compatible_models.as_deref().map(str::trim).filter(|v| !v.is_empty()))
        .bind(input.reorder_level).bind(input.cost_minor).bind(input.sale_price_minor)
        .bind(&input.item_id).bind(input.expected_version).execute(&mut *tx).await?;
    if result.rows_affected() != 1 {
        tx.rollback().await?;
        return Err(AppError::invalid_input());
    }
    auth_service::insert_audit(
        &mut tx,
        Some(&session.user.id),
        None,
        "inventory.item.update",
        "inventory_item",
        Some(&input.item_id),
        "success",
        None,
    )
    .await?;
    let row = sqlx::query(
        "SELECT id, sku, barcode, name, category, brand, compatible_models, quantity_on_hand, reorder_level, cost_minor, sale_price_minor, is_active, EXISTS(SELECT 1 FROM inventory_movements WHERE inventory_item_id = inventory_items.id AND movement_type = 'opening') AS has_opening_movement, created_at_utc, updated_at_utc, version FROM inventory_items WHERE id = ?"
    )
    .bind(&input.item_id)
    .fetch_one(&mut *tx)
    .await?;
    let item = inventory_item_from_row(row)?;
    tx.commit().await?;
    Ok(item)
}

#[tauri::command]
pub async fn set_inventory_item_active(
    startup: State<'_, AppStartupState>,
    token: String,
    item_id: String,
    expected_version: i64,
    active: bool,
) -> Result<InventoryItemRecord, AppError> {
    if item_id.len() != 36 || expected_version < 1 {
        return Err(AppError::invalid_input());
    }
    let token = Zeroizing::new(token);
    let database = startup
        .database()
        .ok_or_else(AppError::database_unavailable)?;
    let mut operation = database.acquire_operation().await?;
    let session =
        auth_service::require_permission(operation.connection(), &token, "inventory.manage")
            .await
            .map_err(AppError::from_auth)?;
    let mut tx = operation.connection().begin().await?;
    let result = sqlx::query("UPDATE inventory_items SET is_active = ?, updated_at_utc = strftime('%Y-%m-%dT%H:%M:%fZ', 'now'), version = version + 1 WHERE id = ? AND version = ?")
        .bind(if active {1_i64} else {0_i64}).bind(&item_id).bind(expected_version).execute(&mut *tx).await?;
    if result.rows_affected() != 1 {
        tx.rollback().await?;
        return Err(AppError::invalid_input());
    }
    auth_service::insert_audit(
        &mut tx,
        Some(&session.user.id),
        None,
        if active {
            "inventory.item.activate"
        } else {
            "inventory.item.deactivate"
        },
        "inventory_item",
        Some(&item_id),
        "success",
        None,
    )
    .await?;
    let row = sqlx::query(
        "SELECT id, sku, barcode, name, category, brand, compatible_models, quantity_on_hand, reorder_level, cost_minor, sale_price_minor, is_active, EXISTS(SELECT 1 FROM inventory_movements WHERE inventory_item_id = inventory_items.id AND movement_type = 'opening') AS has_opening_movement, created_at_utc, updated_at_utc, version FROM inventory_items WHERE id = ?"
    )
    .bind(&item_id)
    .fetch_one(&mut *tx)
    .await?;
    let item = inventory_item_from_row(row)?;
    tx.commit().await?;
    Ok(item)
}

/// Append a stock movement. This first workflow intentionally excludes sale/repair consumption;
/// those must be posted by their eventual POS/repair transactions, not manually duplicated here.
#[tauri::command]
pub async fn record_inventory_movement(
    startup: State<'_, AppStartupState>,
    token: String,
    input: RecordInventoryMovementInput,
) -> Result<InventoryMovementRecord, AppError> {
    let allowed_type = matches!(
        input.movement_type.as_str(),
        "opening" | "purchase" | "return" | "adjustment"
    );
    let positive_type = matches!(
        input.movement_type.as_str(),
        "opening" | "purchase" | "return"
    );
    if input.inventory_item_id.len() != 36
        || input.quantity_delta == 0
        || !allowed_type
        || (positive_type && input.quantity_delta < 1)
        || input.unit_cost_minor.is_some_and(|v| v < 0)
        || input.note.as_deref().is_some_and(|v| v.len() > 1000)
    {
        return Err(AppError::invalid_input());
    }
    let token = Zeroizing::new(token);
    let database = startup
        .database()
        .ok_or_else(AppError::database_unavailable)?;
    let mut operation = database.acquire_operation().await?;
    let session =
        auth_service::require_permission(operation.connection(), &token, "inventory.manage")
            .await
            .map_err(AppError::from_auth)?;
    let mut tx = operation.connection().begin().await?;
    let item_active: Option<i64> =
        sqlx::query_scalar("SELECT is_active FROM inventory_items WHERE id = ?")
            .bind(&input.inventory_item_id)
            .fetch_optional(&mut *tx)
            .await?;
    if item_active != Some(1) {
        tx.rollback().await?;
        return Err(AppError::invalid_input());
    }
    // Give operators a stable validation error before the database-level CHECK constraint.
    // The constraint remains authoritative if concurrent stock changes race this check.
    let current_quantity: i64 =
        sqlx::query_scalar("SELECT quantity_on_hand FROM inventory_items WHERE id = ?")
            .bind(&input.inventory_item_id)
            .fetch_one(&mut *tx)
            .await?;
    if current_quantity
        .checked_add(input.quantity_delta)
        .is_none_or(|next| next < 0)
    {
        tx.rollback().await?;
        return Err(AppError::invalid_input());
    }
    // Opening stock is a one-time baseline, not a repeatable way to increase stock.
    if input.movement_type == "opening" {
        let already_initialized: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM inventory_movements WHERE inventory_item_id = ?)",
        )
        .bind(&input.inventory_item_id)
        .fetch_one(&mut *tx)
        .await?;
        if already_initialized {
            tx.rollback().await?;
            return Err(AppError::invalid_input());
        }
    }
    let movement_id = new_customer_id()?;
    // The schema trigger projects the delta onto quantity_on_hand. Its CHECK constraint
    // rejects any movement that would make stock negative, including concurrent requests.
    sqlx::query("INSERT INTO inventory_movements (id, inventory_item_id, quantity_delta, movement_type, unit_cost_minor, note, created_by_user_id) VALUES (?, ?, ?, ?, ?, ?, ?)")
        .bind(&movement_id).bind(&input.inventory_item_id).bind(input.quantity_delta)
        .bind(&input.movement_type).bind(input.unit_cost_minor)
        .bind(input.note.as_deref().map(str::trim).filter(|v| !v.is_empty()))
        .bind(&session.user.id).execute(&mut *tx).await?;
    auth_service::insert_audit(
        &mut tx,
        Some(&session.user.id),
        None,
        "inventory.movement.create",
        "inventory_item",
        Some(&input.inventory_item_id),
        "success",
        None,
    )
    .await?;
    let row = sqlx::query("SELECT id, inventory_item_id, quantity_delta, movement_type, reference_type, reference_id, unit_cost_minor, note, created_at_utc FROM inventory_movements WHERE id = ?")
        .bind(&movement_id).fetch_one(&mut *tx).await?;
    let movement = InventoryMovementRecord {
        id: row.try_get("id")?,
        inventory_item_id: row.try_get("inventory_item_id")?,
        quantity_delta: row.try_get("quantity_delta")?,
        movement_type: row.try_get("movement_type")?,
        reference_type: row.try_get("reference_type")?,
        reference_id: row.try_get("reference_id")?,
        unit_cost_minor: row.try_get("unit_cost_minor")?,
        note: row.try_get("note")?,
        created_at_utc: row.try_get("created_at_utc")?,
    };
    tx.commit().await?;
    Ok(movement)
}

/// Consume one inventory item for an active repair order.
/// The operation UUID is the idempotency key and is stored in the immutable movement ledger.
#[tauri::command]
pub async fn consume_repair_part(
    startup: State<'_, AppStartupState>,
    token: String,
    input: ConsumeRepairPartInput,
) -> Result<InventoryMovementRecord, AppError> {
    let uuid_bytes = input.operation_uuid.as_bytes();
    let valid_operation_uuid = uuid_bytes.len() == 36
        && uuid_bytes.iter().enumerate().all(|(index, byte)| {
            if matches!(index, 8 | 13 | 18 | 23) {
                *byte == b'-'
            } else {
                byte.is_ascii_hexdigit()
            }
        });
    if !valid_operation_uuid
        || input.repair_order_id.len() != 36
        || input.inventory_item_id.len() != 36
        || input.quantity <= 0
    {
        return Err(AppError::invalid_input());
    }

    let token = Zeroizing::new(token);
    let database = startup
        .database()
        .ok_or_else(AppError::database_unavailable)?;
    let mut operation = database.acquire_operation().await?;
    let session =
        auth_service::require_permission(operation.connection(), &token, "repairs.manage")
            .await
            .map_err(AppError::from_auth)?;
    auth_service::require_permission(operation.connection(), &token, "inventory.read")
        .await
        .map_err(AppError::from_auth)?;
    auth_service::require_permission(operation.connection(), &token, "inventory.manage")
        .await
        .map_err(AppError::from_auth)?;

    let mut tx = operation.connection().begin().await?;
    let note = format!("repair_order_id={}", input.repair_order_id);

    if let Some(row) = sqlx::query(
        "SELECT id, inventory_item_id, quantity_delta, movement_type, reference_type, reference_id, unit_cost_minor, note, created_at_utc FROM inventory_movements WHERE reference_type = 'repair_order_use' AND reference_id = ?",
    )
    .bind(&input.operation_uuid)
    .fetch_optional(&mut *tx)
    .await?
    {
        let movement = InventoryMovementRecord {
            id: row.try_get("id")?,
            inventory_item_id: row.try_get("inventory_item_id")?,
            quantity_delta: row.try_get("quantity_delta")?,
            movement_type: row.try_get("movement_type")?,
            reference_type: row.try_get("reference_type")?,
            reference_id: row.try_get("reference_id")?,
            unit_cost_minor: row.try_get("unit_cost_minor")?,
            note: row.try_get("note")?,
            created_at_utc: row.try_get("created_at_utc")?,
        };
        if movement.inventory_item_id != input.inventory_item_id
            || movement.quantity_delta != -input.quantity
            || movement.movement_type != "repair_use"
            || movement.note.as_deref() != Some(note.as_str())
        {
            tx.rollback().await?;
            return Err(AppError::invalid_input());
        }
        tx.commit().await?;
        return Ok(movement);
    }

    let repair_status: Option<String> =
        sqlx::query_scalar("SELECT status FROM repair_orders WHERE id = ?")
            .bind(&input.repair_order_id)
            .fetch_optional(&mut *tx)
            .await?;
    if repair_status.as_deref() != Some("in_repair") {
        tx.rollback().await?;
        return Err(AppError::invalid_input());
    }

    let item = sqlx::query(
        "SELECT is_active, quantity_on_hand, cost_minor FROM inventory_items WHERE id = ?",
    )
    .bind(&input.inventory_item_id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(item) = item else {
        tx.rollback().await?;
        return Err(AppError::invalid_input());
    };
    let is_active: i64 = item.try_get("is_active")?;
    let available: i64 = item.try_get("quantity_on_hand")?;
    let unit_cost_minor: i64 = item.try_get("cost_minor")?;
    if is_active != 1 || available < input.quantity {
        tx.rollback().await?;
        return Err(AppError::invalid_input());
    }

    let movement_id = new_customer_id()?;
    sqlx::query(
        "INSERT INTO inventory_movements (id, inventory_item_id, quantity_delta, movement_type, reference_type, reference_id, unit_cost_minor, note, created_by_user_id) VALUES (?, ?, ?, 'repair_use', 'repair_order_use', ?, ?, ?, ?)",
    )
    .bind(&movement_id)
    .bind(&input.inventory_item_id)
    .bind(-input.quantity)
    .bind(&input.operation_uuid)
    .bind(unit_cost_minor)
    .bind(&note)
    .bind(&session.user.id)
    .execute(&mut *tx)
    .await?;

    auth_service::insert_audit(
        &mut tx,
        Some(&session.user.id),
        None,
        "repair.part.consume",
        "repair_order",
        Some(&input.repair_order_id),
        "success",
        None,
    )
    .await?;

    let row = sqlx::query(
        "SELECT id, inventory_item_id, quantity_delta, movement_type, reference_type, reference_id, unit_cost_minor, note, created_at_utc FROM inventory_movements WHERE id = ?",
    )
    .bind(&movement_id)
    .fetch_one(&mut *tx)
    .await?;
    let movement = InventoryMovementRecord {
        id: row.try_get("id")?,
        inventory_item_id: row.try_get("inventory_item_id")?,
        quantity_delta: row.try_get("quantity_delta")?,
        movement_type: row.try_get("movement_type")?,
        reference_type: row.try_get("reference_type")?,
        reference_id: row.try_get("reference_id")?,
        unit_cost_minor: row.try_get("unit_cost_minor")?,
        note: row.try_get("note")?,
        created_at_utc: row.try_get("created_at_utc")?,
    };
    tx.commit().await?;
    Ok(movement)
}

#[tauri::command]
pub async fn list_inventory_movements(
    startup: State<'_, AppStartupState>,
    token: String,
    item_id: String,
    limit: i64,
    offset: i64,
) -> Result<Vec<InventoryMovementRecord>, AppError> {
    let token = Zeroizing::new(token);
    if item_id.len() != 36 || !(1..=100).contains(&limit) || offset < 0 {
        return Err(AppError::invalid_input());
    }
    let database = startup
        .database()
        .ok_or_else(AppError::database_unavailable)?;
    let mut operation = database.acquire_operation().await?;
    auth_service::require_permission(operation.connection(), &token, "inventory.read")
        .await
        .map_err(AppError::from_auth)?;
    let rows = sqlx::query("SELECT id, inventory_item_id, quantity_delta, movement_type, reference_type, reference_id, unit_cost_minor, note, created_at_utc FROM inventory_movements WHERE inventory_item_id = ? ORDER BY created_at_utc DESC, id DESC LIMIT ? OFFSET ?")
        .bind(item_id).bind(limit).bind(offset).fetch_all(operation.connection()).await?;
    rows.into_iter()
        .map(|row| {
            Ok(InventoryMovementRecord {
                id: row.try_get("id")?,
                inventory_item_id: row.try_get("inventory_item_id")?,
                quantity_delta: row.try_get("quantity_delta")?,
                movement_type: row.try_get("movement_type")?,
                reference_type: row.try_get("reference_type")?,
                reference_id: row.try_get("reference_id")?,
                unit_cost_minor: row.try_get("unit_cost_minor")?,
                note: row.try_get("note")?,
                created_at_utc: row.try_get("created_at_utc")?,
            })
        })
        .collect::<Result<Vec<_>, sqlx::Error>>()
        .map_err(AppError::from)
}

/// Lists stock-ledger consumption records attached to one repair order.
#[tauri::command]
pub async fn list_repair_part_usage(
    startup: State<'_, AppStartupState>,
    token: String,
    repair_order_id: String,
) -> Result<Vec<RepairPartUsageRecord>, AppError> {
    let token = Zeroizing::new(token);
    if repair_order_id.len() != 36 {
        return Err(AppError::invalid_input());
    }
    let database = startup
        .database()
        .ok_or_else(AppError::database_unavailable)?;
    let mut operation = database.acquire_operation().await?;
    auth_service::require_permission(operation.connection(), &token, "repairs.read")
        .await
        .map_err(AppError::from_auth)?;
    auth_service::require_permission(operation.connection(), &token, "inventory.read")
        .await
        .map_err(AppError::from_auth)?;

    let note = format!("repair_order_id={repair_order_id}");
    let rows = sqlx::query(
        "SELECT m.id, m.inventory_item_id, i.sku, i.name, -m.quantity_delta AS quantity, m.created_at_utc FROM inventory_movements m JOIN inventory_items i ON i.id=m.inventory_item_id WHERE m.movement_type='repair_use' AND m.reference_type='repair_order_use' AND m.note=? ORDER BY m.created_at_utc, m.id",
    )
    .bind(note)
    .fetch_all(operation.connection())
    .await?;

    rows.into_iter()
        .map(|row| {
            Ok(RepairPartUsageRecord {
                id: row.try_get("id")?,
                inventory_item_id: row.try_get("inventory_item_id")?,
                sku: row.try_get("sku")?,
                name: row.try_get("name")?,
                quantity: row.try_get("quantity")?,
                created_at_utc: row.try_get("created_at_utc")?,
            })
        })
        .collect::<Result<Vec<_>, sqlx::Error>>()
        .map_err(AppError::from)
}

#[cfg(test)]
mod customer_command_tests {
    use super::*;
    use crate::{app_error::AppErrorCode, database::DatabaseState};
    use sqlx::{migrate::Migrator, sqlite::SqlitePoolOptions};
    use tauri::Manager;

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
    fn customer_commands_use_isolated_database_and_enforce_lifecycle() {
        run(async {
            let pool = SqlitePoolOptions::new()
                .max_connections(1)
                .connect("sqlite::memory:")
                .await
                .expect("isolated in-memory database should open");
            MIGRATOR
                .run(&pool)
                .await
                .expect("all migrations should apply");

            let database = DatabaseState::from_test_pool(pool);
            let app = tauri::test::mock_app();
            assert!(app.manage(AppStartupState::ready(database)));
            let startup = app.state::<AppStartupState>();

            let session = bootstrap_super_admin(
                startup.clone(),
                "command-test-admin".to_owned(),
                "Command Test Admin".to_owned(),
                "test-only-password-with-sufficient-length".to_owned(),
                Some("customer-command-test".to_owned()),
            )
            .await
            .expect("first-run bootstrap should create the test administrator");
            assert!(session.user.is_super_admin);

            let created = create_customer(
                startup.clone(),
                session.token.clone(),
                CreateCustomerInput {
                    customer_number: "C-CMD-001".to_owned(),
                    full_name: "Command Test Customer".to_owned(),
                    phone: "0550000001".to_owned(),
                    email: Some("customer@example.test".to_owned()),
                    address: Some("Test address".to_owned()),
                    notes: Some("Created through command handler".to_owned()),
                },
            )
            .await
            .expect("customer command should persist a valid customer");
            assert_eq!(created.version, 1);
            assert!(!created.is_archived);

            let fetched = get_customer(startup.clone(), session.token.clone(), created.id.clone())
                .await
                .expect("get command should return the created customer");
            assert_eq!(fetched.customer_number, "C-CMD-001");

            let active = list_customers(startup.clone(), session.token.clone(), false, 50, 0)
                .await
                .expect("list command should return active customers");
            assert_eq!(active.len(), 1);
            assert_eq!(active[0].id, created.id);

            let updated = update_customer(
                startup.clone(),
                session.token.clone(),
                UpdateCustomerInput {
                    customer_id: created.id.clone(),
                    expected_version: created.version,
                    customer_number: "C-CMD-001".to_owned(),
                    full_name: "Updated Command Customer".to_owned(),
                    phone: "0550000002".to_owned(),
                    email: None,
                    address: None,
                    notes: None,
                },
            )
            .await
            .expect("optimistic update should succeed with the current version");
            assert_eq!(updated.version, 2);
            assert_eq!(updated.full_name, "Updated Command Customer");

            let stale = update_customer(
                startup.clone(),
                session.token.clone(),
                UpdateCustomerInput {
                    customer_id: created.id.clone(),
                    expected_version: created.version,
                    customer_number: "C-CMD-001".to_owned(),
                    full_name: "Stale Overwrite".to_owned(),
                    phone: "0550000003".to_owned(),
                    email: None,
                    address: None,
                    notes: None,
                },
            )
            .await
            .expect_err("stale updates must be rejected");
            assert_eq!(stale.code, AppErrorCode::InvalidInput);

            archive_customer(
                startup.clone(),
                session.token.clone(),
                created.id.clone(),
                updated.version,
            )
            .await
            .expect("archive command should soft-archive the customer");

            let active_after_archive =
                list_customers(startup.clone(), session.token.clone(), false, 50, 0)
                    .await
                    .expect("active list should remain readable");
            assert!(active_after_archive.is_empty());

            let archived = list_customers(startup.clone(), session.token.clone(), true, 50, 0)
                .await
                .expect("including archived should retain historical customer rows");
            assert_eq!(archived.len(), 1);
            assert!(archived[0].is_archived);
            assert_eq!(archived[0].version, 3);

            let unauthorized = list_customers(
                startup.clone(),
                "not-a-valid-session-token".to_owned(),
                false,
                50,
                0,
            )
            .await
            .expect_err("customer reads must reject unauthenticated callers");
            assert_eq!(unauthorized.code, AppErrorCode::InvalidSession);

            let audit_count: i64 = {
                let database = startup
                    .database()
                    .expect("test database should remain ready");
                let mut operation = database
                    .acquire_operation()
                    .await
                    .expect("test database should allow audit verification");
                sqlx::query_scalar(
                    "SELECT COUNT(*) FROM audit_events WHERE entity_type = 'customer' AND entity_id = ?",
                )
                .bind(&created.id)
                .fetch_one(operation.connection())
                .await
                .expect("audit events should be queryable")
            };
            assert_eq!(
                audit_count, 3,
                "create, update and archive commands must each append an audit event"
            );

            if let Some(database) = startup.database() {
                database.shutdown().await;
            }
        });
    }

    #[test]
    fn customer_command_validation_rejects_invalid_fields_before_persistence() {
        run(async {
            let pool = SqlitePoolOptions::new()
                .max_connections(1)
                .connect("sqlite::memory:")
                .await
                .expect("isolated in-memory database should open");
            MIGRATOR.run(&pool).await.expect("migrations should apply");
            let database = DatabaseState::from_test_pool(pool);
            let app = tauri::test::mock_app();
            assert!(app.manage(AppStartupState::ready(database)));
            let startup = app.state::<AppStartupState>();
            let session = bootstrap_super_admin(
                startup.clone(),
                "validation-admin".to_owned(),
                "Validation Admin".to_owned(),
                "test-only-password-with-sufficient-length".to_owned(),
                None,
            )
            .await
            .expect("test administrator should be created");

            let error = create_customer(
                startup.clone(),
                session.token,
                CreateCustomerInput {
                    customer_number: "C-INVALID".to_owned(),
                    full_name: "Invalid Phone".to_owned(),
                    phone: "x".to_owned(),
                    email: None,
                    address: None,
                    notes: None,
                },
            )
            .await
            .expect_err("invalid phone length must be rejected");
            assert_eq!(error.code, AppErrorCode::InvalidInput);

            if let Some(database) = startup.database() {
                let mut operation = database
                    .acquire_operation()
                    .await
                    .expect("test database should remain available");
                let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM customers")
                    .fetch_one(operation.connection())
                    .await
                    .expect("customer count should be queryable");
                assert_eq!(count, 0, "invalid input must not create a partial customer");
                drop(operation);
                database.shutdown().await;
            }
        });
    }

    #[test]
    fn device_and_repair_commands_enforce_ownership_versioning_and_status_history() {
        run(async {
            let pool = SqlitePoolOptions::new()
                .max_connections(1)
                .connect("sqlite::memory:")
                .await
                .expect("isolated in-memory database should open");
            MIGRATOR.run(&pool).await.expect("migrations should apply");
            let database = DatabaseState::from_test_pool(pool);
            let app = tauri::test::mock_app();
            assert!(app.manage(AppStartupState::ready(database)));
            let startup = app.state::<AppStartupState>();
            let session = bootstrap_super_admin(
                startup.clone(),
                "device-repair-admin".to_owned(),
                "Device Repair Admin".to_owned(),
                "test-only-password-with-sufficient-length".to_owned(),
                None,
            )
            .await
            .expect("test administrator should be created");

            let customer = create_customer(
                startup.clone(),
                session.token.clone(),
                CreateCustomerInput {
                    customer_number: "C-DR-001".to_owned(),
                    full_name: "Device Repair Customer".to_owned(),
                    phone: "0550000101".to_owned(),
                    email: None,
                    address: None,
                    notes: None,
                },
            )
            .await
            .expect("customer should be created");

            let device = create_device(
                startup.clone(),
                session.token.clone(),
                DeviceInput {
                    customer_id: customer.id.clone(),
                    device_type: "phone".to_owned(),
                    brand: "Samsung".to_owned(),
                    model: "Galaxy S".to_owned(),
                    serial_number: Some("SERIAL-DR-001".to_owned()),
                    imei: Some("12345678901234".to_owned()),
                    color: Some("Black".to_owned()),
                    notes: None,
                },
            )
            .await
            .expect("device should be created for its customer");
            assert_eq!(device.version, 1);

            let listed_devices = list_devices(
                startup.clone(),
                session.token.clone(),
                Some(customer.id.clone()),
                50,
                0,
            )
            .await
            .expect("customer devices should be listed");
            assert_eq!(listed_devices.len(), 1);
            assert_eq!(listed_devices[0].id, device.id);

            let updated_device = update_device(
                startup.clone(),
                session.token.clone(),
                UpdateDeviceInput {
                    device_id: device.id.clone(),
                    expected_version: device.version,
                    customer_id: customer.id.clone(),
                    device_type: "phone".to_owned(),
                    brand: "Samsung".to_owned(),
                    model: "Galaxy S Updated".to_owned(),
                    serial_number: device.serial_number.clone(),
                    imei: device.imei.clone(),
                    color: device.color.clone(),
                    notes: Some("Updated in isolated test".to_owned()),
                },
            )
            .await
            .expect("device update should accept the current version");
            assert_eq!(updated_device.version, 2);

            let other_customer = create_customer(
                startup.clone(),
                session.token.clone(),
                CreateCustomerInput {
                    customer_number: "C-DR-002".to_owned(),
                    full_name: "Other Device Owner".to_owned(),
                    phone: "0550000102".to_owned(),
                    email: None,
                    address: None,
                    notes: None,
                },
            )
            .await
            .expect("second customer should be created");
            let other_device = create_device(
                startup.clone(),
                session.token.clone(),
                DeviceInput {
                    customer_id: other_customer.id.clone(),
                    device_type: "phone".to_owned(),
                    brand: "Apple".to_owned(),
                    model: "iPhone Test".to_owned(),
                    serial_number: None,
                    imei: None,
                    color: None,
                    notes: None,
                },
            )
            .await
            .expect("second customer's device should be created");

            let mismatched_owner = create_repair_order(
                startup.clone(),
                session.token.clone(),
                CreateRepairOrderInput {
                    job_number: "R-DR-BAD".to_owned(),
                    customer_id: customer.id.clone(),
                    device_id: other_device.id.clone(),
                    problem_description: "Must reject mismatched ownership".to_owned(),
                    promised_at_utc: None,
                    estimated_cost_minor: None,
                },
            )
            .await
            .expect_err("repair order must reject a device owned by another customer");
            assert_eq!(mismatched_owner.code, AppErrorCode::InvalidInput);

            let repair = create_repair_order(
                startup.clone(),
                session.token.clone(),
                CreateRepairOrderInput {
                    job_number: "R-DR-001".to_owned(),
                    customer_id: customer.id.clone(),
                    device_id: device.id.clone(),
                    problem_description: "Charging port does not work".to_owned(),
                    promised_at_utc: None,
                    estimated_cost_minor: Some(250000),
                },
            )
            .await
            .expect("repair order should be created for the device owner");
            assert_eq!(repair.status, "received");
            assert_eq!(repair.version, 1);

            let repairs = list_repair_orders(
                startup.clone(),
                session.token.clone(),
                Some("received".to_owned()),
                Some(customer.id.clone()),
                50,
                0,
            )
            .await
            .expect("repair orders should be filterable by status and customer");
            assert_eq!(repairs.len(), 1);
            assert_eq!(repairs[0].id, repair.id);

            let details = update_repair_details(
                startup.clone(),
                session.token.clone(),
                UpdateRepairDetailsInput {
                    repair_order_id: repair.id.clone(),
                    expected_version: repair.version,
                    diagnosis: Some("Charging connector damaged".to_owned()),
                    repair_notes: Some("Inspect connector and board".to_owned()),
                    estimated_cost_minor: Some(250000),
                    final_cost_minor: None,
                },
            )
            .await
            .expect("repair details should update with the current version");
            assert_eq!(details.version, 2);
            assert_eq!(
                details.diagnosis.as_deref(),
                Some("Charging connector damaged")
            );

            let diagnosing = transition_repair_status(
                startup.clone(),
                session.token.clone(),
                repair.id.clone(),
                details.version,
                "diagnosing".to_owned(),
                Some("Initial inspection".to_owned()),
            )
            .await
            .expect("received repair should transition to diagnosing");
            assert_eq!(diagnosing.status, "diagnosing");
            assert_eq!(diagnosing.version, 3);

            let stale_transition = transition_repair_status(
                startup.clone(),
                session.token.clone(),
                repair.id.clone(),
                details.version,
                "waiting_approval".to_owned(),
                None,
            )
            .await
            .expect_err("stale repair status transitions must be rejected");
            assert_eq!(stale_transition.code, AppErrorCode::InvalidInput);

            let history_count: i64 = {
                let database = startup.database().expect("test database should be ready");
                let mut operation = database
                    .acquire_operation()
                    .await
                    .expect("test database should allow history verification");
                sqlx::query_scalar(
                    "SELECT COUNT(*) FROM repair_order_status_history WHERE repair_order_id = ?",
                )
                .bind(&repair.id)
                .fetch_one(operation.connection())
                .await
                .expect("repair history should be queryable")
            };
            assert_eq!(
                history_count, 2,
                "creation and transition must both be recorded"
            );

            if let Some(database) = startup.database() {
                database.shutdown().await;
            }
        });
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DeviceRecord {
    pub id: String,
    pub customer_id: String,
    pub device_type: String,
    pub brand: String,
    pub model: String,
    pub serial_number: Option<String>,
    pub imei: Option<String>,
    pub color: Option<String>,
    pub notes: Option<String>,
    pub created_at_utc: String,
    pub updated_at_utc: String,
    pub version: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct DeviceInput {
    pub customer_id: String,
    pub device_type: String,
    pub brand: String,
    pub model: String,
    pub serial_number: Option<String>,
    pub imei: Option<String>,
    pub color: Option<String>,
    pub notes: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct UpdateDeviceInput {
    pub device_id: String,
    pub expected_version: i64,
    pub customer_id: String,
    pub device_type: String,
    pub brand: String,
    pub model: String,
    pub serial_number: Option<String>,
    pub imei: Option<String>,
    pub color: Option<String>,
    pub notes: Option<String>,
}

fn device_from_row(row: sqlx::sqlite::SqliteRow) -> Result<DeviceRecord, sqlx::Error> {
    Ok(DeviceRecord {
        id: row.try_get("id")?,
        customer_id: row.try_get("customer_id")?,
        device_type: row.try_get("device_type")?,
        brand: row.try_get("brand")?,
        model: row.try_get("model")?,
        serial_number: row.try_get("serial_number")?,
        imei: row.try_get("imei")?,
        color: row.try_get("color")?,
        notes: row.try_get("notes")?,
        created_at_utc: row.try_get("created_at_utc")?,
        updated_at_utc: row.try_get("updated_at_utc")?,
        version: row.try_get("version")?,
    })
}

fn validate_device_fields(input: &DeviceInput) -> Result<(), AppError> {
    let optional_valid = |value: Option<&str>, max: usize| {
        value.is_none_or(|item| item.trim().is_empty() || item.len() <= max)
    };
    if input.customer_id.len() != 36
        || !matches!(input.device_type.as_str(), "phone" | "tablet" | "other")
        || !(1..=80).contains(&input.brand.trim().len())
        || !(1..=120).contains(&input.model.trim().len())
        || !optional_valid(input.serial_number.as_deref(), 120)
        || !optional_valid(input.imei.as_deref(), 16)
        || input
            .imei
            .as_deref()
            .is_some_and(|v| !v.trim().is_empty() && !(14..=16).contains(&v.trim().len()))
        || !optional_valid(input.color.as_deref(), 40)
        || !optional_valid(input.notes.as_deref(), 2000)
    {
        return Err(AppError::invalid_input());
    }
    Ok(())
}

const DEVICE_SELECT_BY_ID: &str = "SELECT id, customer_id, device_type, brand, model, serial_number, imei, color, notes, created_at_utc, updated_at_utc, version FROM devices WHERE id = ?";
const DEVICE_LIST_QUERY: &str = "SELECT id, customer_id, device_type, brand, model, serial_number, imei, color, notes, created_at_utc, updated_at_utc, version FROM devices WHERE (? IS NULL OR customer_id = ?) ORDER BY created_at_utc DESC LIMIT ? OFFSET ?";

#[tauri::command]
pub async fn list_devices(
    startup: State<'_, AppStartupState>,
    token: String,
    customer_id: Option<String>,
    limit: i64,
    offset: i64,
) -> Result<Vec<DeviceRecord>, AppError> {
    let token = Zeroizing::new(token);
    if !(1..=100).contains(&limit)
        || offset < 0
        || customer_id.as_ref().is_some_and(|id| id.len() != 36)
    {
        return Err(AppError::invalid_input());
    }
    let database = startup
        .database()
        .ok_or_else(AppError::database_unavailable)?;
    let mut operation = database.acquire_operation().await?;
    auth_service::require_permission(operation.connection(), &token, "devices.read")
        .await
        .map_err(AppError::from_auth)?;
    let rows = sqlx::query(DEVICE_LIST_QUERY)
        .bind(customer_id.as_deref())
        .bind(customer_id.as_deref())
        .bind(limit)
        .bind(offset)
        .fetch_all(operation.connection())
        .await?;
    rows.into_iter()
        .map(device_from_row)
        .collect::<Result<Vec<_>, _>>()
        .map_err(AppError::from)
}

#[tauri::command]
pub async fn create_device(
    startup: State<'_, AppStartupState>,
    token: String,
    input: DeviceInput,
) -> Result<DeviceRecord, AppError> {
    validate_device_fields(&input)?;
    let token = Zeroizing::new(token);
    let database = startup
        .database()
        .ok_or_else(AppError::database_unavailable)?;
    let mut operation = database.acquire_operation().await?;
    let session = auth_service::require_permission(operation.connection(), &token, "devices.write")
        .await
        .map_err(AppError::from_auth)?;
    let id = new_customer_id()?;
    let mut tx = operation.connection().begin().await?;
    sqlx::query("INSERT INTO devices (id, customer_id, device_type, brand, model, serial_number, imei, color, notes) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)")
        .bind(&id).bind(&input.customer_id).bind(&input.device_type)
        .bind(input.brand.trim()).bind(input.model.trim())
        .bind(input.serial_number.as_deref().map(str::trim).filter(|v| !v.is_empty()))
        .bind(input.imei.as_deref().map(str::trim).filter(|v| !v.is_empty()))
        .bind(input.color.as_deref().map(str::trim).filter(|v| !v.is_empty()))
        .bind(input.notes.as_deref().map(str::trim).filter(|v| !v.is_empty()))
        .execute(&mut *tx).await?;
    auth_service::insert_audit(
        &mut tx,
        Some(&session.user.id),
        None,
        "device.create",
        "device",
        Some(&id),
        "success",
        None,
    )
    .await?;
    let row = sqlx::query(DEVICE_SELECT_BY_ID)
        .bind(&id)
        .fetch_one(&mut *tx)
        .await?;
    let device = device_from_row(row)?;
    tx.commit().await?;
    Ok(device)
}

#[tauri::command]
pub async fn update_device(
    startup: State<'_, AppStartupState>,
    token: String,
    input: UpdateDeviceInput,
) -> Result<DeviceRecord, AppError> {
    if input.device_id.len() != 36 || input.expected_version < 1 {
        return Err(AppError::invalid_input());
    }
    let fields = DeviceInput {
        customer_id: input.customer_id.clone(),
        device_type: input.device_type.clone(),
        brand: input.brand.clone(),
        model: input.model.clone(),
        serial_number: input.serial_number.clone(),
        imei: input.imei.clone(),
        color: input.color.clone(),
        notes: input.notes.clone(),
    };
    validate_device_fields(&fields)?;
    let token = Zeroizing::new(token);
    let database = startup
        .database()
        .ok_or_else(AppError::database_unavailable)?;
    let mut operation = database.acquire_operation().await?;
    let session = auth_service::require_permission(operation.connection(), &token, "devices.write")
        .await
        .map_err(AppError::from_auth)?;
    let mut tx = operation.connection().begin().await?;
    let result = sqlx::query("UPDATE devices SET customer_id = ?, device_type = ?, brand = ?, model = ?, serial_number = ?, imei = ?, color = ?, notes = ?, updated_at_utc = strftime('%Y-%m-%dT%H:%M:%fZ', 'now'), version = version + 1 WHERE id = ? AND version = ?")
        .bind(&fields.customer_id).bind(&fields.device_type).bind(fields.brand.trim()).bind(fields.model.trim())
        .bind(fields.serial_number.as_deref().map(str::trim).filter(|v| !v.is_empty()))
        .bind(fields.imei.as_deref().map(str::trim).filter(|v| !v.is_empty()))
        .bind(fields.color.as_deref().map(str::trim).filter(|v| !v.is_empty()))
        .bind(fields.notes.as_deref().map(str::trim).filter(|v| !v.is_empty()))
        .bind(&input.device_id).bind(input.expected_version).execute(&mut *tx).await?;
    if result.rows_affected() != 1 {
        tx.rollback().await?;
        return Err(AppError::invalid_input());
    }
    auth_service::insert_audit(
        &mut tx,
        Some(&session.user.id),
        None,
        "device.update",
        "device",
        Some(&input.device_id),
        "success",
        None,
    )
    .await?;
    let row = sqlx::query(DEVICE_SELECT_BY_ID)
        .bind(&input.device_id)
        .fetch_one(&mut *tx)
        .await?;
    let device = device_from_row(row)?;
    tx.commit().await?;
    Ok(device)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RepairOrderRecord {
    pub id: String,
    pub job_number: String,
    pub customer_id: String,
    pub device_id: String,
    pub customer_name: String,
    pub device_label: String,
    pub problem_description: String,
    pub diagnosis: Option<String>,
    pub repair_notes: Option<String>,
    pub status: String,
    pub estimated_cost_minor: Option<i64>,
    pub final_cost_minor: Option<i64>,
    pub received_at_utc: String,
    pub promised_at_utc: Option<String>,
    pub completed_at_utc: Option<String>,
    pub delivered_at_utc: Option<String>,
    pub created_at_utc: String,
    pub updated_at_utc: String,
    pub version: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct CreateRepairOrderInput {
    pub job_number: String,
    pub customer_id: String,
    pub device_id: String,
    pub problem_description: String,
    pub promised_at_utc: Option<String>,
    pub estimated_cost_minor: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct UpdateRepairDetailsInput {
    pub repair_order_id: String,
    pub expected_version: i64,
    pub diagnosis: Option<String>,
    pub repair_notes: Option<String>,
    pub estimated_cost_minor: Option<i64>,
    pub final_cost_minor: Option<i64>,
}

fn repair_from_row(row: sqlx::sqlite::SqliteRow) -> Result<RepairOrderRecord, sqlx::Error> {
    Ok(RepairOrderRecord {
        id: row.try_get("id")?,
        job_number: row.try_get("job_number")?,
        customer_id: row.try_get("customer_id")?,
        device_id: row.try_get("device_id")?,
        customer_name: row.try_get("customer_name")?,
        device_label: row.try_get("device_label")?,
        problem_description: row.try_get("problem_description")?,
        diagnosis: row.try_get("diagnosis")?,
        repair_notes: row.try_get("repair_notes")?,
        status: row.try_get("status")?,
        estimated_cost_minor: row.try_get("estimated_cost_minor")?,
        final_cost_minor: row.try_get("final_cost_minor")?,
        received_at_utc: row.try_get("received_at_utc")?,
        promised_at_utc: row.try_get("promised_at_utc")?,
        completed_at_utc: row.try_get("completed_at_utc")?,
        delivered_at_utc: row.try_get("delivered_at_utc")?,
        created_at_utc: row.try_get("created_at_utc")?,
        updated_at_utc: row.try_get("updated_at_utc")?,
        version: row.try_get("version")?,
    })
}

const REPAIR_SELECT_BY_ID: &str = "SELECT r.id, r.job_number, r.customer_id, r.device_id, c.full_name AS customer_name, d.brand || ' ' || d.model AS device_label, r.problem_description, r.diagnosis, r.repair_notes, r.status, r.estimated_cost_minor, r.final_cost_minor, r.received_at_utc, r.promised_at_utc, r.completed_at_utc, r.delivered_at_utc, r.created_at_utc, r.updated_at_utc, r.version FROM repair_orders r JOIN customers c ON c.id = r.customer_id JOIN devices d ON d.id = r.device_id WHERE r.id = ?";
const REPAIR_LIST_QUERY: &str = "SELECT r.id, r.job_number, r.customer_id, r.device_id, c.full_name AS customer_name, d.brand || ' ' || d.model AS device_label, r.problem_description, r.diagnosis, r.repair_notes, r.status, r.estimated_cost_minor, r.final_cost_minor, r.received_at_utc, r.promised_at_utc, r.completed_at_utc, r.delivered_at_utc, r.created_at_utc, r.updated_at_utc, r.version FROM repair_orders r JOIN customers c ON c.id = r.customer_id JOIN devices d ON d.id = r.device_id WHERE (? IS NULL OR r.status = ?) AND (? IS NULL OR r.customer_id = ?) ORDER BY r.received_at_utc DESC LIMIT ? OFFSET ?";

#[tauri::command]
pub async fn list_repair_orders(
    startup: State<'_, AppStartupState>,
    token: String,
    status: Option<String>,
    customer_id: Option<String>,
    limit: i64,
    offset: i64,
) -> Result<Vec<RepairOrderRecord>, AppError> {
    let token = Zeroizing::new(token);
    if !(1..=100).contains(&limit)
        || offset < 0
        || status.as_ref().is_some_and(|s| !valid_repair_status(s))
        || customer_id.as_ref().is_some_and(|id| id.len() != 36)
    {
        return Err(AppError::invalid_input());
    }
    let database = startup
        .database()
        .ok_or_else(AppError::database_unavailable)?;
    let mut operation = database.acquire_operation().await?;
    auth_service::require_permission(operation.connection(), &token, "repairs.read")
        .await
        .map_err(AppError::from_auth)?;
    let rows = sqlx::query(REPAIR_LIST_QUERY)
        .bind(status.as_deref())
        .bind(status.as_deref())
        .bind(customer_id.as_deref())
        .bind(customer_id.as_deref())
        .bind(limit)
        .bind(offset)
        .fetch_all(operation.connection())
        .await?;
    rows.into_iter()
        .map(repair_from_row)
        .collect::<Result<Vec<_>, _>>()
        .map_err(AppError::from)
}

#[tauri::command]
pub async fn create_repair_order(
    startup: State<'_, AppStartupState>,
    token: String,
    input: CreateRepairOrderInput,
) -> Result<RepairOrderRecord, AppError> {
    if input.job_number.trim().is_empty()
        || input.job_number.trim().len() > 32
        || input.customer_id.len() != 36
        || input.device_id.len() != 36
        || !(1..=4000).contains(&input.problem_description.trim().len())
        || input.estimated_cost_minor.is_some_and(|v| v < 0)
    {
        return Err(AppError::invalid_input());
    }
    let token = Zeroizing::new(token);
    let database = startup
        .database()
        .ok_or_else(AppError::database_unavailable)?;
    let mut operation = database.acquire_operation().await?;
    let session =
        auth_service::require_permission(operation.connection(), &token, "repairs.manage")
            .await
            .map_err(AppError::from_auth)?;
    let mut tx = operation.connection().begin().await?;
    let device_customer_id: Option<String> =
        sqlx::query_scalar("SELECT customer_id FROM devices WHERE id = ?")
            .bind(&input.device_id)
            .fetch_optional(&mut *tx)
            .await?;
    if device_customer_id.as_deref() != Some(input.customer_id.as_str()) {
        tx.rollback().await?;
        return Err(AppError::invalid_input());
    }
    let id = new_customer_id()?;
    sqlx::query("INSERT INTO repair_orders (id, job_number, customer_id, device_id, problem_description, estimated_cost_minor, promised_at_utc, created_by_user_id) VALUES (?, ?, ?, ?, ?, ?, ?, ?)")
        .bind(&id).bind(input.job_number.trim()).bind(&input.customer_id).bind(&input.device_id)
        .bind(input.problem_description.trim()).bind(input.estimated_cost_minor)
        .bind(input.promised_at_utc.as_deref()).bind(&session.user.id).execute(&mut *tx).await?;
    let history_id = new_customer_id()?;
    sqlx::query("INSERT INTO repair_order_status_history (id, repair_order_id, previous_status, new_status, changed_by_user_id, note) VALUES (?, ?, NULL, 'received', ?, 'Repair order created')")
        .bind(history_id).bind(&id).bind(&session.user.id).execute(&mut *tx).await?;
    auth_service::insert_audit(
        &mut tx,
        Some(&session.user.id),
        None,
        "repair.create",
        "repair_order",
        Some(&id),
        "success",
        None,
    )
    .await?;
    let row = sqlx::query(REPAIR_SELECT_BY_ID)
        .bind(&id)
        .fetch_one(&mut *tx)
        .await?;
    let repair = repair_from_row(row)?;
    tx.commit().await?;
    Ok(repair)
}

#[tauri::command]
pub async fn update_repair_details(
    startup: State<'_, AppStartupState>,
    token: String,
    input: UpdateRepairDetailsInput,
) -> Result<RepairOrderRecord, AppError> {
    if input.repair_order_id.len() != 36
        || input.expected_version < 1
        || input.diagnosis.as_deref().is_some_and(|v| v.len() > 4000)
        || input
            .repair_notes
            .as_deref()
            .is_some_and(|v| v.len() > 4000)
        || input.estimated_cost_minor.is_some_and(|v| v < 0)
        || input.final_cost_minor.is_some_and(|v| v < 0)
    {
        return Err(AppError::invalid_input());
    }
    let token = Zeroizing::new(token);
    let database = startup
        .database()
        .ok_or_else(AppError::database_unavailable)?;
    let mut operation = database.acquire_operation().await?;
    let session =
        auth_service::require_permission(operation.connection(), &token, "repairs.manage")
            .await
            .map_err(AppError::from_auth)?;
    let mut tx = operation.connection().begin().await?;
    let result = sqlx::query("UPDATE repair_orders SET diagnosis = ?, repair_notes = ?, estimated_cost_minor = ?, final_cost_minor = ?, updated_at_utc = strftime('%Y-%m-%dT%H:%M:%fZ', 'now'), version = version + 1 WHERE id = ? AND version = ? AND status NOT IN ('delivered', 'cancelled')")
        .bind(input.diagnosis.as_deref().map(str::trim).filter(|v| !v.is_empty()))
        .bind(input.repair_notes.as_deref().map(str::trim).filter(|v| !v.is_empty()))
        .bind(input.estimated_cost_minor).bind(input.final_cost_minor)
        .bind(&input.repair_order_id).bind(input.expected_version).execute(&mut *tx).await?;
    if result.rows_affected() != 1 {
        tx.rollback().await?;
        return Err(AppError::invalid_input());
    }
    auth_service::insert_audit(
        &mut tx,
        Some(&session.user.id),
        None,
        "repair.details.update",
        "repair_order",
        Some(&input.repair_order_id),
        "success",
        None,
    )
    .await?;
    let row = sqlx::query(REPAIR_SELECT_BY_ID)
        .bind(&input.repair_order_id)
        .fetch_one(&mut *tx)
        .await?;
    let repair = repair_from_row(row)?;
    tx.commit().await?;
    Ok(repair)
}

fn valid_repair_status(status: &str) -> bool {
    matches!(
        status,
        "received"
            | "diagnosing"
            | "waiting_approval"
            | "waiting_parts"
            | "in_repair"
            | "ready"
            | "delivered"
            | "cancelled"
    )
}

fn allowed_repair_transition(previous: &str, next: &str) -> bool {
    match previous {
        "received" => matches!(next, "diagnosing" | "waiting_approval" | "cancelled"),
        "diagnosing" => matches!(
            next,
            "waiting_approval" | "waiting_parts" | "in_repair" | "cancelled"
        ),
        "waiting_approval" => matches!(next, "waiting_parts" | "in_repair" | "cancelled"),
        "waiting_parts" => matches!(next, "in_repair" | "cancelled"),
        "in_repair" => matches!(next, "waiting_parts" | "ready" | "cancelled"),
        "ready" => matches!(next, "in_repair" | "delivered"),
        _ => false,
    }
}

#[tauri::command]
pub async fn transition_repair_status(
    startup: State<'_, AppStartupState>,
    token: String,
    repair_order_id: String,
    expected_version: i64,
    new_status: String,
    note: Option<String>,
) -> Result<RepairOrderRecord, AppError> {
    if repair_order_id.len() != 36
        || expected_version < 1
        || !valid_repair_status(&new_status)
        || note.as_deref().is_some_and(|v| v.len() > 1000)
    {
        return Err(AppError::invalid_input());
    }
    let token = Zeroizing::new(token);
    let database = startup
        .database()
        .ok_or_else(AppError::database_unavailable)?;
    let mut operation = database.acquire_operation().await?;
    let session =
        auth_service::require_permission(operation.connection(), &token, "repairs.manage")
            .await
            .map_err(AppError::from_auth)?;
    let mut tx = operation.connection().begin().await?;
    let current: String =
        sqlx::query_scalar("SELECT status FROM repair_orders WHERE id = ? AND version = ?")
            .bind(&repair_order_id)
            .bind(expected_version)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or_else(AppError::invalid_input)?;
    if !allowed_repair_transition(&current, &new_status) {
        tx.rollback().await?;
        return Err(AppError::invalid_input());
    }
    let result = sqlx::query("UPDATE repair_orders SET status = ?, completed_at_utc = CASE WHEN ? = 'ready' THEN strftime('%Y-%m-%dT%H:%M:%fZ', 'now') WHEN ? = 'in_repair' THEN NULL ELSE completed_at_utc END, delivered_at_utc = CASE WHEN ? = 'delivered' THEN strftime('%Y-%m-%dT%H:%M:%fZ', 'now') ELSE delivered_at_utc END, updated_at_utc = strftime('%Y-%m-%dT%H:%M:%fZ', 'now'), version = version + 1 WHERE id = ? AND version = ?")
        .bind(&new_status).bind(&new_status).bind(&new_status).bind(&new_status)
        .bind(&repair_order_id).bind(expected_version).execute(&mut *tx).await?;
    if result.rows_affected() != 1 {
        tx.rollback().await?;
        return Err(AppError::invalid_input());
    }
    let history_id = new_customer_id()?;
    sqlx::query("INSERT INTO repair_order_status_history (id, repair_order_id, previous_status, new_status, note, changed_by_user_id) VALUES (?, ?, ?, ?, ?, ?)")
        .bind(history_id).bind(&repair_order_id).bind(&current).bind(&new_status)
        .bind(note.as_deref().map(str::trim).filter(|v| !v.is_empty())).bind(&session.user.id)
        .execute(&mut *tx).await?;
    auth_service::insert_audit(
        &mut tx,
        Some(&session.user.id),
        None,
        "repair.status.transition",
        "repair_order",
        Some(&repair_order_id),
        "success",
        None,
    )
    .await?;
    let row = sqlx::query(REPAIR_SELECT_BY_ID)
        .bind(&repair_order_id)
        .fetch_one(&mut *tx)
        .await?;
    let repair = repair_from_row(row)?;
    tx.commit().await?;
    Ok(repair)
}

#[cfg(test)]
mod inventory_command_tests {
    use super::*;
    use crate::{app_error::AppErrorCode, database::DatabaseState};
    use sqlx::{migrate::Migrator, sqlite::SqlitePoolOptions};
    use tauri::Manager;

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
    fn inventory_mutation_commands_deny_technician_on_direct_invocation() {
        run(async {
            let pool = SqlitePoolOptions::new()
                .max_connections(1)
                .connect("sqlite::memory:")
                .await
                .expect("isolated in-memory database should open");
            MIGRATOR.run(&pool).await.expect("migrations should apply");
            let database = DatabaseState::from_test_pool(pool);
            let app = tauri::test::mock_app();
            assert!(app.manage(AppStartupState::ready(database)));
            let startup = app.state::<AppStartupState>();

            let owner = bootstrap_super_admin(
                startup.clone(),
                "inventory-rbac-owner".to_owned(),
                "Inventory RBAC Owner".to_owned(),
                "test-only-password-with-sufficient-length".to_owned(),
                None,
            )
            .await
            .expect("test Super Admin should be created");

            create_employee(
                startup.clone(),
                owner.token.clone(),
                "inventory-rbac-technician".to_owned(),
                "Inventory RBAC Technician".to_owned(),
                "technician-test-password-with-sufficient-length".to_owned(),
                "technician".to_owned(),
            )
            .await
            .expect("technician should be created");

            let technician = login(
                startup.clone(),
                "inventory-rbac-technician".to_owned(),
                "technician-test-password-with-sufficient-length".to_owned(),
                None,
            )
            .await
            .expect("technician should be able to sign in");

            // Invoke the registered command handler directly, bypassing the UI.
            // Authorization must be enforced by the backend command itself.
            let denied = create_inventory_item(
                startup.clone(),
                technician.token.clone(),
                CreateInventoryItemInput {
                    sku: "RBAC-DENIED-001".to_owned(),
                    barcode: None,
                    name: "Must not be created".to_owned(),
                    category: "Test".to_owned(),
                    brand: None,
                    compatible_models: None,
                    reorder_level: 0,
                    cost_minor: 100,
                    sale_price_minor: 200,
                },
            )
            .await
            .expect_err("technician must not create inventory by direct command invocation");
            assert_eq!(denied.code, AppErrorCode::PermissionDenied);

            let readable = list_inventory_items(
                startup.clone(),
                technician.token,
                None,
                None,
                false,
                false,
                50,
                0,
            )
            .await
            .expect("technician should retain the inventory.read permission");
            assert!(
                readable.is_empty(),
                "a denied direct mutation must not persist an inventory item"
            );

            if let Some(database) = startup.database() {
                database.shutdown().await;
            }
        });
    }

    #[test]
    fn inventory_commands_preserve_ledger_and_reject_negative_stock() {
        run(async {
            let pool = SqlitePoolOptions::new()
                .max_connections(1)
                .connect("sqlite::memory:")
                .await
                .expect("isolated in-memory database should open");
            MIGRATOR.run(&pool).await.expect("migrations should apply");
            let database = DatabaseState::from_test_pool(pool);
            let app = tauri::test::mock_app();
            assert!(app.manage(AppStartupState::ready(database)));
            let startup = app.state::<AppStartupState>();
            let session = bootstrap_super_admin(
                startup.clone(),
                "inventory-test-admin".to_owned(),
                "Inventory Test Admin".to_owned(),
                "test-only-password-with-sufficient-length".to_owned(),
                None,
            )
            .await
            .expect("test super admin should be created");

            let item = create_inventory_item(
                startup.clone(),
                session.token.clone(),
                CreateInventoryItemInput {
                    sku: "ACC-001".to_owned(),
                    barcode: Some("123456789012".to_owned()),
                    name: "USB-C Cable".to_owned(),
                    category: "Cables".to_owned(),
                    brand: Some("Test".to_owned()),
                    compatible_models: None,
                    reorder_level: 2,
                    cost_minor: 15000,
                    sale_price_minor: 25000,
                },
            )
            .await
            .expect("valid inventory item should be created");
            assert_eq!(item.quantity_on_hand, 0);
            assert_eq!(item.version, 1);

            let opened = record_inventory_movement(
                startup.clone(),
                session.token.clone(),
                RecordInventoryMovementInput {
                    inventory_item_id: item.id.clone(),
                    quantity_delta: 5,
                    movement_type: "opening".to_owned(),
                    unit_cost_minor: Some(15000),
                    note: Some("Initial count".to_owned()),
                },
            )
            .await
            .expect("opening stock should be posted");
            assert_eq!(opened.quantity_delta, 5);

            let duplicate_opening = record_inventory_movement(
                startup.clone(),
                session.token.clone(),
                RecordInventoryMovementInput {
                    inventory_item_id: item.id.clone(),
                    quantity_delta: 10,
                    movement_type: "opening".to_owned(),
                    unit_cost_minor: Some(15000),
                    note: Some("Duplicate baseline must be rejected".to_owned()),
                },
            )
            .await
            .expect_err("opening stock can only initialize an item once");
            assert_eq!(duplicate_opening.code, AppErrorCode::InvalidInput);

            let updated = update_inventory_item(
                startup.clone(),
                session.token.clone(),
                UpdateInventoryItemInput {
                    item_id: item.id.clone(),
                    expected_version: 2,
                    sku: "ACC-001".to_owned(),
                    barcode: Some("123456789012".to_owned()),
                    name: "USB-C Cable 1m".to_owned(),
                    category: "Cables".to_owned(),
                    brand: Some("Test".to_owned()),
                    compatible_models: None,
                    reorder_level: 3,
                    cost_minor: 15000,
                    sale_price_minor: 27000,
                },
            )
            .await
            .expect("version-matched item update should succeed");
            assert_eq!(updated.version, 3);
            assert_eq!(updated.name, "USB-C Cable 1m");

            let movements = list_inventory_movements(
                startup.clone(),
                session.token.clone(),
                item.id.clone(),
                50,
                0,
            )
            .await
            .expect("movement history should be readable");
            assert_eq!(movements.len(), 1);

            let listed = list_inventory_items(
                startup.clone(),
                session.token.clone(),
                Some("USB-C".to_owned()),
                None,
                false,
                false,
                50,
                0,
            )
            .await
            .expect("inventory search should work");
            assert_eq!(listed.len(), 1);
            assert_eq!(listed[0].quantity_on_hand, 5);
            assert!(
                listed[0].has_opening_movement,
                "opening baseline remains recorded independently of current stock"
            );

            let invalid_decrease = record_inventory_movement(
                startup.clone(),
                session.token.clone(),
                RecordInventoryMovementInput {
                    inventory_item_id: item.id.clone(),
                    quantity_delta: -6,
                    movement_type: "adjustment".to_owned(),
                    unit_cost_minor: None,
                    note: Some("Should be rejected".to_owned()),
                },
            )
            .await
            .expect_err("negative stock must be rejected as invalid business input");
            assert_eq!(invalid_decrease.code, AppErrorCode::InvalidInput);

            let current = list_inventory_items(
                startup.clone(),
                session.token.clone(),
                None,
                None,
                false,
                false,
                50,
                0,
            )
            .await
            .expect("inventory remains readable");
            assert_eq!(
                current[0].quantity_on_hand, 5,
                "failed movement must not change stock"
            );
            assert_eq!(
                list_inventory_movements(
                    startup.clone(),
                    session.token.clone(),
                    item.id.clone(),
                    50,
                    0
                )
                .await
                .expect("ledger remains readable")
                .len(),
                1,
                "failed movement must not append a ledger row"
            );

            set_inventory_item_active(
                startup.clone(),
                session.token.clone(),
                item.id.clone(),
                updated.version,
                false,
            )
            .await
            .expect("item should be deactivated");
            let active_only = list_inventory_items(
                startup.clone(),
                session.token.clone(),
                None,
                None,
                false,
                false,
                50,
                0,
            )
            .await
            .expect("active inventory should be readable");
            assert!(active_only.is_empty());
            let with_inactive = list_inventory_items(
                startup.clone(),
                session.token.clone(),
                None,
                None,
                false,
                true,
                50,
                0,
            )
            .await
            .expect("inactive inventory should be optionally visible");
            assert_eq!(with_inactive.len(), 1);

            let audit_count: i64 = {
                let database = startup
                    .database()
                    .expect("test database should remain ready");
                let mut operation = database
                    .acquire_operation()
                    .await
                    .expect("test database should be available");
                sqlx::query_scalar("SELECT COUNT(*) FROM audit_events WHERE entity_type = 'inventory_item' AND entity_id = ?")
                    .bind(&item.id).fetch_one(operation.connection()).await.expect("audit events should be queryable")
            };
            assert_eq!(
                audit_count, 4,
                "create, movement, update and deactivate must each be audited"
            );

            let denied = list_inventory_items(
                startup.clone(),
                "invalid-session".to_owned(),
                None,
                None,
                false,
                false,
                10,
                0,
            )
            .await
            .expect_err("inventory reads must require a valid session");
            assert_eq!(denied.code, AppErrorCode::InvalidSession);
            if let Some(database) = startup.database() {
                database.shutdown().await;
            }
        });
    }

    #[test]
    fn inventory_movement_history_paginates_without_duplicate_rows() {
        run(async {
            let pool = SqlitePoolOptions::new()
                .max_connections(1)
                .connect("sqlite::memory:")
                .await
                .expect("isolated in-memory database should open");
            MIGRATOR.run(&pool).await.expect("migrations should apply");
            let database = DatabaseState::from_test_pool(pool);
            let app = tauri::test::mock_app();
            assert!(app.manage(AppStartupState::ready(database)));
            let startup = app.state::<AppStartupState>();
            let session = bootstrap_super_admin(
                startup.clone(),
                "inventory-pagination-admin".to_owned(),
                "Inventory Pagination Admin".to_owned(),
                "test-only-password-with-sufficient-length".to_owned(),
                None,
            )
            .await
            .expect("test super admin should be created");

            let item = create_inventory_item(
                startup.clone(),
                session.token.clone(),
                CreateInventoryItemInput {
                    sku: "PAGE-001".to_owned(),
                    barcode: None,
                    name: "Pagination Test Item".to_owned(),
                    category: "Tests".to_owned(),
                    brand: None,
                    compatible_models: None,
                    reorder_level: 0,
                    cost_minor: 100,
                    sale_price_minor: 200,
                },
            )
            .await
            .expect("test item should be created");

            for index in 0..52 {
                let movement_type = if index == 0 { "opening" } else { "purchase" };
                record_inventory_movement(
                    startup.clone(),
                    session.token.clone(),
                    RecordInventoryMovementInput {
                        inventory_item_id: item.id.clone(),
                        quantity_delta: 1,
                        movement_type: movement_type.to_owned(),
                        unit_cost_minor: Some(100),
                        note: None,
                    },
                )
                .await
                .expect("test stock movement should be posted");
            }

            let first_page = list_inventory_movements(
                startup.clone(),
                session.token.clone(),
                item.id.clone(),
                51,
                0,
            )
            .await
            .expect("first history page should be readable");
            let second_page = list_inventory_movements(
                startup.clone(),
                session.token.clone(),
                item.id.clone(),
                51,
                51,
            )
            .await
            .expect("second history page should be readable");

            assert_eq!(first_page.len(), 51);
            assert_eq!(second_page.len(), 1);
            assert!(
                first_page
                    .iter()
                    .all(|first| second_page.iter().all(|second| first.id != second.id)),
                "history pages must not contain duplicate movement rows"
            );

            let listed = list_inventory_items(
                startup.clone(),
                session.token.clone(),
                None,
                None,
                false,
                false,
                10,
                0,
            )
            .await
            .expect("inventory should remain readable");
            assert_eq!(listed[0].quantity_on_hand, 52);

            if let Some(database) = startup.database() {
                database.shutdown().await;
            }
        });
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct EmployeeRecord {
    pub id: String,
    pub username: String,
    pub display_name: String,
    pub is_active: bool,
    pub is_super_admin: bool,
    pub last_login_at_utc: Option<String>,
    pub created_at_utc: String,
    pub version: i64,
    pub roles: Vec<String>,
}

fn normalize_employee_username(value: &str) -> Option<(String, String)> {
    let username = value.trim();
    let normalized = username.to_ascii_lowercase();
    if !(3..=64).contains(&normalized.len())
        || !normalized.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || b"._-".contains(&byte)
        })
    {
        return None;
    }
    Some((username.to_owned(), normalized))
}

#[tauri::command]
pub async fn list_employees(
    startup: State<'_, AppStartupState>,
    token: String,
    limit: i64,
    offset: i64,
) -> Result<Vec<EmployeeRecord>, AppError> {
    let token = Zeroizing::new(token);
    if !(1..=100).contains(&limit) || offset < 0 {
        return Err(AppError::invalid_input());
    }
    let database = startup
        .database()
        .ok_or_else(AppError::database_unavailable)?;
    let mut operation = database.acquire_operation().await?;
    auth_service::require_permission(operation.connection(), &token, "users.read")
        .await
        .map_err(AppError::from_auth)?;
    let rows = sqlx::query(
        "SELECT id, username, display_name, is_active, is_super_admin, last_login_at_utc, created_at_utc, version FROM users WHERE archived_at_utc IS NULL ORDER BY is_super_admin DESC, display_name COLLATE NOCASE LIMIT ? OFFSET ?",
    )
    .bind(limit)
    .bind(offset)
    .fetch_all(operation.connection())
    .await?;
    let mut employees = Vec::with_capacity(rows.len());
    for row in rows {
        let id: String = row.try_get("id")?;
        let role_rows = sqlx::query(
            "SELECT r.code FROM roles r JOIN user_roles ur ON ur.role_id=r.id WHERE ur.user_id=? AND r.is_active=1 ORDER BY r.code",
        )
        .bind(&id)
        .fetch_all(operation.connection())
        .await?;
        let roles = role_rows
            .into_iter()
            .map(|role| role.try_get::<String, _>("code"))
            .collect::<Result<Vec<_>, _>>()?;
        employees.push(EmployeeRecord {
            id,
            username: row.try_get("username")?,
            display_name: row.try_get("display_name")?,
            is_active: row.try_get::<i64, _>("is_active")? == 1,
            is_super_admin: row.try_get::<i64, _>("is_super_admin")? == 1,
            last_login_at_utc: row.try_get("last_login_at_utc")?,
            created_at_utc: row.try_get("created_at_utc")?,
            version: row.try_get("version")?,
            roles,
        });
    }
    Ok(employees)
}

#[tauri::command]
pub async fn create_employee(
    startup: State<'_, AppStartupState>,
    token: String,
    username: String,
    display_name: String,
    password: String,
    role_code: String,
) -> Result<String, AppError> {
    let token = Zeroizing::new(token);
    let password = Zeroizing::new(password);
    let (username, username_normalized) =
        normalize_employee_username(&username).ok_or_else(AppError::invalid_input)?;
    let display_name = display_name.trim();
    if display_name.is_empty()
        || display_name.len() > 120
        || !(12..=1024).contains(&password.len())
        || role_code.len() > 64
        || !role_code
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
    {
        return Err(AppError::invalid_input());
    }
    let database = startup
        .database()
        .ok_or_else(AppError::database_unavailable)?;
    let mut operation = database.acquire_operation().await?;
    let actor = auth_service::require_permission(operation.connection(), &token, "users.manage")
        .await
        .map_err(AppError::from_auth)?;
    auth_service::require_permission(operation.connection(), &token, "roles.manage")
        .await
        .map_err(AppError::from_auth)?;
    if role_code == "administrator" && !actor.user.is_super_admin {
        return Err(AppError::invalid_input());
    }
    // Perform the deliberately expensive password hash only after authorization.
    let password_hash = hash_password(&password).map_err(|_| AppError::internal())?;
    let mut transaction = operation.connection().begin().await?;
    let role_id: Option<String> =
        sqlx::query_scalar("SELECT id FROM roles WHERE code=? AND is_active=1")
            .bind(&role_code)
            .fetch_optional(&mut *transaction)
            .await?;
    let Some(role_id) = role_id else {
        transaction.rollback().await?;
        return Err(AppError::invalid_input());
    };
    let user_id = new_customer_id()?;
    let insert = sqlx::query(
        "INSERT INTO users (id, username, username_normalized, display_name, password_hash) VALUES (?, ?, ?, ?, ?)",
    )
    .bind(&user_id)
    .bind(&username)
    .bind(&username_normalized)
    .bind(display_name)
    .bind(password_hash)
    .execute(&mut *transaction)
    .await;
    if let Err(error) = insert {
        transaction.rollback().await?;
        return if matches!(&error, sqlx::Error::Database(db) if db.is_unique_violation()) {
            Err(AppError::invalid_input())
        } else {
            Err(AppError::from(error))
        };
    }
    sqlx::query("INSERT INTO user_roles (user_id, role_id, granted_by) VALUES (?, ?, ?)")
        .bind(&user_id)
        .bind(&role_id)
        .bind(&actor.user.id)
        .execute(&mut *transaction)
        .await?;
    auth_service::insert_audit(
        &mut transaction,
        Some(&actor.user.id),
        None,
        "users.employee.create",
        "user",
        Some(&user_id),
        "success",
        None,
    )
    .await?;
    transaction.commit().await?;
    Ok(user_id)
}

#[tauri::command]
pub async fn set_employee_active(
    startup: State<'_, AppStartupState>,
    token: String,
    employee_id: String,
    active: bool,
    expected_version: i64,
) -> Result<(), AppError> {
    let token = Zeroizing::new(token);
    if employee_id.len() != 36 || expected_version < 1 {
        return Err(AppError::invalid_input());
    }
    let database = startup
        .database()
        .ok_or_else(AppError::database_unavailable)?;
    let mut operation = database.acquire_operation().await?;
    let actor = auth_service::require_permission(operation.connection(), &token, "users.manage")
        .await
        .map_err(AppError::from_auth)?;
    if actor.user.id == employee_id {
        return Err(AppError::invalid_input());
    }
    let mut transaction = operation.connection().begin().await?;
    let result = sqlx::query(
        "UPDATE users SET is_active=?, updated_at_utc=strftime('%Y-%m-%dT%H:%M:%fZ','now'), version=version+1 WHERE id=? AND version=? AND is_super_admin=0 AND archived_at_utc IS NULL",
    )
    .bind(if active { 1_i64 } else { 0_i64 })
    .bind(&employee_id)
    .bind(expected_version)
    .execute(&mut *transaction)
    .await?;
    if result.rows_affected() != 1 {
        transaction.rollback().await?;
        return Err(AppError::invalid_input());
    }
    if !active {
        sqlx::query(
            "UPDATE sessions SET revoked_at_utc=strftime('%Y-%m-%dT%H:%M:%fZ','now'), revocation_reason='account_deactivated' WHERE user_id=? AND revoked_at_utc IS NULL",
        )
        .bind(&employee_id)
        .execute(&mut *transaction)
        .await?;
    }
    auth_service::insert_audit(
        &mut transaction,
        Some(&actor.user.id),
        None,
        if active {
            "users.employee.activate"
        } else {
            "users.employee.deactivate"
        },
        "user",
        Some(&employee_id),
        "success",
        None,
    )
    .await?;
    transaction.commit().await?;
    Ok(())
}

#[tauri::command]
pub async fn reset_employee_password(
    startup: State<'_, AppStartupState>,
    token: String,
    employee_id: String,
    new_password: String,
    expected_version: i64,
) -> Result<(), AppError> {
    let token = Zeroizing::new(token);
    let new_password = Zeroizing::new(new_password);
    if employee_id.len() != 36 || expected_version < 1 || !(12..=1024).contains(&new_password.len())
    {
        return Err(AppError::invalid_input());
    }
    let database = startup
        .database()
        .ok_or_else(AppError::database_unavailable)?;
    let mut operation = database.acquire_operation().await?;
    let actor = auth_service::require_permission(operation.connection(), &token, "users.manage")
        .await
        .map_err(AppError::from_auth)?;
    // Reject unauthorized callers before running the deliberately expensive password hash.
    let password_hash = hash_password(&new_password).map_err(|_| AppError::internal())?;
    let mut transaction = operation.connection().begin().await?;
    let result = sqlx::query(
        "UPDATE users SET password_hash=?, password_changed_at_utc=strftime('%Y-%m-%dT%H:%M:%fZ','now'), updated_at_utc=strftime('%Y-%m-%dT%H:%M:%fZ','now'), version=version+1 WHERE id=? AND version=? AND is_super_admin=0 AND archived_at_utc IS NULL",
    )
    .bind(password_hash)
    .bind(&employee_id)
    .bind(expected_version)
    .execute(&mut *transaction)
    .await?;
    if result.rows_affected() != 1 {
        transaction.rollback().await?;
        return Err(AppError::invalid_input());
    }
    sqlx::query(
        "UPDATE sessions SET revoked_at_utc=strftime('%Y-%m-%dT%H:%M:%fZ','now'), revocation_reason='password_reset' WHERE user_id=? AND revoked_at_utc IS NULL",
    )
    .bind(&employee_id)
    .execute(&mut *transaction)
    .await?;
    auth_service::insert_audit(
        &mut transaction,
        Some(&actor.user.id),
        None,
        "users.employee.password_reset",
        "user",
        Some(&employee_id),
        "success",
        None,
    )
    .await?;
    transaction.commit().await?;
    Ok(())
}

#[tauri::command]
pub async fn set_employee_roles(
    startup: State<'_, AppStartupState>,
    token: String,
    employee_id: String,
    role_codes: Vec<String>,
    expected_version: i64,
) -> Result<(), AppError> {
    let token = Zeroizing::new(token);
    if employee_id.len() != 36
        || expected_version < 1
        || role_codes.is_empty()
        || role_codes.len() > 7
    {
        return Err(AppError::invalid_input());
    }
    let mut unique = std::collections::HashSet::with_capacity(role_codes.len());
    if role_codes.iter().any(|code| {
        code.is_empty()
            || code.len() > 64
            || !code
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
            || !unique.insert(code.as_str())
    }) {
        return Err(AppError::invalid_input());
    }
    let database = startup
        .database()
        .ok_or_else(AppError::database_unavailable)?;
    let mut operation = database.acquire_operation().await?;
    let actor = auth_service::require_permission(operation.connection(), &token, "users.manage")
        .await
        .map_err(AppError::from_auth)?;
    auth_service::require_permission(operation.connection(), &token, "roles.manage")
        .await
        .map_err(AppError::from_auth)?;
    if actor.user.id == employee_id {
        return Err(AppError::invalid_input());
    }
    if role_codes.iter().any(|code| code == "administrator") && !actor.user.is_super_admin {
        return Err(AppError::invalid_input());
    }
    let mut transaction = operation.connection().begin().await?;
    let target_is_super_admin: Option<i64> = sqlx::query_scalar(
        "SELECT is_super_admin FROM users WHERE id=? AND archived_at_utc IS NULL",
    )
    .bind(&employee_id)
    .fetch_optional(&mut *transaction)
    .await?;
    if target_is_super_admin != Some(0) {
        transaction.rollback().await?;
        return Err(AppError::invalid_input());
    }
    let updated = sqlx::query(
        "UPDATE users SET version=version+1, updated_at_utc=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id=? AND version=? AND is_super_admin=0 AND archived_at_utc IS NULL",
    )
    .bind(&employee_id)
    .bind(expected_version)
    .execute(&mut *transaction)
    .await?;
    if updated.rows_affected() != 1 {
        transaction.rollback().await?;
        return Err(AppError::invalid_input());
    }
    let mut role_ids = Vec::with_capacity(role_codes.len());
    for code in &role_codes {
        let role_id: Option<String> =
            sqlx::query_scalar("SELECT id FROM roles WHERE code=? AND is_active=1")
                .bind(code)
                .fetch_optional(&mut *transaction)
                .await?;
        let Some(role_id) = role_id else {
            transaction.rollback().await?;
            return Err(AppError::invalid_input());
        };
        role_ids.push(role_id);
    }
    sqlx::query("DELETE FROM user_roles WHERE user_id=?")
        .bind(&employee_id)
        .execute(&mut *transaction)
        .await?;
    for role_id in role_ids {
        sqlx::query("INSERT INTO user_roles (user_id, role_id, granted_by) VALUES (?, ?, ?)")
            .bind(&employee_id)
            .bind(role_id)
            .bind(&actor.user.id)
            .execute(&mut *transaction)
            .await?;
    }
    // Role changes alter effective authorization. Revoke existing sessions so
    // stale clients must authenticate again before continuing with new privileges.
    sqlx::query(
        "UPDATE sessions SET revoked_at_utc=strftime('%Y-%m-%dT%H:%M:%fZ','now'), revocation_reason='roles_changed' WHERE user_id=? AND revoked_at_utc IS NULL",
    )
    .bind(&employee_id)
    .execute(&mut *transaction)
    .await?;
    auth_service::insert_audit(
        &mut transaction,
        Some(&actor.user.id),
        None,
        "users.employee.roles_update",
        "user",
        Some(&employee_id),
        "success",
        None,
    )
    .await?;
    transaction.commit().await?;
    Ok(())
}

#[cfg(test)]
mod employee_command_tests {
    use super::*;
    use crate::database::DatabaseState;
    use sqlx::{migrate::Migrator, sqlite::SqlitePoolOptions};
    use tauri::Manager;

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
    fn employee_lifecycle_enforces_roles_versions_and_session_revocation() {
        run(async {
            let pool = SqlitePoolOptions::new()
                .max_connections(1)
                .connect("sqlite::memory:")
                .await
                .expect("isolated in-memory database should open");
            MIGRATOR.run(&pool).await.expect("migrations should apply");
            let database = DatabaseState::from_test_pool(pool);
            let app = tauri::test::mock_app();
            assert!(app.manage(AppStartupState::ready(database)));
            let startup = app.state::<AppStartupState>();

            let admin = bootstrap_super_admin(
                startup.clone(),
                "employee-test-admin".to_owned(),
                "Employee Test Admin".to_owned(),
                "test-only-password-with-sufficient-length".to_owned(),
                None,
            )
            .await
            .expect("test administrator should be created");

            // A second bootstrap must never create or replace the protected owner.
            assert!(
                bootstrap_super_admin(
                    startup.clone(),
                    "second-owner".to_owned(),
                    "Second Owner".to_owned(),
                    "another-test-password-with-sufficient-length".to_owned(),
                    None,
                )
                .await
                .is_err()
            );

            // An ordinary Administrator has broad permissions but cannot alter the
            // protected Super Admin account or demote it through role assignment.
            let administrator_id = create_employee(
                startup.clone(),
                admin.token.clone(),
                "shop.admin".to_owned(),
                "Shop Administrator".to_owned(),
                "employee-test-password-admin-0001".to_owned(),
                "administrator".to_owned(),
            )
            .await
            .expect("Super Admin should be able to create an ordinary administrator");
            let ordinary_admin = login(
                startup.clone(),
                "shop.admin".to_owned(),
                "employee-test-password-admin-0001".to_owned(),
                None,
            )
            .await
            .expect("ordinary administrator should sign in");
            let initial_employees = list_employees(startup.clone(), admin.token.clone(), 50, 0)
                .await
                .expect("initial employees should be listed");
            let super_admin_version = initial_employees
                .iter()
                .find(|record| record.is_super_admin)
                .expect("protected Super Admin should be listed")
                .version;

            let ordinary_admin_version = initial_employees
                .iter()
                .find(|record| record.id == administrator_id)
                .expect("ordinary administrator should be listed")
                .version;
            assert!(
                set_employee_active(
                    startup.clone(),
                    ordinary_admin.token.clone(),
                    administrator_id.clone(),
                    false,
                    ordinary_admin_version,
                )
                .await
                .is_err(),
                "an administrator must not deactivate its own account"
            );
            assert!(
                set_employee_roles(
                    startup.clone(),
                    ordinary_admin.token.clone(),
                    administrator_id.clone(),
                    vec!["manager".to_owned()],
                    ordinary_admin_version,
                )
                .await
                .is_err(),
                "an administrator must not change its own roles"
            );
            assert!(
                get_current_session(startup.clone(), ordinary_admin.token.clone())
                    .await
                    .is_ok(),
                "rejected self-administration attempts must not revoke the actor session"
            );
            assert!(
                set_employee_active(
                    startup.clone(),
                    ordinary_admin.token.clone(),
                    admin.user.id.clone(),
                    false,
                    super_admin_version,
                )
                .await
                .is_err()
            );
            assert!(
                set_employee_roles(
                    startup.clone(),
                    ordinary_admin.token.clone(),
                    admin.user.id.clone(),
                    vec!["viewer".to_owned()],
                    super_admin_version,
                )
                .await
                .is_err()
            );
            assert!(
                get_current_session(startup.clone(), admin.token.clone())
                    .await
                    .is_ok(),
                "failed attempts against Super Admin must not revoke its session"
            );
            assert_ne!(administrator_id, admin.user.id);

            let employee_id = create_employee(
                startup.clone(),
                admin.token.clone(),
                "  repair.tech  ".to_owned(),
                "Repair Technician".to_owned(),
                "employee-test-password-0001".to_owned(),
                "salesperson".to_owned(),
            )
            .await
            .expect("salesperson should be created");

            let employee_session = login(
                startup.clone(),
                "REPAIR.TECH".to_owned(),
                "employee-test-password-0001".to_owned(),
                None,
            )
            .await
            .expect("normalized username should sign in");

            let listed = list_employees(startup.clone(), admin.token.clone(), 50, 0)
                .await
                .expect("employees should be listed");
            let employee = listed
                .iter()
                .find(|record| record.id == employee_id)
                .expect("new employee should appear in listing");
            assert_eq!(employee.username, "repair.tech");
            assert_eq!(employee.roles, vec!["salesperson".to_owned()]);
            let version = employee.version;

            set_employee_roles(
                startup.clone(),
                admin.token.clone(),
                employee_id.clone(),
                vec!["manager".to_owned()],
                version,
            )
            .await
            .expect("administrator should update employee roles");

            assert!(
                get_current_session(startup.clone(), employee_session.token.clone())
                    .await
                    .is_err()
            );

            let updated = list_employees(startup.clone(), admin.token.clone(), 50, 0)
                .await
                .expect("updated employees should be listed");
            let employee = updated
                .iter()
                .find(|record| record.id == employee_id)
                .expect("employee should remain listed");
            assert_eq!(employee.roles, vec!["manager".to_owned()]);
            let version = employee.version;

            let manager_session = login(
                startup.clone(),
                "repair.tech".to_owned(),
                "employee-test-password-0001".to_owned(),
                None,
            )
            .await
            .expect("employee should sign in after role update");

            assert!(
                create_employee(
                    startup.clone(),
                    manager_session.token.clone(),
                    "unauthorized.admin".to_owned(),
                    "Unauthorized Administrator".to_owned(),
                    "employee-test-password-0002".to_owned(),
                    "administrator".to_owned(),
                )
                .await
                .is_err()
            );

            reset_employee_password(
                startup.clone(),
                admin.token.clone(),
                employee_id.clone(),
                "employee-test-password-0003".to_owned(),
                version,
            )
            .await
            .expect("administrator should reset employee password");
            assert!(
                get_current_session(startup.clone(), manager_session.token.clone())
                    .await
                    .is_err()
            );

            let new_session = login(
                startup.clone(),
                "repair.tech".to_owned(),
                "employee-test-password-0003".to_owned(),
                None,
            )
            .await
            .expect("new password should work");

            let refreshed = list_employees(startup.clone(), admin.token.clone(), 50, 0)
                .await
                .expect("employees should be listed after password reset");
            let version = refreshed
                .iter()
                .find(|record| record.id == employee_id)
                .expect("employee should remain present")
                .version;

            set_employee_active(
                startup.clone(),
                admin.token.clone(),
                employee_id.clone(),
                false,
                version,
            )
            .await
            .expect("administrator should deactivate employee");
            assert!(
                get_current_session(startup.clone(), new_session.token)
                    .await
                    .is_err()
            );

            let duplicate = create_employee(
                startup.clone(),
                admin.token.clone(),
                "REPAIR.TECH".to_owned(),
                "Duplicate Employee".to_owned(),
                "employee-test-password-0004".to_owned(),
                "salesperson".to_owned(),
            )
            .await;
            assert!(duplicate.is_err());
        });
    }
}

#[cfg(test)]
mod repair_part_consumption_tests {
    use super::*;
    use crate::{app_error::AppErrorCode, database::DatabaseState};
    use sqlx::{migrate::Migrator, sqlite::SqlitePoolOptions};
    use tauri::Manager;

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
    fn repair_part_consumption_is_atomic_and_idempotent() {
        run(async {
            let pool = SqlitePoolOptions::new()
                .max_connections(1)
                .connect("sqlite::memory:")
                .await
                .expect("isolated in-memory database should open");
            MIGRATOR.run(&pool).await.expect("migrations should apply");
            let database = DatabaseState::from_test_pool(pool);
            let app = tauri::test::mock_app();
            assert!(app.manage(AppStartupState::ready(database)));
            let startup = app.state::<AppStartupState>();
            let session = bootstrap_super_admin(
                startup.clone(),
                "repair-parts-test-admin".to_owned(),
                "Repair Parts Test Admin".to_owned(),
                "test-only-password-with-sufficient-length".to_owned(),
                None,
            )
            .await
            .expect("test administrator should be created");

            let customer_id = new_customer_id().expect("customer id should be generated");
            let device_id = new_customer_id().expect("device id should be generated");
            {
                let database = startup.database().expect("test database should be ready");
                let mut operation = database
                    .acquire_operation()
                    .await
                    .expect("database operation should be available");
                sqlx::query(
                    "INSERT INTO customers (id, customer_number, full_name, phone) VALUES (?, ?, ?, ?)",
                )
                .bind(&customer_id)
                .bind("C-REPAIR-PART-001")
                .bind("Repair Parts Customer")
                .bind("0550000000")
                .execute(operation.connection())
                .await
                .expect("test customer should be inserted");
                sqlx::query(
                    "INSERT INTO devices (id, customer_id, device_type, brand, model) VALUES (?, ?, 'phone', 'Test', 'Device')",
                )
                .bind(&device_id)
                .bind(&customer_id)
                .execute(operation.connection())
                .await
                .expect("test device should be inserted");
            }

            let item = create_inventory_item(
                startup.clone(),
                session.token.clone(),
                CreateInventoryItemInput {
                    sku: "PART-001".to_owned(),
                    barcode: None,
                    name: "Test screen".to_owned(),
                    category: "Screens".to_owned(),
                    brand: Some("Test".to_owned()),
                    compatible_models: None,
                    reorder_level: 1,
                    cost_minor: 25000,
                    sale_price_minor: 40000,
                },
            )
            .await
            .expect("inventory part should be created");
            record_inventory_movement(
                startup.clone(),
                session.token.clone(),
                RecordInventoryMovementInput {
                    inventory_item_id: item.id.clone(),
                    quantity_delta: 5,
                    movement_type: "opening".to_owned(),
                    unit_cost_minor: Some(25000),
                    note: None,
                },
            )
            .await
            .expect("opening stock should be posted");

            let repair = create_repair_order(
                startup.clone(),
                session.token.clone(),
                CreateRepairOrderInput {
                    job_number: "RO-PART-001".to_owned(),
                    customer_id,
                    device_id,
                    problem_description: "Replace damaged screen".to_owned(),
                    promised_at_utc: None,
                    estimated_cost_minor: Some(50000),
                },
            )
            .await
            .expect("repair order should be created");
            let diagnosing = transition_repair_status(
                startup.clone(),
                session.token.clone(),
                repair.id.clone(),
                repair.version,
                "diagnosing".to_owned(),
                None,
            )
            .await
            .expect("repair should enter diagnosis");
            let in_repair = transition_repair_status(
                startup.clone(),
                session.token.clone(),
                repair.id.clone(),
                diagnosing.version,
                "in_repair".to_owned(),
                None,
            )
            .await
            .expect("repair should enter active repair");

            let input = ConsumeRepairPartInput {
                operation_uuid: "00000000-0000-4000-8000-000000000001".to_owned(),
                repair_order_id: in_repair.id.clone(),
                inventory_item_id: item.id.clone(),
                quantity: 2,
            };
            let first = consume_repair_part(startup.clone(), session.token.clone(), input.clone())
                .await
                .expect("part usage should be posted");
            assert_eq!(first.quantity_delta, -2);
            assert_eq!(first.movement_type, "repair_use");

            let retry = consume_repair_part(startup.clone(), session.token.clone(), input.clone())
                .await
                .expect("identical retry should return the original movement");
            assert_eq!(retry.id, first.id);

            let usage = list_repair_part_usage(
                startup.clone(),
                session.token.clone(),
                in_repair.id.clone(),
            )
            .await
            .expect("repair part usage history should be readable");
            assert_eq!(usage.len(), 1);
            assert_eq!(usage[0].inventory_item_id, item.id);
            assert_eq!(usage[0].sku, "PART-001");
            assert_eq!(usage[0].name, "Test screen");
            assert_eq!(usage[0].quantity, 2);

            let conflicting_retry = consume_repair_part(
                startup.clone(),
                session.token.clone(),
                ConsumeRepairPartInput {
                    quantity: 3,
                    ..input.clone()
                },
            )
            .await
            .expect_err("same operation id with different quantity must be rejected");
            assert_eq!(conflicting_retry.code, AppErrorCode::InvalidInput);

            let insufficient = consume_repair_part(
                startup.clone(),
                session.token.clone(),
                ConsumeRepairPartInput {
                    operation_uuid: "00000000-0000-4000-8000-000000000002".to_owned(),
                    quantity: 4,
                    ..input
                },
            )
            .await
            .expect_err("consumption must not make stock negative");
            assert_eq!(insufficient.code, AppErrorCode::InvalidInput);

            let remaining = list_inventory_items(
                startup.clone(),
                session.token.clone(),
                None,
                None,
                false,
                false,
                50,
                0,
            )
            .await
            .expect("inventory should remain readable");
            assert_eq!(remaining[0].quantity_on_hand, 3);

            let movements = list_inventory_movements(startup, session.token, item.id, 50, 0)
                .await
                .expect("inventory movement history should be readable");
            assert_eq!(movements.len(), 2);
        });
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AuditEventRecord {
    pub id: String,
    pub occurred_at_utc: String,
    pub actor_display_name: Option<String>,
    pub action_code: String,
    pub entity_type: Option<String>,
    pub entity_id: Option<String>,
    pub result: String,
    pub reason_code: Option<String>,
}

fn validate_audit_page(limit: i64, offset: i64) -> Result<(), AppError> {
    if !(1..=100).contains(&limit) || offset < 0 {
        return Err(AppError::invalid_input());
    }
    Ok(())
}

/// Read a bounded page of audit metadata. Sensitive details_json and client/session
/// identifiers are intentionally never selected or returned.
#[tauri::command]
pub async fn list_audit_events(
    startup: State<'_, AppStartupState>,
    token: String,
    limit: i64,
    offset: i64,
) -> Result<Vec<AuditEventRecord>, AppError> {
    let token = Zeroizing::new(token);
    validate_audit_page(limit, offset)?;
    let database = startup
        .database()
        .ok_or_else(AppError::database_unavailable)?;
    let mut operation = database.acquire_operation().await?;
    auth_service::require_permission(operation.connection(), &token, "audit.read")
        .await
        .map_err(AppError::from_auth)?;
    let rows = sqlx::query(
        "SELECT a.id, a.occurred_at_utc, u.display_name AS actor_display_name, a.action_code, a.entity_type, a.entity_id, a.result, a.reason_code FROM audit_events a LEFT JOIN users u ON u.id = a.actor_user_id ORDER BY a.occurred_at_utc DESC, a.id DESC LIMIT ? OFFSET ?",
    )
    .bind(limit)
    .bind(offset)
    .fetch_all(operation.connection())
    .await?;
    rows.into_iter()
        .map(|row| {
            Ok(AuditEventRecord {
                id: row.try_get("id")?,
                occurred_at_utc: row.try_get("occurred_at_utc")?,
                actor_display_name: row.try_get("actor_display_name")?,
                action_code: row.try_get("action_code")?,
                entity_type: row.try_get("entity_type")?,
                entity_id: row.try_get("entity_id")?,
                result: row.try_get("result")?,
                reason_code: row.try_get("reason_code")?,
            })
        })
        .collect::<Result<Vec<_>, sqlx::Error>>()
        .map_err(AppError::from)
}

#[cfg(test)]
mod audit_event_tests {
    use super::*;
    use crate::{app_error::AppErrorCode, database::DatabaseState};
    use sqlx::{migrate::Migrator, sqlite::SqlitePoolOptions};
    use tauri::Manager;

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
    fn audit_command_enforces_permission_and_returns_only_safe_paginated_metadata() {
        run(async {
            let pool = SqlitePoolOptions::new()
                .max_connections(1)
                .connect("sqlite::memory:")
                .await
                .expect("isolated in-memory database should open");
            MIGRATOR.run(&pool).await.expect("migrations should apply");

            let database = DatabaseState::from_test_pool(pool);
            let app = tauri::test::mock_app();
            assert!(app.manage(AppStartupState::ready(database)));
            let startup = app.state::<AppStartupState>();

            let admin = bootstrap_super_admin(
                startup.clone(),
                "audit-test-admin".to_owned(),
                "Audit Test Administrator".to_owned(),
                "test-only-password-with-sufficient-length".to_owned(),
                None,
            )
            .await
            .expect("test Super Admin should be created");

            create_employee(
                startup.clone(),
                admin.token.clone(),
                "audit.technician".to_owned(),
                "Audit Technician".to_owned(),
                "salesperson-test-password-with-sufficient-length".to_owned(),
                "salesperson".to_owned(),
            )
            .await
            .expect("technician account should be created");

            let technician = login(
                startup.clone(),
                "audit.technician".to_owned(),
                "salesperson-test-password-with-sufficient-length".to_owned(),
                None,
            )
            .await
            .expect("salesperson should be able to sign in");

            let denied = list_audit_events(startup.clone(), technician.token, 50, 0)
                .await
                .expect_err("technician without audit.read must be denied");
            assert_eq!(denied.code, AppErrorCode::PermissionDenied);

            {
                let database = startup.database().expect("test database should be ready");
                let mut operation = database
                    .acquire_operation()
                    .await
                    .expect("test database should allow audit fixtures");
                sqlx::query(
                    "INSERT INTO audit_events (id, occurred_at_utc, actor_user_id, client_instance_id, action_code, entity_type, entity_id, result, reason_code, request_id, correlation_id, details_json) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
                )
                .bind("11111111-1111-4111-8111-111111111111")
                .bind("2099-01-01T00:00:00.000Z")
                .bind(&admin.user.id)
                .bind("private-client-instance")
                .bind("audit.test.older")
                .bind("test_entity")
                .bind("older-entity")
                .bind("success")
                .bind("test_reason")
                .bind("private-request-id")
                .bind("private-correlation-id")
                .bind(r#"{"private_payload":"AUDIT_SECRET_SENTINEL"}"#)
                .execute(operation.connection())
                .await
                .expect("older audit fixture should be inserted");

                sqlx::query(
                    "INSERT INTO audit_events (id, occurred_at_utc, actor_user_id, client_instance_id, action_code, entity_type, entity_id, result, reason_code, request_id, correlation_id, details_json) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
                )
                .bind("22222222-2222-4222-8222-222222222222")
                .bind("2099-01-02T00:00:00.000Z")
                .bind(&admin.user.id)
                .bind("private-client-instance")
                .bind("audit.test.newer")
                .bind("test_entity")
                .bind("newer-entity")
                .bind("denied")
                .bind("test_denial")
                .bind("private-request-id")
                .bind("private-correlation-id")
                .bind(r#"{"private_payload":"AUDIT_SECRET_SENTINEL"}"#)
                .execute(operation.connection())
                .await
                .expect("newer audit fixture should be inserted");
            }

            let first_page = list_audit_events(startup.clone(), admin.token.clone(), 1, 0)
                .await
                .expect("Super Admin should read the first audit page");
            assert_eq!(first_page.len(), 1);
            assert_eq!(first_page[0].id, "22222222-2222-4222-8222-222222222222");
            assert_eq!(first_page[0].action_code, "audit.test.newer");
            assert_eq!(
                first_page[0].actor_display_name.as_deref(),
                Some("Audit Test Administrator")
            );

            let second_page = list_audit_events(startup.clone(), admin.token.clone(), 1, 1)
                .await
                .expect("Super Admin should read the second audit page");
            assert_eq!(second_page.len(), 1);
            assert_eq!(second_page[0].id, "11111111-1111-4111-8111-111111111111");

            let serialized =
                serde_json::to_value(&first_page[0]).expect("safe audit record should serialize");
            let keys = serialized
                .as_object()
                .expect("audit record should serialize as an object")
                .keys()
                .map(String::as_str)
                .collect::<std::collections::BTreeSet<_>>();
            assert_eq!(
                keys,
                [
                    "action_code",
                    "actor_display_name",
                    "entity_id",
                    "entity_type",
                    "id",
                    "occurred_at_utc",
                    "reason_code",
                    "result",
                ]
                .into_iter()
                .collect()
            );
            let serialized_text = serialized.to_string();
            for private_value in [
                "AUDIT_SECRET_SENTINEL",
                "private-client-instance",
                "private-request-id",
                "private-correlation-id",
                "details_json",
            ] {
                assert!(
                    !serialized_text.contains(private_value),
                    "audit response must not expose {private_value}"
                );
            }

            if let Some(database) = startup.database() {
                database.shutdown().await;
            }
        });
    }

    #[test]
    fn audit_page_validation_enforces_bounded_limit_and_nonnegative_offset() {
        assert!(validate_audit_page(1, 0).is_ok());
        assert!(validate_audit_page(100, 0).is_ok());
        assert!(validate_audit_page(0, 0).is_err());
        assert!(validate_audit_page(101, 0).is_err());
        assert!(validate_audit_page(25, -1).is_err());
    }
}

#[cfg(test)]
mod repair_command_rbac_tests {
    use super::*;
    use crate::{app_error::AppErrorCode, database::DatabaseState};
    use sqlx::{migrate::Migrator, sqlite::SqlitePoolOptions};
    use tauri::Manager;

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
    fn repair_mutation_commands_deny_salesperson_on_direct_invocation() {
        run(async {
            let pool = SqlitePoolOptions::new()
                .max_connections(1)
                .connect("sqlite::memory:")
                .await
                .expect("isolated in-memory database should open");
            MIGRATOR.run(&pool).await.expect("migrations should apply");
            let database = DatabaseState::from_test_pool(pool);
            let app = tauri::test::mock_app();
            assert!(app.manage(AppStartupState::ready(database)));
            let startup = app.state::<AppStartupState>();

            let owner = bootstrap_super_admin(
                startup.clone(),
                "repair-rbac-owner".to_owned(),
                "Repair RBAC Owner".to_owned(),
                "test-only-password-with-sufficient-length".to_owned(),
                None,
            )
            .await
            .expect("test Super Admin should be created");

            create_employee(
                startup.clone(),
                owner.token,
                "repair-rbac-salesperson".to_owned(),
                "Repair RBAC Salesperson".to_owned(),
                "salesperson-test-password-with-sufficient-length".to_owned(),
                "salesperson".to_owned(),
            )
            .await
            .expect("salesperson should be created");

            let salesperson = login(
                startup.clone(),
                "repair-rbac-salesperson".to_owned(),
                "salesperson-test-password-with-sufficient-length".to_owned(),
                None,
            )
            .await
            .expect("salesperson should be able to sign in");

            // The command handler must enforce repairs.manage even when called
            // directly, without relying on frontend navigation or button guards.
            let denied = create_repair_order(
                startup.clone(),
                salesperson.token.clone(),
                CreateRepairOrderInput {
                    job_number: "RBAC-DENIED-001".to_owned(),
                    customer_id: "11111111-1111-4111-8111-111111111111".to_owned(),
                    device_id: "22222222-2222-4222-8222-222222222222".to_owned(),
                    problem_description: "Must not be created".to_owned(),
                    promised_at_utc: None,
                    estimated_cost_minor: Some(1000),
                },
            )
            .await
            .expect_err("salesperson must not create repair orders by direct invocation");
            assert_eq!(denied.code, AppErrorCode::PermissionDenied);

            let database = startup
                .database()
                .expect("test database should remain available");
            let persisted_count: i64 = sqlx::query_scalar(
                "SELECT COUNT(*) FROM repair_orders WHERE job_number = 'RBAC-DENIED-001'",
            )
            .fetch_one(database.test_pool())
            .await
            .expect("test database should be queryable after the denied command");
            assert_eq!(
                persisted_count, 0,
                "a denied direct mutation must not persist a repair order"
            );

            if let Some(database) = startup.database() {
                database.shutdown().await;
            }
        });
    }
}
