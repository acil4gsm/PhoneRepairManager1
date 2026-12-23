//! Exclusive process ownership for the local authoritative database.
//!
//! The lock is held for the complete lifetime of DatabaseState. The operating
//! system releases it when the process exits, including abnormal termination.
//! The lock file is a stable rendezvous file and must never be deleted while
//! application instances may be running.

use std::{
    fs::{File, OpenOptions},
    io,
    path::Path,
};

/// RAII guard for exclusive ownership of one local database installation.
pub(crate) struct DatabaseProcessLock {
    _file: File,
}

impl DatabaseProcessLock {
    /// Attempts to become the sole process owner of the database.
    /// Returns AlreadyExists when another process currently owns the lock.
    pub(crate) fn acquire(database_path: &Path) -> io::Result<Self> {
        let parent = database_path.parent().ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                "Database path has no parent directory",
            )
        })?;
        let lock_path = parent.join(".phone-repair-manager-instance.lock");

        let mut options = OpenOptions::new();
        options.read(true).write(true).create(true);

        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }

        let file = options.open(&lock_path)?;

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut permissions = file.metadata()?.permissions();
            permissions.set_mode(0o600);
            file.set_permissions(permissions)?;
        }

        match file.try_lock() {
            Ok(()) => Ok(Self { _file: file }),
            Err(std::fs::TryLockError::WouldBlock) => Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "The database is already open in another application process",
            )),
            Err(std::fs::TryLockError::Error(error)) => Err(error),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        process::Command,
        sync::atomic::{AtomicU64, Ordering},
    };

    fn test_directory() -> std::path::PathBuf {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!(
            "prm-process-lock-test-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&path).unwrap();
        path
    }

    fn run_child_probe(database_path: &Path, result_path: &Path) -> String {
        let status = Command::new(std::env::current_exe().unwrap())
            .arg("--exact")
            .arg("process_lock::tests::child_lock_probe")
            .arg("--nocapture")
            .env("PRM_PROCESS_LOCK_PROBE_DB", database_path)
            .env("PRM_PROCESS_LOCK_PROBE_RESULT", result_path)
            .status()
            .expect("The child test process should start");
        assert!(status.success(), "The child lock probe must pass");
        std::fs::read_to_string(result_path).unwrap()
    }

    #[test]
    fn child_lock_probe() {
        let Ok(database_path) = std::env::var("PRM_PROCESS_LOCK_PROBE_DB") else {
            return;
        };
        let result_path = std::env::var("PRM_PROCESS_LOCK_PROBE_RESULT").unwrap();
        let result = match DatabaseProcessLock::acquire(Path::new(&database_path)) {
            Ok(lock) => {
                drop(lock);
                "acquired"
            }
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => "blocked",
            Err(_) => "error",
        };
        std::fs::write(result_path, result).unwrap();
        assert_ne!(result, "error");
    }


    #[cfg(unix)]
    #[test]
    fn lock_file_permissions_are_restricted_to_owner() {
        use std::os::unix::fs::PermissionsExt;

        let directory = test_directory();
        let database_path = directory.join("database.db");
        let lock_path = directory.join(".phone-repair-manager-instance.lock");

        let lock = DatabaseProcessLock::acquire(&database_path).unwrap();
        let metadata = std::fs::metadata(&lock_path).unwrap();

        assert_eq!(
            metadata.permissions().mode() & 0o777,
            0o600,
            "The process lock file must be readable and writable only by its owner"
        );

        drop(lock);
        let _ = std::fs::remove_dir_all(directory);
    }

    #[test]
    fn exclusive_ownership_is_enforced_across_processes_and_released_on_drop() {
        let directory = test_directory();
        let database_path = directory.join("database.db");
        let result_path = directory.join("child-result.txt");

        let owner = DatabaseProcessLock::acquire(&database_path).unwrap();
        assert_eq!(run_child_probe(&database_path, &result_path), "blocked");

        drop(owner);
        assert_eq!(run_child_probe(&database_path, &result_path), "acquired");

        let _ = std::fs::remove_dir_all(directory);
    }
}
