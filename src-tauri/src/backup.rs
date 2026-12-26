//! Encrypted PRM backup archive primitives.
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

use argon2::{Algorithm, Argon2, Params, Version};
use getrandom::fill;
use keyring_core::Entry;

use crate::key_manager::create_keyring_entry;
use serde::Serialize;
use sha2::{Digest, Sha256};
use sqlx::{
    Row, SqliteConnection,
    sqlite::{SqliteConnectOptions, SqlitePoolOptions},
};
use zeroize::Zeroizing;

// Serialize restore staging, including startup recovery when no database maintenance lock exists.
static STAGE_RESTORE_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

const MAGIC: &[u8; 8] = b"PRMBAK01";
const MAGIC_V2: &[u8; 8] = b"PRMBAK02";
const FORMAT_VERSION: u32 = 1;
const SALT_LENGTH: usize = 16;
const KEY_LENGTH: usize = 32;
const HEADER_LENGTH: u64 = 36;
const HEADER_V2_LENGTH: u64 = 56;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ArchiveKeyMode {
    ManualPassword,
    AutomaticRecovery,
}

#[derive(Debug, Clone, Copy)]
struct ArchiveHeader {
    format_version: u32,
    key_mode: ArchiveKeyMode,
    master_salt: Option<[u8; SALT_LENGTH]>,
    archive_salt: [u8; SALT_LENGTH],
    encrypted_bytes: u64,
}
const MAX_BACKUP_BYTES: u64 = 16 * 1024 * 1024 * 1024;
static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

#[derive(Debug)]
pub(crate) enum BackupError {
    Io(io::Error),
    Database(sqlx::Error),
    InvalidPassword,
    InvalidFormat,
    UnsupportedVersion,
    InvalidLength,
    IntegrityFailure,
    ForeignKeyFailure,
    DestinationExists,
    KdfFailure,
    RecoveryCacheUnavailable,
    PendingRestoreExists,
    PendingRestoreInvalid,
}
impl std::fmt::Display for BackupError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(_) => write!(f, "Backup file operation failed"),
            Self::Database(_) => write!(f, "Database backup operation failed"),
            Self::InvalidPassword => {
                write!(f, "Recovery password does not meet the required policy")
            }
            Self::InvalidFormat => write!(f, "Backup file format is invalid"),
            Self::UnsupportedVersion => write!(f, "Backup format version is not supported"),
            Self::InvalidLength => write!(f, "Backup file length is invalid"),
            Self::IntegrityFailure => write!(f, "Backup integrity verification failed"),
            Self::ForeignKeyFailure => write!(f, "Backup contains invalid relational references"),
            Self::DestinationExists => write!(f, "Backup destination already exists"),
            Self::KdfFailure => write!(f, "Backup key derivation failed"),
            Self::RecoveryCacheUnavailable => write!(f, "Backup recovery key cache is unavailable"),
            Self::PendingRestoreExists => write!(f, "A database restore is already pending"),
            Self::PendingRestoreInvalid => {
                write!(f, "The pending database restore could not be completed")
            }
        }
    }
}
impl std::error::Error for BackupError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(e) => Some(e),
            Self::Database(e) => Some(e),
            _ => None,
        }
    }
}
impl From<io::Error> for BackupError {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}
impl From<sqlx::Error> for BackupError {
    fn from(e: sqlx::Error) -> Self {
        Self::Database(e)
    }
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct BackupReport {
    pub format_version: u32,
    pub created_at_utc: String,
    pub schema_version: i64,
    pub encrypted_bytes: u64,
    pub integrity_verified: bool,
    pub foreign_keys_verified: bool,
    pub recovery_key_cached: bool,
}
#[derive(Debug, Clone, Serialize)]
pub(crate) struct BackupValidationReport {
    pub format_version: u32,
    pub schema_version: i64,
    pub encrypted_bytes: u64,
    pub integrity_verified: bool,
    pub foreign_keys_verified: bool,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct RestoreStagingReport {
    pub format_version: u32,
    pub schema_version: i64,
    pub encrypted_bytes: u64,
    pub integrity_verified: bool,
    pub foreign_keys_verified: bool,
    pub restart_required: bool,
}

fn pending_restore_entry() -> Result<Entry, BackupError> {
    create_keyring_entry(
        "com.phonerepairmanager.desktop.backup-restore",
        "pending-database-key-v1",
    )
    .map_err(|_| BackupError::RecoveryCacheUnavailable)
}

fn pending_restore_paths(database_path: &Path) -> Result<(PathBuf, PathBuf, PathBuf), BackupError> {
    let parent = database_path.parent().ok_or(BackupError::InvalidFormat)?;
    Ok((
        parent.join(".prm-restore.pending"),
        parent.join(".prm-restore.database"),
        parent.join(".prm-restore.rollback"),
    ))
}

/// Remove an abandoned staged file only when no restore commit or rollback exists.
fn remove_uncommitted_staged_restore(
    marker_path: &Path,
    staged_path: &Path,
    rollback_path: &Path,
) -> Result<bool, BackupError> {
    if marker_path.exists() || rollback_path.exists() || !staged_path.exists() {
        return Ok(false);
    }

    fs::remove_file(staged_path)?;
    Ok(true)
}

/// Recover the original database if an interrupted restore lost its staged file
/// after moving the original database to the rollback path.
fn recover_original_database_if_stage_missing(
    database_path: &Path,
    staged_path: &Path,
    rollback_path: &Path,
) -> Result<bool, BackupError> {
    if !staged_path.exists() && !database_path.exists() && rollback_path.exists() {
        fs::rename(rollback_path, database_path)?;
        return Ok(true);
    }

    Ok(false)
}

/// Restore the original database after installing a replacement whose key could not
/// be persisted. Every move is no-replace so an existing staged or live file is preserved.
fn rollback_restore_after_key_store_failure(
    database_path: &Path,
    staged_path: &Path,
    rollback_path: &Path,
) -> Result<(), BackupError> {
    if !rollback_path.exists() {
        return Ok(());
    }

    if database_path.exists() {
        if staged_path.exists() {
            return Err(BackupError::PendingRestoreInvalid);
        }
        publish_file_without_replace(database_path, staged_path)?;
    }

    if !database_path.exists() {
        publish_file_without_replace(rollback_path, database_path)?;
    }

    Ok(())
}

/// Remove the rollback file before deleting the commit marker. If rollback cleanup
/// fails, keeping the marker lets the next startup retry finalization safely.
fn finalize_pending_restore(marker_path: &Path, rollback_path: &Path) -> Result<(), BackupError> {
    if rollback_path.exists() {
        fs::remove_file(rollback_path)?;
    }
    fs::remove_file(marker_path)?;
    Ok(())
}

/// Stage a fully verified database and its key for an atomic next-startup replacement.
pub(crate) async fn stage_restore(
    archive_path: &Path,
    database_path: &Path,
    recovery_password: &str,
) -> Result<RestoreStagingReport, BackupError> {
    // Without this process-wide guard, concurrent startup-recovery requests can race:
    // a losing request's error cleanup could delete the winning request's staged file/key.
    let _restore_guard = STAGE_RESTORE_LOCK.lock().await;
    let (marker_path, staged_path, rollback_path) = pending_restore_paths(database_path)?;
    if marker_path.exists() || rollback_path.exists() {
        return Err(BackupError::PendingRestoreExists);
    }
    // A staged file without a commit marker or rollback is an abandoned preparation.
    if remove_uncommitted_staged_restore(&marker_path, &staged_path, &rollback_path)?
        && let Ok(entry) = pending_restore_entry()
    {
        let _ = entry.delete_credential();
    }
    let parent = database_path.parent().ok_or(BackupError::InvalidFormat)?;
    if !parent.is_dir() || archive_path == database_path {
        return Err(BackupError::InvalidFormat);
    }

    let mut archive = File::open(archive_path)?;
    let header = read_header(&mut archive)?;
    let encrypted_bytes = header.encrypted_bytes;
    let key =
        derive_archive_encryption_key(&header, archive_path, database_path, recovery_password)?;
    let marker_temp_path = temp_path(parent, "restore-pending");

    let stage_result = async {
        let mut output = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&staged_path)?;
        io::copy(&mut archive, &mut output)?;
        output.sync_all()?;
        drop(output);

        let schema_version = verify_encrypted_database(&staged_path, &key).await?;
        let options = SqliteConnectOptions::new()
            .filename(&staged_path)
            .create_if_missing(false)
            .read_only(true)
            .with_sqlcipher_key(&key);
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(options)
            .await?;
        let metadata = sqlx::query(
            "SELECT format_version, schema_version FROM prm_backup_metadata WHERE id = 1",
        )
        .fetch_one(&pool)
        .await?;
        let format_version: i64 = metadata.try_get("format_version")?;
        let metadata_schema: i64 = metadata.try_get("schema_version")?;
        pool.close().await;
        if format_version != i64::from(header.format_version) || metadata_schema != schema_version {
            return Err(BackupError::InvalidFormat);
        }

        // Persist the key before publishing the marker. Publish the marker atomically
        // only after its complete contents have been flushed; it is the commit record.
        let entry = pending_restore_entry()?;
        entry
            .set_secret(&key[..])
            .map_err(|_| BackupError::RecoveryCacheUnavailable)?;
        let mut marker = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&marker_temp_path)?;
        marker.write_all(b"PRMRESTORE01")?;
        marker.sync_all()?;
        drop(marker);
        publish_file_without_replace(&marker_temp_path, &marker_path)?;
        Ok(RestoreStagingReport {
            format_version: header.format_version,
            schema_version,
            encrypted_bytes,
            integrity_verified: true,
            foreign_keys_verified: true,
            restart_required: true,
        })
    }
    .await;

    if stage_result.is_err() {
        let _ = fs::remove_file(&staged_path);
        let _ = fs::remove_file(&marker_temp_path);
        if let Ok(entry) = pending_restore_entry() {
            let _ = entry.delete_credential();
        }
    }
    stage_result
}

/// Complete a staged restore before opening the database on the next launch.
/// The marker makes this operation idempotent across process interruption.
pub(crate) async fn apply_pending_restore(database_path: &Path) -> Result<(), BackupError> {
    let (marker_path, staged_path, rollback_path) = pending_restore_paths(database_path)?;
    if !marker_path.exists() {
        return Ok(());
    }
    let marker = fs::read(&marker_path)?;
    if marker != b"PRMRESTORE01" {
        return Err(BackupError::PendingRestoreInvalid);
    }

    let entry = pending_restore_entry()?;

    // If the original DB was moved aside but the staged replacement disappeared,
    // restore the original before attempting to use the replacement key.
    if recover_original_database_if_stage_missing(database_path, &staged_path, &rollback_path)? {
        fs::remove_file(&marker_path)?;
        let _ = entry.delete_credential();
        return Ok(());
    }

    let pending_secret = Zeroizing::new(
        entry
            .get_secret()
            .map_err(|_| BackupError::PendingRestoreInvalid)?,
    );
    if pending_secret.len() != KEY_LENGTH {
        return Err(BackupError::PendingRestoreInvalid);
    }
    let mut key = Zeroizing::new([0u8; KEY_LENGTH]);
    key.copy_from_slice(&pending_secret);

    if staged_path.exists() {
        verify_encrypted_database(&staged_path, &key).await?;
        if database_path.exists() && !rollback_path.exists() {
            fs::rename(database_path, &rollback_path)?;
        } else if database_path.exists() {
            // A prior attempt may already have installed the new DB. Never overwrite
            // an unexplained live file while a rollback file also exists.
            if verify_encrypted_database(database_path, &key)
                .await
                .is_err()
            {
                return Err(BackupError::PendingRestoreInvalid);
            }
        }
        if !database_path.exists()
            && let Err(error) = fs::rename(&staged_path, database_path)
        {
            if rollback_path.exists() && !database_path.exists() {
                let _ = fs::rename(&rollback_path, database_path);
            }
            return Err(BackupError::Io(error));
        }
    }

    verify_encrypted_database(database_path, &key).await?;
    if crate::key_manager::store_database_key(database_path, &key).is_err() {
        // Preserve the pending marker and staged replacement so a later launch can retry.
        rollback_restore_after_key_store_failure(database_path, &staged_path, &rollback_path)?;
        return Err(BackupError::PendingRestoreInvalid);
    }

    finalize_pending_restore(&marker_path, &rollback_path)?;
    let _ = entry.delete_credential();
    Ok(())
}

fn derive_key(
    password: &str,
    salt: &[u8; SALT_LENGTH],
) -> Result<Zeroizing<[u8; KEY_LENGTH]>, BackupError> {
    if !(12..=1024).contains(&password.len()) {
        return Err(BackupError::InvalidPassword);
    }
    let params =
        Params::new(64 * 1024, 3, 1, Some(KEY_LENGTH)).map_err(|_| BackupError::KdfFailure)?;
    let argon = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
    let mut key = Zeroizing::new([0u8; KEY_LENGTH]);
    argon
        .hash_password_into(password.as_bytes(), salt, &mut *key)
        .map_err(|_| BackupError::KdfFailure)?;
    Ok(key)
}

fn recovery_cache_entry(archive_path: &Path) -> Result<Entry, BackupError> {
    let identity = archive_path.to_string_lossy();
    let digest = Sha256::digest(identity.as_bytes());
    let username = digest
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    create_keyring_entry("com.phonerepairmanager.desktop.backup-recovery", &username)
        .map_err(|_| BackupError::RecoveryCacheUnavailable)
}

/// Store only the derived encryption key in the OS credential store, never the password.
pub(crate) fn cache_recovery_key(
    archive_path: &Path,
    recovery_password: &str,
) -> Result<(), BackupError> {
    let mut archive = File::open(archive_path)?;
    let header = read_header(&mut archive)?;
    if header.key_mode != ArchiveKeyMode::ManualPassword {
        return Err(BackupError::InvalidFormat);
    }
    let key = derive_key(recovery_password, &header.archive_salt)?;
    let entry = recovery_cache_entry(archive_path)?;
    let mut payload = Zeroizing::new(Vec::with_capacity(SALT_LENGTH + KEY_LENGTH));
    payload.extend_from_slice(&header.archive_salt);
    payload.extend_from_slice(&key[..]);
    entry
        .set_secret(&payload)
        .map_err(|_| BackupError::RecoveryCacheUnavailable)
}

fn load_cached_recovery_key(
    archive_path: &Path,
    expected_salt: &[u8; SALT_LENGTH],
) -> Result<Zeroizing<[u8; KEY_LENGTH]>, BackupError> {
    let entry = recovery_cache_entry(archive_path)?;
    let secret = Zeroizing::new(
        entry
            .get_secret()
            .map_err(|_| BackupError::RecoveryCacheUnavailable)?,
    );
    if secret.len() != SALT_LENGTH + KEY_LENGTH || &secret[..SALT_LENGTH] != expected_salt {
        return Err(BackupError::RecoveryCacheUnavailable);
    }
    let mut key = Zeroizing::new([0u8; KEY_LENGTH]);
    key.copy_from_slice(&secret[SALT_LENGTH..]);
    Ok(key)
}

fn key_expression(key: &[u8; KEY_LENGTH]) -> String {
    let mut result = String::with_capacity(2 + KEY_LENGTH * 2 + 1);
    result.push_str("x'");
    for byte in key {
        use std::fmt::Write as _;
        let _ = write!(result, "{byte:02x}");
    }
    result.push(char::from(39));
    result
}
fn temp_path(parent: &Path, label: &str) -> PathBuf {
    let id = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    parent.join(format!(".prm-{label}-{}-{id}.tmp", std::process::id()))
}

/// Atomically publish a same-volume temporary file without replacing an existing file.
/// MoveFileW has no replace-existing flag and supports Windows removable-drive filesystems
/// that do not implement hard links.
pub(crate) fn publish_file_without_replace(source: &Path, destination: &Path) -> io::Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;

        let source_wide: Vec<u16> = source.as_os_str().encode_wide().chain(Some(0)).collect();
        let destination_wide: Vec<u16> = destination
            .as_os_str()
            .encode_wide()
            .chain(Some(0))
            .collect();
        let moved = unsafe {
            windows_sys::Win32::Storage::FileSystem::MoveFileW(
                source_wide.as_ptr(),
                destination_wide.as_ptr(),
            )
        };
        if moved == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        fs::hard_link(source, destination)?;
        fs::remove_file(source)
    }
}
fn read_header(file: &mut File) -> Result<ArchiveHeader, BackupError> {
    let mut magic = [0u8; 8];
    file.read_exact(&mut magic)
        .map_err(|_| BackupError::InvalidFormat)?;
    if &magic != MAGIC && &magic != MAGIC_V2 {
        return Err(BackupError::InvalidFormat);
    }
    let mut version = [0u8; 4];
    file.read_exact(&mut version)
        .map_err(|_| BackupError::InvalidFormat)?;
    let format_version = u32::from_le_bytes(version);

    let (key_mode, master_salt, archive_salt, header_length) = match (&magic, format_version) {
        (value, 1) if value == MAGIC => {
            let mut salt = [0u8; SALT_LENGTH];
            file.read_exact(&mut salt)
                .map_err(|_| BackupError::InvalidFormat)?;
            (ArchiveKeyMode::ManualPassword, None, salt, HEADER_LENGTH)
        }
        (value, 2) if value == MAGIC_V2 => {
            let mut identifiers = [0u8; 4];
            file.read_exact(&mut identifiers)
                .map_err(|_| BackupError::InvalidFormat)?;
            // key mode 1 = automatic recovery; KDF 1 = Argon2id v=19,
            // 64 MiB, t=3, p=1, 32-byte output. Reserved flags must be zero.
            if identifiers != [1, 1, 0, 0] {
                return Err(BackupError::UnsupportedVersion);
            }
            let mut master = [0u8; SALT_LENGTH];
            let mut archive = [0u8; SALT_LENGTH];
            file.read_exact(&mut master)
                .map_err(|_| BackupError::InvalidFormat)?;
            file.read_exact(&mut archive)
                .map_err(|_| BackupError::InvalidFormat)?;
            (
                ArchiveKeyMode::AutomaticRecovery,
                Some(master),
                archive,
                HEADER_V2_LENGTH,
            )
        }
        _ => return Err(BackupError::UnsupportedVersion),
    };

    let mut length = [0u8; 8];
    file.read_exact(&mut length)
        .map_err(|_| BackupError::InvalidFormat)?;
    let encrypted_bytes = u64::from_le_bytes(length);
    if encrypted_bytes == 0
        || encrypted_bytes > MAX_BACKUP_BYTES
        || file.metadata()?.len() != header_length + encrypted_bytes
    {
        return Err(BackupError::InvalidLength);
    }
    Ok(ArchiveHeader {
        format_version,
        key_mode,
        master_salt,
        archive_salt,
        encrypted_bytes,
    })
}

fn derive_archive_encryption_key(
    header: &ArchiveHeader,
    archive_path: &Path,
    database_path: &Path,
    recovery_secret: &str,
) -> Result<Zeroizing<[u8; KEY_LENGTH]>, BackupError> {
    match header.key_mode {
        ArchiveKeyMode::ManualPassword => {
            if recovery_secret.is_empty() {
                load_cached_recovery_key(archive_path, &header.archive_salt)
            } else {
                derive_key(recovery_secret, &header.archive_salt)
            }
        }
        ArchiveKeyMode::AutomaticRecovery => {
            let expected_master_salt = header.master_salt.ok_or(BackupError::InvalidFormat)?;
            let (master_salt, master_key) = if recovery_secret.is_empty() {
                crate::key_manager::load_automatic_backup_master(database_path)
                    .map_err(|_| BackupError::RecoveryCacheUnavailable)?
                    .ok_or(BackupError::RecoveryCacheUnavailable)?
            } else {
                let master_key = crate::backup_recovery::derive_master_key(
                    recovery_secret,
                    &expected_master_salt,
                )
                .map_err(|error| match error {
                    crate::backup_recovery::RecoveryCodeError::InvalidCode => {
                        BackupError::InvalidPassword
                    }
                    _ => BackupError::KdfFailure,
                })?;
                (expected_master_salt, master_key)
            };
            if master_salt != expected_master_salt {
                return Err(BackupError::RecoveryCacheUnavailable);
            }
            crate::backup_recovery::derive_archive_key(&master_key, &header.archive_salt)
                .map_err(|_| BackupError::KdfFailure)
        }
    }
}
async fn verify_encrypted_database(
    path: &Path,
    key: &[u8; KEY_LENGTH],
) -> Result<i64, BackupError> {
    let options = SqliteConnectOptions::new()
        .filename(path)
        .create_if_missing(false)
        .read_only(true)
        .foreign_keys(true)
        .with_sqlcipher_key(key);
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(options)
        .await?;
    let result: String = sqlx::query_scalar("PRAGMA integrity_check")
        .fetch_one(&pool)
        .await?;
    if result != "ok" {
        pool.close().await;
        return Err(BackupError::IntegrityFailure);
    }
    let violations = sqlx::query("PRAGMA foreign_key_check")
        .fetch_all(&pool)
        .await?;
    if !violations.is_empty() {
        pool.close().await;
        return Err(BackupError::ForeignKeyFailure);
    }
    let row = sqlx::query("SELECT schema_version FROM app_info WHERE id = 1")
        .fetch_one(&pool)
        .await?;
    let schema: i64 = row.try_get("schema_version")?;
    pool.close().await;
    Ok(schema)
}

/// Create a consistent SQLCipher snapshot, verify it, and publish it without overwriting.
pub(crate) async fn create_backup(
    connection: &mut SqliteConnection,
    destination: &Path,
    recovery_password: &str,
) -> Result<BackupReport, BackupError> {
    if destination.extension().and_then(|s| s.to_str()) != Some("prmbak") {
        return Err(BackupError::InvalidFormat);
    }
    let parent = destination.parent().ok_or(BackupError::InvalidFormat)?;
    if !parent.is_dir() {
        return Err(BackupError::InvalidFormat);
    }
    if destination.exists() {
        return Err(BackupError::DestinationExists);
    }

    let mut salt = [0u8; SALT_LENGTH];
    fill(&mut salt).map_err(|_| BackupError::KdfFailure)?;
    let key = derive_key(recovery_password, &salt)?;
    let key_expr = key_expression(&key);
    let snapshot = temp_path(parent, "snapshot");
    let partial = temp_path(parent, "archive");

    let mut attached = false;
    let result = async {
        // The raw-key expression is generated exclusively from our 32-byte key
        // and contains only hexadecimal characters. Bind the file path separately.
        let attach_sql = format!("ATTACH DATABASE ? AS prm_backup KEY \"{key_expr}\"");
        sqlx::query(sqlx::AssertSqlSafe(attach_sql))
            .bind(snapshot.to_string_lossy().as_ref())
            .execute(&mut *connection)
            .await?;
        attached = true;
        let _: i64 = sqlx::query_scalar("SELECT sqlcipher_export('prm_backup')")
            .fetch_one(&mut *connection)
            .await?;

        let row = sqlx::query("SELECT schema_version FROM prm_backup.app_info WHERE id = 1")
            .fetch_one(&mut *connection)
            .await?;
        let schema_version: i64 = row.try_get("schema_version")?;
        let created_at_utc: String =
            sqlx::query_scalar("SELECT strftime('%Y-%m-%dT%H:%M:%fZ','now')")
                .fetch_one(&mut *connection)
                .await?;
        sqlx::query(
            "CREATE TABLE prm_backup.prm_backup_metadata (
                id INTEGER PRIMARY KEY CHECK(id = 1),
                format_version INTEGER NOT NULL,
                created_at_utc TEXT NOT NULL,
                schema_version INTEGER NOT NULL
            )",
        )
        .execute(&mut *connection)
        .await?;
        sqlx::query("INSERT INTO prm_backup.prm_backup_metadata VALUES (1, ?, ?, ?)")
            .bind(i64::from(FORMAT_VERSION))
            .bind(&created_at_utc)
            .bind(schema_version)
            .execute(&mut *connection)
            .await?;

        let integrity: String = sqlx::query_scalar("PRAGMA prm_backup.integrity_check")
            .fetch_one(&mut *connection)
            .await?;
        if integrity != "ok" {
            return Err(BackupError::IntegrityFailure);
        }
        let fk = sqlx::query("PRAGMA prm_backup.foreign_key_check")
            .fetch_all(&mut *connection)
            .await?;
        if !fk.is_empty() {
            return Err(BackupError::ForeignKeyFailure);
        }
        sqlx::query("DETACH DATABASE prm_backup")
            .execute(&mut *connection)
            .await?;
        attached = false;

        if verify_encrypted_database(&snapshot, &key).await? != schema_version {
            return Err(BackupError::IntegrityFailure);
        }
        let encrypted_bytes = fs::metadata(&snapshot)?.len();
        if encrypted_bytes == 0 || encrypted_bytes > MAX_BACKUP_BYTES {
            return Err(BackupError::InvalidLength);
        }

        let mut input = File::open(&snapshot)?;
        let mut output = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&partial)?;
        output.write_all(MAGIC)?;
        output.write_all(&FORMAT_VERSION.to_le_bytes())?;
        output.write_all(&salt)?;
        output.write_all(&encrypted_bytes.to_le_bytes())?;
        io::copy(&mut input, &mut output)?;
        output.sync_all()?;
        drop(output);

        publish_file_without_replace(&partial, destination).map_err(|error| {
            if error.kind() == io::ErrorKind::AlreadyExists {
                BackupError::DestinationExists
            } else {
                BackupError::Io(error)
            }
        })?;
        Ok(BackupReport {
            format_version: FORMAT_VERSION,
            created_at_utc,
            schema_version,
            encrypted_bytes,
            integrity_verified: true,
            foreign_keys_verified: true,
            recovery_key_cached: false,
        })
    }
    .await;

    if attached {
        let _ = sqlx::query("DETACH DATABASE prm_backup")
            .execute(&mut *connection)
            .await;
    }
    let _ = fs::remove_file(&snapshot);
    let _ = fs::remove_file(&partial);
    match result {
        Ok(mut report) => {
            if cache_recovery_key(destination, recovery_password).is_ok() {
                report.recovery_key_cached = true;
            }
            Ok(report)
        }
        Err(error) => Err(error),
    }
}

/// Create a V2 archive using the configured automatic-recovery master key.
/// Every archive receives an independent random salt and derived SQLCipher key.
pub(crate) async fn create_automatic_backup(
    connection: &mut SqliteConnection,
    database_path: &Path,
    destination: &Path,
) -> Result<BackupReport, BackupError> {
    let (master_salt, master_key) = crate::key_manager::load_automatic_backup_master(database_path)
        .map_err(|_| BackupError::RecoveryCacheUnavailable)?
        .ok_or(BackupError::RecoveryCacheUnavailable)?;
    create_automatic_backup_with_master(
        connection,
        database_path,
        destination,
        master_salt,
        master_key,
    )
    .await
}

async fn create_automatic_backup_with_master(
    connection: &mut SqliteConnection,
    _database_path: &Path,
    destination: &Path,
    master_salt: [u8; SALT_LENGTH],
    master_key: Zeroizing<[u8; KEY_LENGTH]>,
) -> Result<BackupReport, BackupError> {
    if destination.extension().and_then(|s| s.to_str()) != Some("prmbak") {
        return Err(BackupError::InvalidFormat);
    }
    let parent = destination.parent().ok_or(BackupError::InvalidFormat)?;
    if !parent.is_dir() {
        return Err(BackupError::InvalidFormat);
    }
    if destination.exists() {
        return Err(BackupError::DestinationExists);
    }

    let mut archive_salt = [0u8; SALT_LENGTH];
    fill(&mut archive_salt).map_err(|_| BackupError::KdfFailure)?;
    let key = crate::backup_recovery::derive_archive_key(&master_key, &archive_salt)
        .map_err(|_| BackupError::KdfFailure)?;
    let key_expr = key_expression(&key);
    let snapshot = temp_path(parent, "snapshot");
    let partial = temp_path(parent, "archive");

    let mut attached = false;
    let result = async {
        // The raw-key expression is generated exclusively from our 32-byte key
        // and contains only hexadecimal characters. Bind the file path separately.
        let attach_sql = format!("ATTACH DATABASE ? AS prm_backup KEY \"{key_expr}\"");
        sqlx::query(sqlx::AssertSqlSafe(attach_sql))
            .bind(snapshot.to_string_lossy().as_ref())
            .execute(&mut *connection)
            .await?;
        attached = true;
        let _: i64 = sqlx::query_scalar("SELECT sqlcipher_export('prm_backup')")
            .fetch_one(&mut *connection)
            .await?;

        let row = sqlx::query("SELECT schema_version FROM prm_backup.app_info WHERE id = 1")
            .fetch_one(&mut *connection)
            .await?;
        let schema_version: i64 = row.try_get("schema_version")?;
        let created_at_utc: String =
            sqlx::query_scalar("SELECT strftime('%Y-%m-%dT%H:%M:%fZ','now')")
                .fetch_one(&mut *connection)
                .await?;
        sqlx::query(
            "CREATE TABLE prm_backup.prm_backup_metadata (
                id INTEGER PRIMARY KEY CHECK(id = 1),
                format_version INTEGER NOT NULL,
                created_at_utc TEXT NOT NULL,
                schema_version INTEGER NOT NULL
            )",
        )
        .execute(&mut *connection)
        .await?;
        sqlx::query("INSERT INTO prm_backup.prm_backup_metadata VALUES (1, ?, ?, ?)")
            .bind(2i64)
            .bind(&created_at_utc)
            .bind(schema_version)
            .execute(&mut *connection)
            .await?;

        let integrity: String = sqlx::query_scalar("PRAGMA prm_backup.integrity_check")
            .fetch_one(&mut *connection)
            .await?;
        if integrity != "ok" {
            return Err(BackupError::IntegrityFailure);
        }
        let fk = sqlx::query("PRAGMA prm_backup.foreign_key_check")
            .fetch_all(&mut *connection)
            .await?;
        if !fk.is_empty() {
            return Err(BackupError::ForeignKeyFailure);
        }
        sqlx::query("DETACH DATABASE prm_backup")
            .execute(&mut *connection)
            .await?;
        attached = false;

        if verify_encrypted_database(&snapshot, &key).await? != schema_version {
            return Err(BackupError::IntegrityFailure);
        }
        let encrypted_bytes = fs::metadata(&snapshot)?.len();
        if encrypted_bytes == 0 || encrypted_bytes > MAX_BACKUP_BYTES {
            return Err(BackupError::InvalidLength);
        }

        let mut input = File::open(&snapshot)?;
        let mut output = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&partial)?;
        output.write_all(MAGIC_V2)?;
        output.write_all(&2u32.to_le_bytes())?;
        output.write_all(&[1, 1, 0, 0])?;
        output.write_all(&master_salt)?;
        output.write_all(&archive_salt)?;
        output.write_all(&encrypted_bytes.to_le_bytes())?;
        io::copy(&mut input, &mut output)?;
        output.sync_all()?;
        drop(output);

        publish_file_without_replace(&partial, destination).map_err(|error| {
            if error.kind() == io::ErrorKind::AlreadyExists {
                BackupError::DestinationExists
            } else {
                BackupError::Io(error)
            }
        })?;
        Ok(BackupReport {
            format_version: 2,
            created_at_utc,
            schema_version,
            encrypted_bytes,
            integrity_verified: true,
            foreign_keys_verified: true,
            recovery_key_cached: false,
        })
    }
    .await;

    if attached {
        let _ = sqlx::query("DETACH DATABASE prm_backup")
            .execute(&mut *connection)
            .await;
    }
    let _ = fs::remove_file(&snapshot);
    let _ = fs::remove_file(&partial);
    result
}

/// Validate password, archive framing, SQLCipher authentication, integrity and FK constraints.
pub(crate) async fn validate_backup(
    archive_path: &Path,
    database_path: &Path,
    recovery_password: &str,
) -> Result<BackupValidationReport, BackupError> {
    let parent = archive_path.parent().ok_or(BackupError::InvalidFormat)?;
    let mut archive = File::open(archive_path)?;
    let header = read_header(&mut archive)?;
    let encrypted_bytes = header.encrypted_bytes;
    let key =
        derive_archive_encryption_key(&header, archive_path, database_path, recovery_password)?;
    let snapshot = temp_path(parent, "verify");

    let result = async {
        let mut output = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&snapshot)?;
        io::copy(&mut archive, &mut output)?;
        output.sync_all()?;
        drop(output);

        let schema_version = verify_encrypted_database(&snapshot, &key).await?;
        let options = SqliteConnectOptions::new()
            .filename(&snapshot)
            .create_if_missing(false)
            .read_only(true)
            .with_sqlcipher_key(&key);
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(options)
            .await?;
        let metadata = sqlx::query(
            "SELECT format_version, schema_version FROM prm_backup_metadata WHERE id = 1",
        )
        .fetch_one(&pool)
        .await?;
        let format_version: i64 = metadata.try_get("format_version")?;
        let metadata_schema: i64 = metadata.try_get("schema_version")?;
        pool.close().await;
        if format_version != i64::from(header.format_version) || metadata_schema != schema_version {
            return Err(BackupError::InvalidFormat);
        }
        Ok(BackupValidationReport {
            format_version: header.format_version,
            schema_version,
            encrypted_bytes,
            integrity_verified: true,
            foreign_keys_verified: true,
        })
    }
    .await;
    let _ = fs::remove_file(&snapshot);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_staged_restore_recovers_original_database_from_rollback() {
        let directory = std::env::temp_dir().join(format!(
            "prm-restore-rollback-recovery-{}-{}",
            std::process::id(),
            TEMP_COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&directory).unwrap();

        let database_path = directory.join("phone_repair_manager.db");
        let staged_path = directory.join(".prm-restore.database");
        let rollback_path = directory.join(".prm-restore.rollback");

        fs::write(&rollback_path, b"original encrypted database").unwrap();

        assert!(
            recover_original_database_if_stage_missing(
                &database_path,
                &staged_path,
                &rollback_path
            )
            .unwrap()
        );

        assert_eq!(
            fs::read(&database_path).unwrap(),
            b"original encrypted database"
        );
        assert!(!rollback_path.exists());
        assert!(!staged_path.exists());

        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn rollback_recovery_does_not_replace_an_existing_database_or_staged_file() {
        let directory = std::env::temp_dir().join(format!(
            "prm-restore-rollback-guards-{}-{}",
            std::process::id(),
            TEMP_COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&directory).unwrap();

        let database_path = directory.join("phone_repair_manager.db");
        let staged_path = directory.join(".prm-restore.database");
        let rollback_path = directory.join(".prm-restore.rollback");

        fs::write(&database_path, b"live database").unwrap();
        fs::write(&rollback_path, b"rollback database").unwrap();
        assert!(
            !recover_original_database_if_stage_missing(
                &database_path,
                &staged_path,
                &rollback_path
            )
            .unwrap()
        );
        assert_eq!(fs::read(&database_path).unwrap(), b"live database");
        assert_eq!(fs::read(&rollback_path).unwrap(), b"rollback database");

        fs::remove_file(&database_path).unwrap();
        fs::write(&staged_path, b"staged database").unwrap();
        assert!(
            !recover_original_database_if_stage_missing(
                &database_path,
                &staged_path,
                &rollback_path
            )
            .unwrap()
        );
        assert!(!database_path.exists());
        assert_eq!(fs::read(&staged_path).unwrap(), b"staged database");
        assert_eq!(fs::read(&rollback_path).unwrap(), b"rollback database");

        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn abandoned_staged_restore_is_removed_only_without_marker_or_rollback() {
        let directory = std::env::temp_dir().join(format!(
            "prm-restore-abandoned-stage-{}-{}",
            std::process::id(),
            TEMP_COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&directory).unwrap();

        let marker_path = directory.join(".prm-restore.pending");
        let staged_path = directory.join(".prm-restore.database");
        let rollback_path = directory.join(".prm-restore.rollback");

        fs::write(&staged_path, b"uncommitted staged database").unwrap();
        assert!(
            remove_uncommitted_staged_restore(&marker_path, &staged_path, &rollback_path).unwrap()
        );
        assert!(!staged_path.exists());

        fs::write(&staged_path, b"committed staged database").unwrap();
        fs::write(&marker_path, b"PRMRESTORE01").unwrap();
        assert!(
            !remove_uncommitted_staged_restore(&marker_path, &staged_path, &rollback_path).unwrap()
        );
        assert_eq!(
            fs::read(&staged_path).unwrap(),
            b"committed staged database"
        );

        fs::remove_file(&marker_path).unwrap();
        fs::write(&rollback_path, b"original database").unwrap();
        assert!(
            !remove_uncommitted_staged_restore(&marker_path, &staged_path, &rollback_path).unwrap()
        );
        assert_eq!(
            fs::read(&staged_path).unwrap(),
            b"committed staged database"
        );

        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn restore_finalization_keeps_marker_when_rollback_cleanup_fails() {
        let directory = std::env::temp_dir().join(format!(
            "prm-restore-finalize-failure-{}-{}",
            std::process::id(),
            TEMP_COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&directory).unwrap();

        let marker_path = directory.join(".prm-restore.pending");
        let rollback_path = directory.join(".prm-restore.rollback");
        fs::write(&marker_path, b"PRMRESTORE01").unwrap();
        fs::create_dir(&rollback_path).unwrap();

        assert!(finalize_pending_restore(&marker_path, &rollback_path).is_err());
        assert!(marker_path.exists());
        assert!(rollback_path.exists());

        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn restore_finalization_removes_rollback_before_marker() {
        let directory = std::env::temp_dir().join(format!(
            "prm-restore-finalize-success-{}-{}",
            std::process::id(),
            TEMP_COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&directory).unwrap();

        let marker_path = directory.join(".prm-restore.pending");
        let rollback_path = directory.join(".prm-restore.rollback");
        fs::write(&marker_path, b"PRMRESTORE01").unwrap();
        fs::write(&rollback_path, b"original encrypted database").unwrap();

        finalize_pending_restore(&marker_path, &rollback_path).unwrap();
        assert!(!rollback_path.exists());
        assert!(!marker_path.exists());

        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn key_store_failure_rollback_restores_original_and_preserves_replacement() {
        let directory = std::env::temp_dir().join(format!(
            "prm-restore-key-rollback-{}-{}",
            std::process::id(),
            TEMP_COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&directory).unwrap();

        let database_path = directory.join("phone_repair_manager.db");
        let staged_path = directory.join(".prm-restore.database");
        let rollback_path = directory.join(".prm-restore.rollback");
        fs::write(&database_path, b"replacement database").unwrap();
        fs::write(&rollback_path, b"original database").unwrap();

        rollback_restore_after_key_store_failure(&database_path, &staged_path, &rollback_path)
            .unwrap();

        assert_eq!(fs::read(&database_path).unwrap(), b"original database");
        assert_eq!(fs::read(&staged_path).unwrap(), b"replacement database");
        assert!(!rollback_path.exists());

        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn key_store_failure_rollback_never_overwrites_an_existing_staged_file() {
        let directory = std::env::temp_dir().join(format!(
            "prm-restore-key-rollback-guard-{}-{}",
            std::process::id(),
            TEMP_COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&directory).unwrap();

        let database_path = directory.join("phone_repair_manager.db");
        let staged_path = directory.join(".prm-restore.database");
        let rollback_path = directory.join(".prm-restore.rollback");
        fs::write(&database_path, b"replacement database").unwrap();
        fs::write(&staged_path, b"pre-existing staged file").unwrap();
        fs::write(&rollback_path, b"original database").unwrap();

        assert!(matches!(
            rollback_restore_after_key_store_failure(&database_path, &staged_path, &rollback_path),
            Err(BackupError::PendingRestoreInvalid)
        ));

        assert_eq!(fs::read(&database_path).unwrap(), b"replacement database");
        assert_eq!(fs::read(&staged_path).unwrap(), b"pre-existing staged file");
        assert_eq!(fs::read(&rollback_path).unwrap(), b"original database");

        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn key_store_failure_rollback_restores_original_when_live_path_is_absent() {
        let directory = std::env::temp_dir().join(format!(
            "prm-restore-key-rollback-missing-live-{}-{}",
            std::process::id(),
            TEMP_COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&directory).unwrap();

        let database_path = directory.join("phone_repair_manager.db");
        let staged_path = directory.join(".prm-restore.database");
        let rollback_path = directory.join(".prm-restore.rollback");
        fs::write(&staged_path, b"replacement database").unwrap();
        fs::write(&rollback_path, b"original database").unwrap();

        rollback_restore_after_key_store_failure(&database_path, &staged_path, &rollback_path)
            .unwrap();

        assert_eq!(fs::read(&database_path).unwrap(), b"original database");
        assert_eq!(fs::read(&staged_path).unwrap(), b"replacement database");
        assert!(!rollback_path.exists());

        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn argon2id_key_derivation_is_deterministic_and_salt_specific() {
        let salt = [0x42; SALT_LENGTH];
        let first = derive_key("long recovery phrase for testing", &salt).unwrap();
        let second = derive_key("long recovery phrase for testing", &salt).unwrap();
        assert_eq!(&first[..], &second[..]);
        let other = derive_key("long recovery phrase for testing", &[0x24; SALT_LENGTH]).unwrap();
        assert_ne!(&first[..], &other[..]);
    }

    #[test]
    fn recovery_password_policy_is_enforced() {
        let salt = [0x42; SALT_LENGTH];
        assert!(matches!(
            derive_key("short", &salt),
            Err(BackupError::InvalidPassword)
        ));
        assert!(matches!(
            derive_key(&"x".repeat(1025), &salt),
            Err(BackupError::InvalidPassword)
        ));
    }

    #[test]
    fn archive_header_rejects_invalid_magic_and_version() {
        let directory =
            std::env::temp_dir().join(format!("prm-backup-test-{}", std::process::id()));
        fs::create_dir_all(&directory).unwrap();
        let path = directory.join("bad.prmbak");
        fs::write(&path, b"NOTAPRMB").unwrap();
        assert!(matches!(
            read_header(&mut File::open(&path).unwrap()),
            Err(BackupError::InvalidFormat)
        ));
        let _ = fs::remove_dir_all(directory);
    }

    #[test]
    fn automatic_v2_header_parses_only_the_supported_key_mode_and_kdf() {
        let directory = std::env::temp_dir().join(format!(
            "prm-backup-v2-header-{}-{}",
            std::process::id(),
            TEMP_COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&directory).unwrap();
        let path = directory.join("automatic.prmbak");
        let mut bytes = Vec::new();
        bytes.extend_from_slice(MAGIC_V2);
        bytes.extend_from_slice(&2u32.to_le_bytes());
        bytes.extend_from_slice(&[1, 1, 0, 0]);
        bytes.extend_from_slice(&[0x31; SALT_LENGTH]);
        bytes.extend_from_slice(&[0x42; SALT_LENGTH]);
        bytes.extend_from_slice(&1u64.to_le_bytes());
        bytes.push(0xAA);
        fs::write(&path, &bytes).unwrap();

        let header = read_header(&mut File::open(&path).unwrap()).unwrap();
        assert_eq!(header.format_version, 2);
        assert_eq!(header.key_mode, ArchiveKeyMode::AutomaticRecovery);
        assert_eq!(header.master_salt, Some([0x31; SALT_LENGTH]));
        assert_eq!(header.archive_salt, [0x42; SALT_LENGTH]);
        assert_eq!(header.encrypted_bytes, 1);

        for identifier_offset in 0..4 {
            let mut unsupported = bytes.clone();
            unsupported[12 + identifier_offset] = if unsupported[12 + identifier_offset] == 0 {
                1
            } else {
                0
            };
            fs::write(&path, &unsupported).unwrap();
            assert!(
                matches!(
                    read_header(&mut File::open(&path).unwrap()),
                    Err(BackupError::UnsupportedVersion)
                ),
                "V2 identifier byte at offset {identifier_offset} must be rejected"
            );
        }
        let _ = fs::remove_dir_all(directory);
    }

    #[test]
    fn automatic_v2_archive_key_uses_the_recovery_code_and_both_salts() {
        let recovery_code = crate::backup_recovery::generate_recovery_code().unwrap();
        let master_salt = [0x31; SALT_LENGTH];
        let archive_salt = [0x42; SALT_LENGTH];
        let header = ArchiveHeader {
            format_version: 2,
            key_mode: ArchiveKeyMode::AutomaticRecovery,
            master_salt: Some(master_salt),
            archive_salt,
            encrypted_bytes: 1,
        };
        let master =
            crate::backup_recovery::derive_master_key(&recovery_code, &master_salt).unwrap();
        let expected = crate::backup_recovery::derive_archive_key(&master, &archive_salt).unwrap();
        let actual = derive_archive_encryption_key(
            &header,
            Path::new("not-used-for-recovery-code.prmbak"),
            Path::new("not-used-database.db"),
            &recovery_code,
        )
        .unwrap();
        assert_eq!(&actual[..], &expected[..]);
    }
    #[test]
    fn every_truncated_v1_archive_header_prefix_is_rejected() {
        let directory = std::env::temp_dir().join(format!(
            "prm-backup-header-truncation-{}-{}",
            std::process::id(),
            TEMP_COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&directory).unwrap();

        let mut complete_header = Vec::with_capacity(HEADER_LENGTH as usize);
        complete_header.extend_from_slice(MAGIC);
        complete_header.extend_from_slice(&FORMAT_VERSION.to_le_bytes());
        complete_header.extend_from_slice(&[0x5a; SALT_LENGTH]);
        complete_header.extend_from_slice(&1u64.to_le_bytes());
        assert_eq!(complete_header.len(), HEADER_LENGTH as usize);

        for prefix_length in 0..complete_header.len() {
            let path = directory.join(format!("truncated-{prefix_length}.prmbak"));
            fs::write(&path, &complete_header[..prefix_length]).unwrap();
            let mut file = File::open(&path).unwrap();
            assert!(
                matches!(read_header(&mut file), Err(BackupError::InvalidFormat)),
                "truncated header with {prefix_length} bytes must be rejected"
            );
        }

        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn every_truncated_v2_archive_header_prefix_is_rejected() {
        let directory = std::env::temp_dir().join(format!(
            "prm-backup-v2-header-truncation-{}-{}",
            std::process::id(),
            TEMP_COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&directory).unwrap();

        let mut complete_header = Vec::with_capacity(HEADER_V2_LENGTH as usize);
        complete_header.extend_from_slice(MAGIC_V2);
        complete_header.extend_from_slice(&2u32.to_le_bytes());
        complete_header.extend_from_slice(&[1, 1, 0, 0]);
        complete_header.extend_from_slice(&[0x37; SALT_LENGTH]);
        complete_header.extend_from_slice(&[0x5a; SALT_LENGTH]);
        complete_header.extend_from_slice(&1u64.to_le_bytes());
        assert_eq!(complete_header.len(), HEADER_V2_LENGTH as usize);

        for prefix_length in 0..complete_header.len() {
            let path = directory.join(format!("truncated-v2-{prefix_length}.prmbak"));
            fs::write(&path, &complete_header[..prefix_length]).unwrap();
            let mut file = File::open(&path).unwrap();
            assert!(
                matches!(read_header(&mut file), Err(BackupError::InvalidFormat)),
                "truncated v2 header with {prefix_length} bytes must be rejected"
            );
        }

        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn no_replace_publication_is_atomic_and_preserves_existing_destination() {
        let directory = std::env::temp_dir().join(format!(
            "prm-backup-publish-{}-{}",
            std::process::id(),
            TEMP_COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&directory).unwrap();
        let first = directory.join("first.partial");
        let second = directory.join("second.partial");
        let destination = directory.join("published.prmbak");
        fs::write(&first, b"verified archive one").unwrap();
        publish_file_without_replace(&first, &destination).unwrap();
        assert!(!first.exists());
        assert_eq!(fs::read(&destination).unwrap(), b"verified archive one");

        fs::write(&second, b"verified archive two").unwrap();
        let error = publish_file_without_replace(&second, &destination).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
        assert!(second.exists());
        assert_eq!(fs::read(&destination).unwrap(), b"verified archive one");
        let _ = fs::remove_dir_all(directory);
    }

    #[test]
    fn sqlcipher_key_expression_uses_raw_key_syntax() {
        let key = [0xab; KEY_LENGTH];
        assert_eq!(
            key_expression(&key),
            format!("x'{}'", "ab".repeat(KEY_LENGTH))
        );
    }

    #[test]
    fn encrypted_backup_round_trip_preserves_data_and_rejects_wrong_password() {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async {
                let directory = std::env::temp_dir().join(format!(
                    "prm-backup-roundtrip-{}-{}",
                    std::process::id(),
                    TEMP_COUNTER.fetch_add(1, Ordering::Relaxed)
                ));
                fs::create_dir_all(&directory).unwrap();
                let source_path = directory.join("source.db");
                let archive_path = directory.join("shop.prmbak");
                let restored_path = directory.join("restored.db");
                let database_key = [0x5a; KEY_LENGTH];
                let options = SqliteConnectOptions::new()
                    .filename(&source_path)
                    .create_if_missing(true)
                    .foreign_keys(true)
                    .with_sqlcipher_key(&database_key);
                let pool = SqlitePoolOptions::new()
                    .max_connections(1)
                    .connect_with(options)
                    .await
                    .unwrap();
                sqlx::query("CREATE TABLE app_info (id INTEGER PRIMARY KEY, schema_version INTEGER NOT NULL)")
                    .execute(&pool).await.unwrap();
                sqlx::query("INSERT INTO app_info (id, schema_version) VALUES (1, 3)")
                    .execute(&pool).await.unwrap();
                sqlx::query("CREATE TABLE backup_probe (id INTEGER PRIMARY KEY, value TEXT NOT NULL)")
                    .execute(&pool).await.unwrap();
                sqlx::query("INSERT INTO backup_probe (value) VALUES ('preserved row')")
                    .execute(&pool).await.unwrap();

                let mut connection = pool.acquire().await.unwrap();
                let report = create_backup(
                    &mut connection,
                    &archive_path,
                    "backup recovery password for tests",
                ).await.unwrap();

                let automatic_archive = directory.join("automatic.prmbak");
                let recovery_code = crate::backup_recovery::generate_recovery_code().unwrap();
                let master_salt = [0x37; SALT_LENGTH];
                let master_key =
                    crate::backup_recovery::derive_master_key(&recovery_code, &master_salt)
                        .unwrap();
                let automatic_report = create_automatic_backup_with_master(
                    &mut connection,
                    &source_path,
                    &automatic_archive,
                    master_salt,
                    master_key,
                )
                .await
                .unwrap();
                assert_eq!(automatic_report.format_version, 2);
                assert!(automatic_report.integrity_verified);
                assert!(automatic_report.foreign_keys_verified);
                let automatic_validation = validate_backup(
                    &automatic_archive,
                    &source_path,
                    &recovery_code,
                )
                .await
                .unwrap();
                assert_eq!(automatic_validation.format_version, 2);
                assert_eq!(automatic_validation.schema_version, 3);
                assert!(automatic_validation.integrity_verified);
                assert!(report.integrity_verified);
                assert!(report.foreign_keys_verified);
                assert_eq!(report.schema_version, 3);
                drop(connection);
                pool.close().await;

                let validation = validate_backup(
                    &archive_path,
                    &source_path,
                    "backup recovery password for tests",
                ).await.unwrap();
                assert!(validation.integrity_verified);
                assert_eq!(validation.schema_version, 3);
                assert!(validate_backup(
                    &archive_path,
                    &source_path,
                    "incorrect recovery password",
                ).await.is_err());

                // A modified ciphertext byte must fail authenticated SQLCipher validation.
                let corrupted_archive = directory.join("corrupted.prmbak");
                let mut corrupted_bytes = fs::read(&archive_path).unwrap();
                let last_byte = corrupted_bytes.len() - 1;
                corrupted_bytes[last_byte] ^= 0x01;
                fs::write(&corrupted_archive, &corrupted_bytes).unwrap();
                assert!(
                    validate_backup(
                        &corrupted_archive,
                        &source_path,
                        "backup recovery password for tests",
                    )
                    .await
                    .is_err(),
                    "a one-bit ciphertext modification must not validate"
                );

                // A corrupted archive must not leave a staged database or commit marker.
                // This exercises stage_restore's failure cleanup without requiring a
                // successful OS credential-store write in the test environment.
                assert!(
                    stage_restore(
                        &corrupted_archive,
                        &restored_path,
                        "backup recovery password for tests",
                    )
                    .await
                    .is_err()
                );
                let (restore_marker, restore_staged, restore_rollback) =
                    pending_restore_paths(&restored_path).unwrap();
                assert!(!restore_marker.exists());
                assert!(!restore_staged.exists());
                assert!(!restore_rollback.exists());

                // Extract the verified SQLCipher payload and prove its rows survive export.
                let mut archive = File::open(&archive_path).unwrap();
                let header = read_header(&mut archive).unwrap();
                let salt = header.archive_salt;
                let mut restored = OpenOptions::new().write(true).create_new(true)
                    .open(&restored_path).unwrap();
                io::copy(&mut archive, &mut restored).unwrap();
                restored.sync_all().unwrap();
                drop(restored);
                let recovery_key = derive_key("backup recovery password for tests", &salt).unwrap();
                let restored_options = SqliteConnectOptions::new()
                    .filename(&restored_path)
                    .create_if_missing(false)
                    .read_only(true)
                    .with_sqlcipher_key(&recovery_key);
                let restored_pool = SqlitePoolOptions::new()
                    .max_connections(1)
                    .connect_with(restored_options)
                    .await
                    .unwrap();
                let value: String = sqlx::query_scalar("SELECT value FROM backup_probe WHERE id = 1")
                    .fetch_one(&restored_pool).await.unwrap();
                assert_eq!(value, "preserved row");
                restored_pool.close().await;

                assert!(matches!(
                    create_backup(
                        &mut SqlitePoolOptions::new().max_connections(1)
                            .connect("sqlite::memory:").await.unwrap()
                            .acquire().await.unwrap(),
                        &archive_path,
                        "another recovery password for tests",
                    ).await,
                    Err(BackupError::DestinationExists)
                ));
                let _ = fs::remove_dir_all(directory);
            });
    }
}
