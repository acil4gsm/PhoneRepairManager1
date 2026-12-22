use keyring::{Entry, Error};
use std::error::Error as StdError;

const SERVICE: &str = "com.phonerepairmanager.keyring-proof";
const USERNAME: &str = "keyring-proof-v1";

fn fail(message: impl Into<String>) -> Box<dyn StdError> {
    std::io::Error::other(message.into()).into()
}

fn main() -> Result<(), Box<dyn StdError>> {
    println!("===== Keyring Proof =====");

    // 1. Verify that the operating-system credential store is available.
    Entry::store_status()
        .as_ref()
        .map_err(|error| fail(format!("Credential store initialization failed: {error:?}")))?;

    println!("PASS: Credential store initialized.");

    // 2. Create an isolated test entry.
    let entry = Entry::new(SERVICE, USERNAME)?;

    println!("PASS: Test entry created.");

    // Remove stale test data from an earlier interrupted run.
    match entry.get_secret() {
        Ok(_) => entry.delete_credential()?,
        Err(Error::NoEntry) => {}
        Err(error) => {
            return Err(fail(format!(
                "Cannot inspect existing test entry: {error:?}"
            )));
        }
    }

    // 3. Store the first test secret.
    const SECRET_V1: &[u8] = b"keyring-proof-test-secret-v1";
    entry.set_secret(SECRET_V1)?;

    println!("PASS: Initial secret stored.");

    // 4. Retrieve and verify the first secret.
    let retrieved_v1 = entry.get_secret()?;

    if retrieved_v1.as_slice() != SECRET_V1 {
        return Err(fail("Retrieved initial secret does not match."));
    }

    println!("PASS: Initial secret retrieved and verified.");

    // 5. Replace the existing secret.
    const SECRET_V2: &[u8] = b"keyring-proof-test-secret-v2";
    entry.set_secret(SECRET_V2)?;

    println!("PASS: Existing secret replaced.");

    // 6. Verify that the replacement was persisted.
    let retrieved_v2 = entry.get_secret()?;

    if retrieved_v2.as_slice() != SECRET_V2 {
        return Err(fail("Retrieved replacement secret does not match."));
    }

    println!("PASS: Replacement secret retrieved and verified.");

    // 7. Delete the test credential.
    entry.delete_credential()?;

    println!("PASS: Test credential deleted.");

    // 8. Verify that the deleted credential is reported as NoEntry.
    match entry.get_secret() {
        Err(Error::NoEntry) => {
            println!("PASS: Deleted credential correctly returns NoEntry.");
        }
        Err(error) => {
            return Err(fail(format!("Unexpected error after deletion: {error:?}")));
        }
        Ok(_) => {
            return Err(fail("Credential still exists after deletion."));
        }
    }

    println!();
    println!("KEYRING PROOF: ALL TESTS PASSED");

    Ok(())
}
