#[cfg(windows)]
use keyring_core::{Entry, Error as KeyringError};
#[cfg(windows)]
use sha2::{Digest, Sha256};
#[cfg(windows)]
use std::sync::OnceLock;
#[cfg(windows)]
use zeroize::Zeroizing;

#[cfg(windows)]
const SERVICE: &str = "com.phonerepairmanager.key-manager-proof";
#[cfg(windows)]
const KEY_USER: &str = "database-key-integration-v2";
#[cfg(windows)]
const HASH_USER: &str = "database-key-integrity-v2";
#[cfg(windows)]
const KEY_LENGTH: usize = 32;
#[cfg(windows)]
type ProofResult<T> = Result<T, String>;

#[cfg(windows)]
fn safe_error(context: &str, error: &KeyringError) -> String {
    let category = match error {
        KeyringError::NoEntry => "credential_not_found",
        _ => "credential_store_error",
    };
    format!("{context}: {category}")
}

#[cfg(windows)]
static STORE_INITIALIZED: OnceLock<ProofResult<()>> = OnceLock::new();

#[cfg(windows)]
fn initialize_store() -> ProofResult<()> {
    STORE_INITIALIZED
        .get_or_init(|| {
            let store = windows_native_keyring_store::Store::new()
                .map_err(|_| "Windows Credential Manager is unavailable.".to_string())?;
            keyring_core::set_default_store(store);
            Ok(())
        })
        .clone()
}

#[cfg(windows)]
fn entry(username: &str) -> ProofResult<Entry> {
    // Explicitly select the same native Windows Credential Manager backend
    // used by production; do not rely on a generic platform-default wrapper.
    initialize_store()?;
    Entry::new(SERVICE, username).map_err(|error| safe_error("Entry creation failed", &error))
}

#[cfg(windows)]
fn ensure_absent(entry: &Entry) -> ProofResult<()> {
    match entry.get_secret() {
        Err(KeyringError::NoEntry) => Ok(()),
        Ok(secret) => {
            let _secret = Zeroizing::new(secret);
            Err("An existing test credential was found; refusing to overwrite.".into())
        }
        Err(error) => Err(safe_error("Credential inspection failed", &error)),
    }
}

#[cfg(windows)]
fn store() -> ProofResult<()> {
    let key_entry = entry(KEY_USER)?;
    let hash_entry = entry(HASH_USER)?;
    ensure_absent(&key_entry)?;
    ensure_absent(&hash_entry)?;

    let mut key = Zeroizing::new([0_u8; KEY_LENGTH]);
    getrandom::fill(&mut key[..])
        .map_err(|_| "OS cryptographic random generator failed.".to_string())?;
    let digest = Zeroizing::new(<[u8; KEY_LENGTH]>::from(Sha256::digest(&key[..])));

    key_entry
        .set_secret(&key[..])
        .map_err(|error| safe_error("Key storage failed", &error))?;
    if let Err(error) = hash_entry.set_secret(&digest[..]) {
        let cleanup = key_entry.delete_credential();
        return match cleanup {
            Ok(()) | Err(KeyringError::NoEntry) => Err(safe_error(
                "Reference storage failed; partial key cleanup succeeded",
                &error,
            )),
            Err(cleanup_error) => Err(format!(
                "{}; partial key cleanup failed: {}",
                safe_error("Reference storage failed", &error),
                safe_error("Cleanup failed", &cleanup_error)
            )),
        };
    }

    println!("PASS: Random 256-bit key and independent SHA-256 reference stored.");
    Ok(())
}

#[cfg(windows)]
fn verify() -> ProofResult<()> {
    let key_entry = entry(KEY_USER)?;
    let hash_entry = entry(HASH_USER)?;
    let key = Zeroizing::new(
        key_entry
            .get_secret()
            .map_err(|error| safe_error("Key retrieval failed", &error))?,
    );
    let expected = Zeroizing::new(
        hash_entry
            .get_secret()
            .map_err(|error| safe_error("Reference retrieval failed", &error))?,
    );
    if key.len() != KEY_LENGTH || expected.len() != KEY_LENGTH {
        return Err("Unexpected credential length.".into());
    }

    let actual = Zeroizing::new(<[u8; KEY_LENGTH]>::from(Sha256::digest(&key[..])));
    let mut difference = 0_u8;
    for index in 0..KEY_LENGTH {
        difference |= actual[index] ^ expected[index];
    }
    if difference != 0 {
        return Err("Retrieved key does not match the stored reference.".into());
    }
    println!("PASS: Key retrieved and verified by a separate process.");
    Ok(())
}

#[cfg(windows)]
fn delete_one(entry: &Entry) -> ProofResult<()> {
    match entry.delete_credential() {
        Ok(()) | Err(KeyringError::NoEntry) => {}
        Err(error) => return Err(safe_error("Credential deletion failed", &error)),
    }
    match entry.get_secret() {
        Err(KeyringError::NoEntry) => Ok(()),
        Ok(secret) => {
            let _secret = Zeroizing::new(secret);
            Err("Credential still exists after deletion.".into())
        }
        Err(error) => Err(safe_error(
            "Credential deletion verification failed",
            &error,
        )),
    }
}

#[cfg(windows)]
fn run() -> ProofResult<()> {
    match std::env::args().nth(1).as_deref() {
        Some("store") => store(),
        Some("verify") => verify(),
        Some("delete") => {
            delete_one(&entry(KEY_USER)?)?;
            delete_one(&entry(HASH_USER)?)?;
            println!("PASS: Both test credentials were removed.");
            Ok(())
        }
        _ => Err("Usage: key_manager_integration_proof <store|verify|delete>".into()),
    }
}

#[cfg(windows)]
fn main() {
    if let Err(error) = run() {
        eprintln!("ERROR: {error}");
        std::process::exit(1);
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("The key-manager integration proof is supported only on Windows.");
}
