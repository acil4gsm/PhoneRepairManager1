//! Daily encrypted backup scheduling, external mirroring, and bounded retention.
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

use sha2::{Digest, Sha256};

use serde::{Deserialize, Serialize};
use tauri::Manager;

use crate::{backup, startup::AppStartupState};

const BACKUP_FOLDER: &str = "Backups/Automatic";
const CONFIG_FILE: &str = "backup-automation.json";
const SCHEDULE_HOUR: u16 = 2;
const POLL_SECONDS: u64 = 30;
static TEMP_ID: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct AutomationConfig {
    external_directory: Option<PathBuf>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct LocalDateTime {
    year: u16,
    month: u16,
    day: u16,
    hour: u16,
}

impl LocalDateTime {
    fn date_key(self) -> String {
        format!("{:04}{:02}{:02}", self.year, self.month, self.day)
    }

    fn archive_name(self) -> String {
        format!("auto-{}.prmbak", self.date_key())
    }
}

#[cfg(windows)]
fn local_now() -> Option<LocalDateTime> {
    #[allow(dead_code)]
    #[repr(C)]
    struct SystemTime {
        year: u16,
        month: u16,
        day_of_week: u16,
        day: u16,
        hour: u16,
        minute: u16,
        second: u16,
        milliseconds: u16,
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetLocalTime(time: *mut SystemTime);
    }
    let mut value = SystemTime {
        year: 0,
        month: 0,
        day_of_week: 0,
        day: 0,
        hour: 0,
        minute: 0,
        second: 0,
        milliseconds: 0,
    };
    // GetLocalTime writes a fixed-size SYSTEMTIME structure supplied by us.
    unsafe { GetLocalTime(&mut value) };
    if !(1601..=9999).contains(&value.year)
        || !(1..=12).contains(&value.month)
        || !(1..=31).contains(&value.day)
    {
        return None;
    }
    Some(LocalDateTime {
        year: value.year,
        month: value.month,
        day: value.day,
        hour: value.hour,
    })
}

#[cfg(not(windows))]
fn local_now() -> Option<LocalDateTime> {
    None
}

fn replace_config_file(source: &Path, destination: &Path) -> Result<(), io::Error> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        let source_wide: Vec<u16> = source.as_os_str().encode_wide().chain(Some(0)).collect();
        let destination_wide: Vec<u16> = destination
            .as_os_str()
            .encode_wide()
            .chain(Some(0))
            .collect();
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn MoveFileExW(existing: *const u16, new_name: *const u16, flags: u32) -> i32;
        }
        const MOVEFILE_REPLACE_EXISTING: u32 = 0x1;
        const MOVEFILE_WRITE_THROUGH: u32 = 0x8;
        // Both paths are NUL-terminated UTF-16 buffers owned for this call.
        let result = unsafe {
            MoveFileExW(
                source_wide.as_ptr(),
                destination_wide.as_ptr(),
                MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
            )
        };
        if result == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        fs::rename(source, destination)
    }
}

fn config_path(app_data_dir: &Path) -> PathBuf {
    app_data_dir.join(CONFIG_FILE)
}

fn load_config(app_data_dir: &Path) -> Result<AutomationConfig, io::Error> {
    let path = config_path(app_data_dir);
    match fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(AutomationConfig::default()),
        Err(error) => Err(error),
    }
}

fn save_config(app_data_dir: &Path, config: &AutomationConfig) -> Result<(), io::Error> {
    fs::create_dir_all(app_data_dir)?;
    let bytes = serde_json::to_vec_pretty(config)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
    let id = TEMP_ID.fetch_add(1, Ordering::Relaxed);
    let temporary = app_data_dir.join(format!(".{CONFIG_FILE}.{}.{}.tmp", std::process::id(), id));
    let result = (|| {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)?;
        file.write_all(&bytes)?;
        file.sync_all()?;
        drop(file);
        replace_config_file(&temporary, &config_path(app_data_dir))?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}

/// Stores a user-selected external backup directory without touching the database.
pub(crate) fn set_external_directory(
    app_data_dir: &Path,
    requested: Option<&Path>,
) -> Result<Option<PathBuf>, io::Error> {
    let canonical = match requested {
        Some(path) => {
            if !path.is_absolute() || !path.is_dir() {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "external backup directory must exist",
                ));
            }
            let path = fs::canonicalize(path)?;
            let internal_root =
                fs::canonicalize(app_data_dir).unwrap_or_else(|_| app_data_dir.to_path_buf());
            if path.starts_with(&internal_root) {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "external backup directory must be outside application data",
                ));
            }
            let probe_id = TEMP_ID.fetch_add(1, Ordering::Relaxed);
            let probe = path.join(format!(
                ".prm-write-test-{}-{probe_id}.tmp",
                std::process::id()
            ));
            let file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&probe)?;
            drop(file);
            fs::remove_file(probe)?;
            Some(path)
        }
        None => None,
    };
    let config = AutomationConfig {
        external_directory: canonical.clone(),
    };
    save_config(app_data_dir, &config)?;
    Ok(canonical)
}

pub(crate) fn external_directory(app_data_dir: &Path) -> Result<Option<PathBuf>, io::Error> {
    Ok(load_config(app_data_dir)?.external_directory)
}

fn archive_date(name: &str) -> Option<(i32, u32, u32)> {
    let digits = name.strip_prefix("auto-")?.strip_suffix(".prmbak")?;
    if digits.len() != 8 || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let year = digits[0..4].parse::<i32>().ok()?;
    let month = digits[4..6].parse::<u32>().ok()?;
    let day = digits[6..8].parse::<u32>().ok()?;
    if !(1601..=9999).contains(&year)
        || !(1..=12).contains(&month)
        || day == 0
        || day > days_in_month(year, month)
    {
        return None;
    }
    Some((year, month, day))
}

fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        _ => 0,
    }
}

fn days_from_civil(year: i32, month: u32, day: u32) -> i64 {
    let year = year - if month <= 2 { 1 } else { 0 };
    let era = year.div_euclid(400);
    let year_of_era = year - era * 400;
    let adjusted_month = month as i32 + if month > 2 { -3 } else { 9 };
    let day_of_year = (153 * adjusted_month + 2) / 5 + day as i32 - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    (era * 146097 + day_of_era - 719468) as i64
}

fn civil_from_days(days: i64) -> (i32, u32, u32) {
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let day_of_era = z - era * 146097;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36524 - day_of_era / 146096) / 365;
    let mut year = (year_of_era + era * 400) as i32;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = (day_of_year - (153 * month_prime + 2) / 5 + 1) as u32;
    let month = (month_prime + if month_prime < 10 { 3 } else { -9 }) as u32;
    year += if month <= 2 { 1 } else { 0 };
    (year, month, day)
}

/// Select 30 daily, 8 weekly, and 12 monthly restore points from one destination.
fn retention_plan(names: &[String]) -> BTreeSet<String> {
    let mut dated: Vec<(String, i64, i32, u32)> = names
        .iter()
        .filter_map(|name| {
            let (year, month, day) = archive_date(name)?;
            Some((name.clone(), days_from_civil(year, month, day), year, month))
        })
        .collect();
    dated.sort_by(|left, right| right.1.cmp(&left.1).then_with(|| right.0.cmp(&left.0)));
    let mut keep = BTreeSet::new();
    if dated.is_empty() {
        return keep;
    }

    for (name, _, _, _) in dated.iter().take(30) {
        keep.insert(name.clone());
    }
    let daily_cutoff = dated.get(29).map(|item| item.1).unwrap_or(i64::MIN);

    let mut weekly = BTreeMap::<i64, (String, i64)>::new();
    for (name, ordinal, _, _) in dated.iter().filter(|item| item.1 < daily_cutoff) {
        // 1970-01-01 was Thursday; convert to Monday-based week start.
        let weekday_from_monday = (ordinal + 3).rem_euclid(7);
        let week_start = *ordinal - weekday_from_monday;
        weekly
            .entry(week_start)
            .or_insert_with(|| (name.clone(), *ordinal));
    }
    let weekly_values: Vec<(String, i64)> = weekly.into_values().rev().collect();
    for (name, _) in weekly_values.iter().take(8) {
        keep.insert(name.clone());
    }
    let monthly_cutoff = weekly_values
        .iter()
        .take(8)
        .next_back()
        .map(|item| item.1)
        .unwrap_or(daily_cutoff);

    let mut monthly = BTreeMap::<i32, String>::new();
    for (name, _, year, month) in dated.iter().filter(|item| item.1 < monthly_cutoff) {
        monthly
            .entry(*year * 12 + *month as i32)
            .or_insert_with(|| name.clone());
    }
    for name in monthly.into_values().rev().take(12) {
        keep.insert(name);
    }
    // Never allow retention to remove every recoverable archive.
    if keep.is_empty()
        && let Some((name, _, _, _)) = dated.first()
    {
        keep.insert(name.clone());
    }
    keep
}

fn list_archives(directory: &Path) -> Result<Vec<PathBuf>, io::Error> {
    let mut archives = Vec::new();
    if !directory.is_dir() {
        return Ok(archives);
    }
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_file()
            && path.extension().and_then(|extension| extension.to_str()) == Some("prmbak")
            && path
                .file_name()
                .and_then(|name| name.to_str())
                .and_then(archive_date)
                .is_some()
        {
            archives.push(path);
        }
    }
    Ok(archives)
}

async fn apply_retention(directory: &Path, database_path: &Path) -> Result<(), io::Error> {
    let archives = list_archives(directory)?;
    if archives.len() <= 50 {
        return Ok(());
    }
    let mut verified = Vec::new();
    for path in archives {
        match backup::validate_backup(&path, database_path, "").await {
            Ok(report) if report.integrity_verified && report.foreign_keys_verified => {
                verified.push(path)
            }
            Ok(_) => log::warn!(
                "automatic backup failed integrity validation; retaining it for inspection"
            ),
            Err(error) => log::warn!(
                "automatic backup could not be validated; retaining it for inspection: {error}"
            ),
        }
    }
    if verified.len() <= 50 {
        return Ok(());
    }
    let names: Vec<String> = verified
        .iter()
        .filter_map(|path| path.file_name()?.to_str().map(str::to_owned))
        .collect();
    let keep = retention_plan(&names);
    if keep.is_empty() {
        return Ok(());
    }
    let kept_verified = verified
        .iter()
        .filter(|path| {
            path.file_name()
                .and_then(|value| value.to_str())
                .is_some_and(|name| keep.contains(name))
        })
        .count();
    if kept_verified == 0 {
        return Ok(());
    }
    for path in verified {
        let Some(name) = path.file_name().and_then(|value| value.to_str()) else {
            continue;
        };
        if !keep.contains(name) {
            fs::remove_file(path)?;
        }
    }
    Ok(())
}

fn file_sha256(path: &Path) -> Result<[u8; 32], io::Error> {
    let mut file = File::open(path)?;
    let mut digest = Sha256::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let read = std::io::Read::read(&mut file, &mut buffer)?;
        if read == 0 {
            break;
        }
        digest.update(&buffer[..read]);
    }
    Ok(digest.finalize().into())
}

fn existing_archive_matches(source: &Path, destination: &Path) -> Result<bool, io::Error> {
    Ok(file_sha256(source)? == file_sha256(destination)?)
}

fn copy_archive_atomically(source: &Path, destination: &Path) -> Result<bool, io::Error> {
    if destination.exists() {
        if file_sha256(source)? == file_sha256(destination)? {
            return Ok(false);
        }
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "external archive differs from verified internal archive",
        ));
    }
    let parent = destination.parent().ok_or_else(|| {
        io::Error::new(io::ErrorKind::InvalidInput, "missing destination directory")
    })?;
    if !parent.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "external backup directory is unavailable",
        ));
    }
    let id = TEMP_ID.fetch_add(1, Ordering::Relaxed);
    let temporary = parent.join(format!(".prm-copy-{}-{id}.partial", std::process::id()));
    let result = (|| {
        let mut input = File::open(source)?;
        let mut output = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)?;
        io::copy(&mut input, &mut output)?;
        output.sync_all()?;
        drop(output);
        if file_sha256(source)? != file_sha256(&temporary)? {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "external copy hash mismatch",
            ));
        }
        backup::publish_file_without_replace(&temporary, destination)?;
        Ok(true)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}

async fn mirror_pending(
    internal: &Path,
    external: &Path,
    database_path: &Path,
) -> Result<usize, io::Error> {
    fs::create_dir_all(external)?;
    let mut archives = list_archives(internal)?;
    archives.sort();
    let mut copied = 0;
    for source in archives {
        let Some(name) = source.file_name() else {
            continue;
        };
        let destination = external.join(name);
        match backup::validate_backup(&source, database_path, "").await {
            Ok(report) if report.integrity_verified && report.foreign_keys_verified => {}
            Ok(_) => {
                log::warn!("unverified internal automatic backup was not copied externally");
                continue;
            }
            Err(error) => {
                log::warn!(
                    "internal automatic backup could not be verified for mirroring: {error}"
                );
                continue;
            }
        }
        if destination.exists() {
            match existing_archive_matches(&source, &destination) {
                Ok(true) => continue,
                Ok(false) => {
                    log::error!(
                        "external automatic backup conflicts with the internal archive; the existing file was preserved"
                    );
                    continue;
                }
                Err(error) => {
                    log::warn!(
                        "existing external automatic backup could not be compared and was preserved: {error}"
                    );
                    continue;
                }
            }
        }
        match copy_archive_atomically(&source, &destination) {
            Ok(true) => copied += 1,
            Ok(false) => {}
            Err(error) => log::warn!("external backup copy will be retried: {error}"),
        }
    }
    Ok(copied)
}

fn due_backup_date(
    now: LocalDateTime,
    latest_archive: Option<(i32, u32, u32)>,
) -> Option<LocalDateTime> {
    let yesterday = days_from_civil(now.year as i32, now.month as u32, now.day as u32) - 1;
    let latest = latest_archive.map(|(year, month, day)| days_from_civil(year, month, day));
    if latest.is_some_and(|value| value < yesterday) {
        let (year, month, day) = civil_from_days(yesterday);
        return Some(LocalDateTime {
            year: year as u16,
            month: month as u16,
            day: day as u16,
            hour: SCHEDULE_HOUR,
        });
    }
    if now.hour >= SCHEDULE_HOUR {
        return Some(now);
    }
    None
}

fn latest_archive_date(directory: &Path) -> Result<Option<(i32, u32, u32)>, io::Error> {
    let mut latest = None;
    for path in list_archives(directory)? {
        let date = path
            .file_name()
            .and_then(|name| name.to_str())
            .and_then(archive_date);
        if date > latest {
            latest = date;
        }
    }
    Ok(latest)
}

async fn run_daily_backup(
    app_handle: &tauri::AppHandle,
    app_data_dir: &Path,
    due_date: Option<LocalDateTime>,
) -> Result<(), String> {
    let internal = app_data_dir.join(BACKUP_FOLDER);
    fs::create_dir_all(&internal).map_err(|error| error.to_string())?;

    let startup = app_handle.state::<AppStartupState>();
    let database = startup
        .database()
        .ok_or_else(|| "database unavailable".to_owned())?;
    let database_path = database.database_path().to_path_buf();
    let mut internal_changed = false;
    if let Some(date) = due_date {
        let archive = internal.join(date.archive_name());
        if !archive.exists() {
            let mut operation = database
                .acquire_maintenance_operation()
                .await
                .map_err(|_| "database maintenance operation unavailable".to_owned())?;
            backup::create_automatic_backup(operation.connection(), &database_path, &archive)
                .await
                .map_err(|error| error.to_string())?;
            internal_changed = true;
        }
    }

    let external = load_config(app_data_dir)
        .map_err(|error| error.to_string())?
        .external_directory;
    let mut external_changed = false;
    if let Some(external_directory) = external.as_deref() {
        match mirror_pending(&internal, external_directory, &database_path).await {
            Ok(copied) => external_changed = copied > 0,
            Err(error) => log::warn!("external automatic backup mirror will be retried: {error}"),
        }
    }

    let internal_count = list_archives(&internal)
        .map_err(|error| error.to_string())?
        .len();
    if internal_changed || internal_count > 50 {
        apply_retention(&internal, &database_path)
            .await
            .map_err(|error| error.to_string())?;
    }
    if let Some(external_directory) = external.as_deref() {
        let external_count = if external_directory.is_dir() {
            list_archives(external_directory)
                .map_err(|error| error.to_string())?
                .len()
        } else {
            0
        };
        if external_changed || external_count > 50 {
            apply_retention(external_directory, &database_path)
                .await
                .map_err(|error| error.to_string())?;
        }
    }
    Ok(())
}

pub(crate) fn start(app_handle: tauri::AppHandle, app_data_dir: PathBuf) {
    tauri::async_runtime::spawn(async move {
        loop {
            if let Some(now) = local_now() {
                let configured = app_handle
                    .state::<AppStartupState>()
                    .database()
                    .and_then(|database| {
                        crate::key_manager::load_automatic_backup_master(database.database_path())
                            .ok()
                            .flatten()
                    })
                    .is_some();
                if configured {
                    let internal = app_data_dir.join(BACKUP_FOLDER);
                    let latest = latest_archive_date(&internal).unwrap_or_else(|error| {
                        log::warn!("automatic backup history could not be read: {error}");
                        None
                    });
                    let due = due_backup_date(now, latest);
                    if let Err(error) = run_daily_backup(&app_handle, &app_data_dir, due).await {
                        log::error!(
                            "scheduled automatic backup failed and will be retried: {error}"
                        );
                    }
                }
            }
            tokio::time::sleep(Duration::from_secs(POLL_SECONDS)).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retention_keeps_daily_weekly_monthly_restore_points() {
        let start = days_from_civil(2024, 1, 1);
        let names: Vec<String> = (0..600)
            .map(|offset| {
                let (year, month, day) = civil_from_days(start + offset);
                format!("auto-{year:04}{month:02}{day:02}.prmbak")
            })
            .collect();
        let keep = retention_plan(&names);
        assert_eq!(keep.len(), 50);
        assert!(names.iter().any(|name| keep.contains(name)));
    }

    #[test]
    fn archive_date_rejects_invalid_calendar_dates() {
        assert_eq!(archive_date("auto-20240229.prmbak"), Some((2024, 2, 29)));
        assert_eq!(archive_date("auto-20230229.prmbak"), None);
        assert_eq!(archive_date("auto-20241301.prmbak"), None);
        assert_eq!(archive_date("auto-20240101-extra.prmbak"), None);
    }

    #[test]
    fn daily_filename_is_stable_for_one_local_day() {
        let first = LocalDateTime {
            year: 2026,
            month: 12,
            day: 24,
            hour: 2,
        };
        let later = LocalDateTime { hour: 23, ..first };
        assert_eq!(first.archive_name(), later.archive_name());
    }

    #[test]
    fn existing_external_archive_is_checked_for_exact_content() {
        let root = std::env::temp_dir().join(format!("prm-auto-existing-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let source = root.join("source.prmbak");
        let matching = root.join("matching.prmbak");
        let conflicting = root.join("conflicting.prmbak");
        fs::write(&source, b"verified archive").unwrap();
        fs::write(&matching, b"verified archive").unwrap();
        fs::write(&conflicting, b"different archive").unwrap();

        assert!(existing_archive_matches(&source, &matching).unwrap());
        assert!(!existing_archive_matches(&source, &conflicting).unwrap());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn atomic_copy_never_overwrites_existing_external_backup() {
        let root = std::env::temp_dir().join(format!("prm-auto-copy-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let source = root.join("source.prmbak");
        let destination = root.join("destination.prmbak");
        fs::write(&source, b"verified-source").unwrap();
        fs::write(&destination, b"existing-good-copy").unwrap();
        assert!(copy_archive_atomically(&source, &destination).is_err());
        assert_eq!(fs::read(destination).unwrap(), b"existing-good-copy");
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn atomic_copy_publishes_verified_bytes_without_overwriting() {
        let root = std::env::temp_dir().join(format!("prm-auto-copy-new-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let source = root.join("source.prmbak");
        let destination = root.join("destination.prmbak");
        fs::write(&source, b"verified archive bytes").unwrap();
        assert!(copy_archive_atomically(&source, &destination).unwrap());
        assert_eq!(fs::read(&source).unwrap(), fs::read(&destination).unwrap());
        assert!(!copy_archive_atomically(&source, &destination).unwrap());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn external_directory_cannot_be_inside_application_data() {
        let root = std::env::temp_dir().join(format!("prm-auto-path-{}", std::process::id()));
        let app_data = root.join("app-data");
        let nested = app_data.join("nested");
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&nested).unwrap();
        assert!(set_external_directory(&app_data, Some(&nested)).is_err());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn unavailable_external_destination_does_not_remove_internal_archive() {
        let root =
            std::env::temp_dir().join(format!("prm-auto-unavailable-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let source = root.join("source.prmbak");
        let unavailable = root.join("missing").join("copy.prmbak");
        fs::write(&source, b"internal verified archive").unwrap();
        assert!(copy_archive_atomically(&source, &unavailable).is_err());
        assert!(source.exists());
        assert_eq!(fs::read(&source).unwrap(), b"internal verified archive");
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn external_directory_configuration_is_persisted_and_clearable() {
        let root = std::env::temp_dir().join(format!("prm-auto-config-{}", std::process::id()));
        let app_data = root.join("app-data");
        let external = root.join("external");
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&app_data).unwrap();
        fs::create_dir_all(&external).unwrap();
        let saved = set_external_directory(&app_data, Some(&external)).unwrap();
        assert_eq!(saved, Some(fs::canonicalize(&external).unwrap()));
        assert_eq!(external_directory(&app_data).unwrap(), saved);
        assert_eq!(set_external_directory(&app_data, None).unwrap(), None);
        assert_eq!(external_directory(&app_data).unwrap(), None);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn catch_up_creates_one_missed_backup_before_the_next_daily_slot() {
        let before = LocalDateTime {
            year: 2026,
            month: 12,
            day: 24,
            hour: 1,
        };
        let yesterday = Some((2026, 12, 22));
        assert_eq!(
            due_backup_date(before, yesterday),
            Some(LocalDateTime {
                year: 2026,
                month: 12,
                day: 23,
                hour: 2
            })
        );
        assert_eq!(due_backup_date(before, Some((2026, 12, 23))), None);
        assert_eq!(due_backup_date(before, None), None);
        let after = LocalDateTime { hour: 2, ..before };
        assert_eq!(
            due_backup_date(after, Some((2026, 12, 22))),
            Some(LocalDateTime {
                year: 2026,
                month: 12,
                day: 23,
                hour: 2
            })
        );
        assert_eq!(due_backup_date(after, Some((2026, 12, 23))), Some(after));
    }
}
