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
