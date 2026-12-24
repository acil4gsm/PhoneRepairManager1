use serde::{Deserialize, Serialize};
use sqlx::{Connection, Row};
use std::path::PathBuf;
use tauri::State;
use zeroize::Zeroizing;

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
