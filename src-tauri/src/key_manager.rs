use getrandom::fill;
use keyring_core::{Entry, Error as KeyringError};
use std::{
    fs::{File, OpenOptions},
    io,
    path::{Path, PathBuf},
    sync::OnceLock,
};
use zeroize::{Zeroize, Zeroizing};

const KEY_LENGTH: usize = 32;

const KEYRING_SERVICE: &str = "com.phonerepairmanager.desktop";
const KEYRING_USERNAME: &str = "database-encryption-key-v1";
const AUTO_BACKUP_SERVICE: &str = "com.phonerepairmanager.desktop.auto-backup";
const AUTO_BACKUP_USERNAME: &str = "derived-master-key-v1";
const AUTO_BACKUP_PAYLOAD_LENGTH: usize = 4 + 16 + KEY_LENGTH;

const LOCK_FILE_NAME: &str = ".phone-repair-manager-key.lock";

static WINDOWS_CREDENTIAL_STORE: OnceLock<bool> = OnceLock::new();

pub(crate) type AutomaticBackupMaster = ([u8; 16], Zeroizing<[u8; KEY_LENGTH]>);

#[derive(Debug)]
pub enum KeyManagerError {
    Io(io::Error),
    Random(getrandom::Error),
    KeyringUnavailable,
    MissingKeyForExistingDatabase,
    InvalidKeyLength(usize),
}

impl std::fmt::Display for KeyManagerError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(_) => write!(f, "Database key lock operation failed"),
            Self::Random(_) => write!(f, "Secure key generation failed"),
            Self::KeyringUnavailable => {
                write!(f, "Secure credential storage is unavailable")
            }
            Self::MissingKeyForExistingDatabase => {
                write!(f, "Existing database has no stored encryption key")
            }
            Self::InvalidKeyLength(length) => {
                write!(f, "Stored encryption key has invalid length: {length}")
            }
        }
    }
}

impl std::error::Error for KeyManagerError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            Self::Random(error) => Some(error),
            _ => None,
        }
    }
}

impl From<io::Error> for KeyManagerError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<getrandom::Error> for KeyManagerError {
    fn from(error: getrandom::Error) -> Self {
        Self::Random(error)
    }
}

/// Abstraction that allows testing without accessing the real OS keyring.
trait SecretStore: Send + Sync {
    fn get_secret(&self) -> Result<Option<Zeroizing<Vec<u8>>>, KeyManagerError>;

    fn set_secret(&self, secret: &[u8]) -> Result<(), KeyManagerError>;
}

/// Initialize only the supported Windows Credential Manager backend.
fn initialize_windows_credential_store() -> Result<(), KeyManagerError> {
    let initialized =
        WINDOWS_CREDENTIAL_STORE.get_or_init(|| match windows_native_keyring_store::Store::new() {
            Ok(store) => {
                keyring_core::set_default_store(store);
                true
            }
            Err(_) => false,
        });

    if *initialized {
        Ok(())
    } else {
        Err(KeyManagerError::KeyringUnavailable)
    }
}

pub(crate) fn create_keyring_entry(
    service: &str,
    username: &str,
) -> Result<Entry, KeyManagerError> {
    initialize_windows_credential_store()?;
    Entry::new(service, username).map_err(|_| KeyManagerError::KeyringUnavailable)
}

/// Production implementation backed by the Windows Credential Manager.
struct KeyringStore {
    entry: Entry,
}

impl KeyringStore {
    fn new() -> Result<Self, KeyManagerError> {
        let entry = create_keyring_entry(KEYRING_SERVICE, KEYRING_USERNAME)?;

        Ok(Self { entry })
    }
}

impl SecretStore for KeyringStore {
    fn get_secret(&self) -> Result<Option<Zeroizing<Vec<u8>>>, KeyManagerError> {
        match self.entry.get_secret() {
            Ok(secret) => Ok(Some(Zeroizing::new(secret))),
            Err(KeyringError::NoEntry) => Ok(None),
            Err(_) => Err(KeyManagerError::KeyringUnavailable),
        }
    }

    fn set_secret(&self, secret: &[u8]) -> Result<(), KeyManagerError> {
        self.entry
            .set_secret(secret)
            .map_err(|_| KeyManagerError::KeyringUnavailable)
    }
}

/// Returns a stable lock-file path next to the database.
fn lock_file_path(database_path: &Path) -> Result<PathBuf, KeyManagerError> {
    let parent = database_path.parent().ok_or_else(|| {
        KeyManagerError::Io(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Database path has no parent directory",
        ))
    })?;

    Ok(parent.join(LOCK_FILE_NAME))
}

/// Acquires an operating-system lock.
///
/// The lock file must not be deleted while application instances
/// may be running.
fn acquire_key_lock(database_path: &Path) -> Result<File, KeyManagerError> {
    let path = lock_file_path(database_path)?;

    let mut options = OpenOptions::new();
    options.read(true).write(true).create(true);

    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }

    let file = options.open(path)?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;

        let mut permissions = file.metadata()?.permissions();
        permissions.set_mode(0o600);
        file.set_permissions(permissions)?;
    }

    file.lock()?;

    Ok(file)
}

/// Retrieves an existing key or provisions a new one when safe.
///
/// Existing databases are never assigned replacement keys.
fn load_or_create_with_store<S: SecretStore>(
    database_path: &Path,
    store: &S,
) -> Result<Zeroizing<[u8; KEY_LENGTH]>, KeyManagerError> {
    // Serialize key provisioning across application processes.
    let _lock = acquire_key_lock(database_path)?;

    if let Some(mut stored_secret) = store.get_secret()? {
        if stored_secret.len() != KEY_LENGTH {
            let actual_length = stored_secret.len();
            stored_secret.zeroize();

            return Err(KeyManagerError::InvalidKeyLength(actual_length));
        }

        let mut key = Zeroizing::new([0u8; KEY_LENGTH]);
        key.copy_from_slice(&stored_secret);

        return Ok(key);
    }

    // Never generate a replacement key for an existing database.
    if database_path.exists() {
        return Err(KeyManagerError::MissingKeyForExistingDatabase);
    }

    // Generate a cryptographically secure 256-bit key.
    let mut key = Zeroizing::new([0u8; KEY_LENGTH]);
    fill(&mut *key)?;

    // Persist the key before the encrypted database is created.
    store.set_secret(&key[..])?;

    Ok(key)
}

/// Replaces the OS-stored database key only during a verified pending restore.
pub(crate) fn store_database_key(
    database_path: &Path,
    key: &[u8; KEY_LENGTH],
) -> Result<(), KeyManagerError> {
    let _lock = acquire_key_lock(database_path)?;
    let store = KeyringStore::new()?;
    store.set_secret(key)
}

fn encode_automatic_backup_payload(
    salt: &[u8; 16],
    master_key: &[u8; KEY_LENGTH],
) -> Zeroizing<Vec<u8>> {
    let mut payload = Zeroizing::new(Vec::with_capacity(AUTO_BACKUP_PAYLOAD_LENGTH));
    payload.extend_from_slice(b"PRM1");
    payload.extend_from_slice(salt);
    payload.extend_from_slice(master_key);
    payload
}

fn decode_automatic_backup_payload(
    payload: &[u8],
) -> Result<([u8; 16], Zeroizing<[u8; KEY_LENGTH]>), KeyManagerError> {
    if payload.len() != AUTO_BACKUP_PAYLOAD_LENGTH || &payload[..4] != b"PRM1" {
        return Err(KeyManagerError::InvalidKeyLength(payload.len()));
    }
    let mut salt = [0u8; 16];
    salt.copy_from_slice(&payload[4..20]);
    let mut key = Zeroizing::new([0u8; KEY_LENGTH]);
    key.copy_from_slice(&payload[20..]);
    Ok((salt, key))
}

/// Persist only non-secret KDF metadata and the derived automatic-backup master key.
/// The plaintext recovery code is never accepted by this storage boundary.
pub(crate) fn store_automatic_backup_master(
    database_path: &Path,
    salt: &[u8; 16],
    master_key: &[u8; KEY_LENGTH],
) -> Result<(), KeyManagerError> {
    let _lock = acquire_key_lock(database_path)?;
    let entry = create_keyring_entry(AUTO_BACKUP_SERVICE, AUTO_BACKUP_USERNAME)?;
    let payload = encode_automatic_backup_payload(salt, master_key);
    entry
        .set_secret(&payload)
        .map_err(|_| KeyManagerError::KeyringUnavailable)
}

/// Load and validate the cached derived master key and its public KDF salt.
pub(crate) fn load_automatic_backup_master(
    database_path: &Path,
) -> Result<Option<AutomaticBackupMaster>, KeyManagerError> {
    let _lock = acquire_key_lock(database_path)?;
    let entry = Entry::new(AUTO_BACKUP_SERVICE, AUTO_BACKUP_USERNAME)
        .map_err(|_| KeyManagerError::KeyringUnavailable)?;
    let secret = match entry.get_secret() {
        Ok(secret) => Zeroizing::new(secret),
        Err(KeyringError::NoEntry) => return Ok(None),
        Err(_) => return Err(KeyManagerError::KeyringUnavailable),
    };
    decode_automatic_backup_payload(&secret).map(Some)
}

/// Production entry point for database key retrieval/provisioning.
pub fn load_or_create_database_key(
    database_path: &Path,
) -> Result<Zeroizing<[u8; KEY_LENGTH]>, KeyManagerError> {
    let store = KeyringStore::new()?;

    load_or_create_with_store(database_path, &store)
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::sync::{
        Arc, Barrier, Mutex,
        atomic::{AtomicUsize, Ordering},
    };

    struct MockSecretStore {
        secret: Mutex<Option<Vec<u8>>>,
        fail_get: bool,
        fail_set: bool,
        set_calls: AtomicUsize,
    }

    impl MockSecretStore {
        fn new() -> Self {
            Self {
                secret: Mutex::new(None),
                fail_get: false,
                fail_set: false,
                set_calls: AtomicUsize::new(0),
            }
        }

        fn with_secret(secret: Vec<u8>) -> Self {
            let store = Self::new();
            *store.secret.lock().unwrap() = Some(secret);
            store
        }
    }

    impl SecretStore for MockSecretStore {
        fn get_secret(&self) -> Result<Option<Zeroizing<Vec<u8>>>, KeyManagerError> {
            if self.fail_get {
                return Err(KeyManagerError::KeyringUnavailable);
            }

            Ok(self
                .secret
                .lock()
                .unwrap()
                .as_ref()
                .map(|secret| Zeroizing::new(secret.clone())))
        }

        fn set_secret(&self, secret: &[u8]) -> Result<(), KeyManagerError> {
            if self.fail_set {
                return Err(KeyManagerError::KeyringUnavailable);
            }

            self.set_calls.fetch_add(1, Ordering::SeqCst);

            *self.secret.lock().unwrap() = Some(secret.to_vec());

            Ok(())
        }
    }

    struct TestDirectory {
        path: PathBuf,
    }

    impl TestDirectory {
        fn new() -> Self {
            static COUNTER: AtomicUsize = AtomicUsize::new(0);

            let id = COUNTER.fetch_add(1, Ordering::SeqCst);

            let path = std::env::temp_dir()
                .join(format!("phone-repair-key-test-{}-{id}", std::process::id()));

            std::fs::create_dir_all(&path).unwrap();

            Self { path }
        }

        fn database_path(&self) -> PathBuf {
            self.path.join("test.db")
        }
    }

    impl Drop for TestDirectory {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }

    #[test]
    fn automatic_backup_payload_round_trips_salt_and_derived_key() {
        let salt = [0x42; 16];
        let key = [0xA5; KEY_LENGTH];
        let payload = encode_automatic_backup_payload(&salt, &key);
        let (decoded_salt, decoded_key) = decode_automatic_backup_payload(&payload).unwrap();
        assert_eq!(decoded_salt, salt);
        assert_eq!(&decoded_key[..], &key);
        assert_eq!(&payload[..4], b"PRM1");
    }

    #[test]
    fn automatic_backup_payload_rejects_wrong_magic_and_length() {
        let salt = [0x42; 16];
        let key = [0xA5; KEY_LENGTH];
        let payload = encode_automatic_backup_payload(&salt, &key);
        let mut wrong_magic = payload.to_vec();
        wrong_magic[0] = b'X';
        assert!(matches!(
            decode_automatic_backup_payload(&wrong_magic),
            Err(KeyManagerError::InvalidKeyLength(_))
        ));
        assert!(matches!(
            decode_automatic_backup_payload(&payload[..payload.len() - 1]),
            Err(KeyManagerError::InvalidKeyLength(_))
        ));
    }

    #[cfg(unix)]
    #[test]
    fn key_lock_file_permissions_are_restricted_to_owner() {
        use std::os::unix::fs::PermissionsExt;

        let directory = TestDirectory::new();
        let database_path = directory.database_path();
        let lock_path = directory.path.join(LOCK_FILE_NAME);

        let lock = acquire_key_lock(&database_path).unwrap();
        let metadata = std::fs::metadata(&lock_path).unwrap();

        assert_eq!(
            metadata.permissions().mode() & 0o777,
            0o600,
            "The key lock file must be readable and writable only by its owner"
        );

        drop(lock);
    }

    #[test]
    fn concurrent_first_run_creates_only_one_key() {
        let directory = TestDirectory::new();
        let database_path = directory.database_path();

        let store = Arc::new(MockSecretStore::new());
        let barrier = Arc::new(Barrier::new(2));

        let mut workers = Vec::new();

        for _ in 0..2 {
            let store = Arc::clone(&store);
            let barrier = Arc::clone(&barrier);
            let database_path = database_path.clone();

            let worker = std::thread::spawn(move || {
                barrier.wait();

                load_or_create_with_store(&database_path, store.as_ref())
            });

            workers.push(worker);
        }

        let first_key = workers.remove(0).join().unwrap().unwrap();
        let second_key = workers.remove(0).join().unwrap().unwrap();

        assert_eq!(&first_key[..], &second_key[..]);

        assert_eq!(
            store.set_calls.load(Ordering::SeqCst),
            1,
            "Only one worker should provision the key"
        );

        let stored = store.secret.lock().unwrap();
        let stored_key = stored.as_ref().unwrap();

        assert_eq!(&first_key[..], stored_key.as_slice());
    }

    #[test]
    fn creates_and_stores_key_on_first_run() {
        let directory = TestDirectory::new();
        let database_path = directory.database_path();
        let store = MockSecretStore::new();

        let key = load_or_create_with_store(&database_path, &store).unwrap();

        let stored = store.secret.lock().unwrap();
        let stored_key = stored.as_ref().unwrap();

        assert_eq!(key.len(), KEY_LENGTH);
        assert_eq!(stored_key.len(), KEY_LENGTH);
        assert_eq!(&key[..], stored_key.as_slice());
        assert_eq!(store.set_calls.load(Ordering::SeqCst), 1);
        assert!(!database_path.exists());
    }

    #[test]
    fn retrieves_existing_key_without_replacing_it() {
        let directory = TestDirectory::new();
        let database_path = directory.database_path();

        let expected_key = vec![0xA5; KEY_LENGTH];
        let store = MockSecretStore::with_secret(expected_key.clone());

        let key = load_or_create_with_store(&database_path, &store).unwrap();

        assert_eq!(&key[..], expected_key.as_slice());

        let second_key = load_or_create_with_store(&database_path, &store).unwrap();

        assert_eq!(&second_key[..], expected_key.as_slice());
        assert_eq!(&key[..], &second_key[..]);

        assert_eq!(store.set_calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn rejects_existing_database_without_stored_key() {
        let directory = TestDirectory::new();
        let database_path = directory.database_path();

        std::fs::write(&database_path, b"temporary test database").unwrap();

        let store = MockSecretStore::new();

        let result = load_or_create_with_store(&database_path, &store);

        assert!(matches!(
            result,
            Err(KeyManagerError::MissingKeyForExistingDatabase)
        ));

        assert_eq!(store.set_calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn rejects_invalid_stored_key_length() {
        let directory = TestDirectory::new();
        let database_path = directory.database_path();

        let store = MockSecretStore::with_secret(vec![0x11; 16]);

        let result = load_or_create_with_store(&database_path, &store);

        assert!(matches!(result, Err(KeyManagerError::InvalidKeyLength(16))));

        assert_eq!(store.set_calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn rejects_keyring_read_failure() {
        let directory = TestDirectory::new();
        let database_path = directory.database_path();

        let mut store = MockSecretStore::new();
        store.fail_get = true;

        let result = load_or_create_with_store(&database_path, &store);

        assert!(matches!(result, Err(KeyManagerError::KeyringUnavailable)));

        assert_eq!(store.set_calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn rejects_keyring_write_failure() {
        let directory = TestDirectory::new();
        let database_path = directory.database_path();

        let mut store = MockSecretStore::new();
        store.fail_set = true;

        let result = load_or_create_with_store(&database_path, &store);

        assert!(matches!(result, Err(KeyManagerError::KeyringUnavailable)));

        assert!(store.secret.lock().unwrap().is_none());
        assert_eq!(store.set_calls.load(Ordering::SeqCst), 0);
    }
    #[path = "key_manager_lifecycle_tests.rs"]
    mod lifecycle_tests;
}
