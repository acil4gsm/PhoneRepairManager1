use keyring::{Entry, Error as KeyringError};
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

const SERVICE: &str = "com.phonerepairmanager.key-manager-proof";
const KEY_USER: &str = "database-key-integration-v2";
const HASH_USER: &str = "database-key-integrity-v2";

const KEY_LENGTH: usize = 32;
const HASH_LENGTH: usize = 32;

type ProofResult<T> = Result<T, String>;

fn error_category(error: &KeyringError) -> &'static str {
    match error {
        KeyringError::NoEntry => "credential_not_found",
        KeyringError::NoStorageAccess(_) => "storage_access_denied",
        KeyringError::PlatformFailure(_) => "platform_failure",
        KeyringError::NoDefaultStore => "default_store_unavailable",
        KeyringError::BadEncoding(_) => "invalid_credential_encoding",
        KeyringError::BadDataFormat(_, _) => "invalid_credential_format",
        KeyringError::BadStoreFormat(_) => "invalid_store_format",
        KeyringError::TooLong(_, _) => "credential_value_too_long",
        KeyringError::Invalid(_, _) => "invalid_credential_parameters",
        KeyringError::Ambiguous(_) => "ambiguous_credential",
        KeyringError::NotSupportedByStore(_) => "unsupported_store_operation",
        _ => "other_keyring_error",
    }
}

fn safe_keyring_error(context: &str, error: &KeyringError) -> String {
    format!("{context}: {}", error_category(error))
}

fn entry(username: &str) -> ProofResult<Entry> {
    Entry::new(SERVICE, username)
        .map_err(|error| safe_keyring_error("Entry creation failed", &error))
}

fn check_store() -> ProofResult<()> {
    Entry::store_status()
        .as_ref()
        .map(|_| ())
        .map_err(|error| safe_keyring_error("Credential store initialization failed", error))
}

fn ensure_absent(entry: &Entry) -> ProofResult<()> {
    match entry.get_secret() {
        Err(KeyringError::NoEntry) => Ok(()),

        Ok(secret) => {
            // Immediately protect the retrieved secret buffer.
            let _secret = Zeroizing::new(secret);

            Err("An existing test credential was found. Refusing to overwrite.".into())
        }

        Err(error) => Err(safe_keyring_error(
            "Could not check existing credential",
            &error,
        )),
    }
}

fn store() -> ProofResult<()> {
    println!("===== KEY STORAGE PROCESS =====");

    check_store()?;

    let key_entry = entry(KEY_USER)?;
    let hash_entry = entry(HASH_USER)?;

    // Never overwrite existing credentials.
    ensure_absent(&key_entry)?;
    ensure_absent(&hash_entry)?;

    let mut key = Zeroizing::new([0u8; KEY_LENGTH]);

    getrandom::fill(&mut key[..])
        .map_err(|_| "OS cryptographic random generator failed.".to_string())?;

    println!("PASS: Random 256-bit key generated.");

    let digest_bytes: [u8; HASH_LENGTH] = Sha256::digest(&key[..]).into();

    let digest = Zeroizing::new(digest_bytes);

    key_entry
        .set_secret(&key[..])
        .map_err(|error| safe_keyring_error("Key storage failed", &error))?;

    println!("PASS: Database key stored.");

    if let Err(storage_error) = hash_entry.set_secret(&digest[..]) {
        // The key was stored, but its test reference was not.
        // Attempt to remove the partially stored test credential.
        let cleanup_result = delete_one(&key_entry);

        return match cleanup_result {
            Ok(()) => Err(format!(
                "Reference storage failed: {}. Partial key cleanup succeeded.",
                error_category(&storage_error)
            )),

            Err(cleanup_error) => Err(format!(
                "Reference storage failed: {}. Partial key cleanup failed: {cleanup_error}",
                error_category(&storage_error)
            )),
        };
    }

    println!("PASS: SHA-256 test reference stored separately.");
    println!("STORE PROCESS: SUCCESS");

    Ok(())
}

fn verify() -> ProofResult<()> {
    println!("===== KEY RETRIEVAL PROCESS =====");

    check_store()?;

    let key_entry = entry(KEY_USER)?;
    let hash_entry = entry(HASH_USER)?;

    // Wrap each returned Vec immediately.
    let key = Zeroizing::new(
        key_entry
            .get_secret()
            .map_err(|error| safe_keyring_error("Key retrieval failed", &error))?,
    );

    let expected_hash = Zeroizing::new(
        hash_entry
            .get_secret()
            .map_err(|error| safe_keyring_error("Reference retrieval failed", &error))?,
    );

    if key.len() != KEY_LENGTH || expected_hash.len() != HASH_LENGTH {
        return Err("Unexpected credential length.".into());
    }

    let actual_hash_bytes: [u8; HASH_LENGTH] = Sha256::digest(&key[..]).into();

    let actual_hash = Zeroizing::new(actual_hash_bytes);

    // Compare every byte without an early exit.
    let mut difference: u8 = 0;

    for i in 0..HASH_LENGTH {
        difference |= actual_hash[i] ^ expected_hash[i];
    }

    if difference != 0 {
        return Err("Retrieved key does not match the stored reference.".into());
    }

    println!("PASS: Key retrieved by a separate process.");
    println!("PASS: Retrieved key matches the original test reference.");
    println!("VERIFY PROCESS: SUCCESS");

    Ok(())
}

fn delete_one(entry: &Entry) -> ProofResult<()> {
    match entry.delete_credential() {
        Ok(()) | Err(KeyringError::NoEntry) => {}

        Err(error) => {
            return Err(safe_keyring_error("Credential deletion failed", &error));
        }
    }

    match entry.get_secret() {
        Err(KeyringError::NoEntry) => Ok(()),

        Ok(secret) => {
            let _secret = Zeroizing::new(secret);
            Err("Credential still exists after deletion.".into())
        }

        Err(error) => Err(safe_keyring_error(
            "Credential deletion verification failed",
            &error,
        )),
    }
}

fn delete() -> ProofResult<()> {
    println!("===== KEY CLEANUP PROCESS =====");

    check_store()?;

    let key_entry = entry(KEY_USER)?;
    let hash_entry = entry(HASH_USER)?;

    delete_one(&key_entry)?;
    println!("PASS: Database-key test credential removed.");

    delete_one(&hash_entry)?;
    println!("PASS: SHA-256 test reference credential removed.");

    println!("CLEANUP: SUCCESS");

    Ok(())
}

fn run() -> ProofResult<()> {
    match std::env::args().nth(1).as_deref() {
        Some("store") => store(),
        Some("verify") => verify(),
        Some("delete") => delete(),

        _ => Err("Usage: key_manager_integration_proof <store|verify|delete>".into()),
    }
}

fn main() {
    if let Err(error) = run() {
        eprintln!("ERROR: {error}");
        std::process::exit(1);
    }
}
