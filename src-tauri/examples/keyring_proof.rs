#[cfg(windows)]
use keyring_core::{Entry, Error};
#[cfg(windows)]
use std::sync::OnceLock;
#[cfg(windows)]
use zeroize::Zeroizing;

#[cfg(windows)]
const SERVICE: &str = "com.phonerepairmanager.keyring-proof";
#[cfg(windows)]
const USERNAME: &str = "keyring-proof-v1";

#[cfg(windows)]
static STORE_INITIALIZED: OnceLock<bool> = OnceLock::new();

#[cfg(windows)]
fn entry() -> Result<Entry, Box<dyn std::error::Error>> {
    let initialized =
        STORE_INITIALIZED.get_or_init(|| match windows_native_keyring_store::Store::new() {
            Ok(store) => {
                keyring_core::set_default_store(store);
                true
            }
            Err(_) => false,
        });
    if !initialized {
        return Err(std::io::Error::other("Windows Credential Manager is unavailable.").into());
    }
    Ok(Entry::new(SERVICE, USERNAME)?)
}

#[cfg(windows)]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("===== Native Windows Credential Store Proof =====");
    let entry = entry()?;

    // This proof uses a dedicated test service and never touches production credentials.
    match entry.get_secret() {
        Ok(secret) => {
            let _secret = Zeroizing::new(secret);
            entry.delete_credential()?;
        }
        Err(Error::NoEntry) => {}
        Err(error) => {
            return Err(std::io::Error::other(format!("Credential read failed: {error:?}")).into());
        }
    }

    const SECRET_V1: &[u8] = b"keyring-proof-test-secret-v1";
    entry.set_secret(SECRET_V1)?;
    let retrieved_v1 = Zeroizing::new(entry.get_secret()?);
    if retrieved_v1.as_slice() != SECRET_V1 {
        return Err(std::io::Error::other("Initial secret does not match.").into());
    }
    println!("PASS: Initial secret stored, retrieved and verified.");

    const SECRET_V2: &[u8] = b"keyring-proof-test-secret-v2";
    entry.set_secret(SECRET_V2)?;
    let retrieved_v2 = Zeroizing::new(entry.get_secret()?);
    if retrieved_v2.as_slice() != SECRET_V2 {
        return Err(std::io::Error::other("Replacement secret does not match.").into());
    }
    println!("PASS: Secret replacement persisted.");

    entry.delete_credential()?;
    match entry.get_secret() {
        Err(Error::NoEntry) => println!("PASS: Deleted credential returns NoEntry."),
        Ok(secret) => {
            let _secret = Zeroizing::new(secret);
            return Err(std::io::Error::other("Credential still exists after deletion.").into());
        }
        Err(error) => {
            return Err(
                std::io::Error::other(format!("Unexpected post-delete error: {error:?}")).into(),
            );
        }
    }

    println!("KEYRING PROOF: ALL TESTS PASSED");
    Ok(())
}

#[cfg(not(windows))]
fn main() {
    eprintln!("The credential-store proof is supported only on Windows.");
}
