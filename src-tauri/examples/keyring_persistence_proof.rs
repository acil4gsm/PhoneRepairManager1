use keyring::{Entry, Error};
use std::error::Error as StdError;

const SERVICE: &str = "com.phonerepairmanager.keyring-persistence-proof";
const USERNAME: &str = "persistence-proof-v1";
const SECRET: &[u8] = b"independent-process-persistence-test-v1";

fn fail(message: impl Into<String>) -> Box<dyn StdError> {
    std::io::Error::other(message.into()).into()
}

fn main() -> Result<(), Box<dyn StdError>> {
    let operation = std::env::args()
        .nth(1)
        .ok_or_else(|| fail("Expected: store, read, or delete"))?;

    Entry::store_status()
        .as_ref()
        .map_err(|error| fail(format!("Credential store unavailable: {error:?}")))?;

    let entry = Entry::new(SERVICE, USERNAME)?;

    match operation.as_str() {
        "store" => {
            match entry.get_secret() {
                Ok(_) => entry.delete_credential()?,
                Err(Error::NoEntry) => {}
                Err(error) => {
                    return Err(fail(format!("Cannot inspect entry: {error:?}")));
                }
            }

            entry.set_secret(SECRET)?;
            println!("PASS: Secret stored. Exit this process before running read.");
        }

        "read" => {
            let retrieved = entry.get_secret()?;

            if retrieved.as_slice() != SECRET {
                return Err(fail("Persisted secret does not match."));
            }

            println!("PASS: Secret retrieved by a separate process.");
        }

        "delete" => {
            entry.delete_credential()?;
            println!("PASS: Test secret deleted.");
        }

        _ => return Err(fail("Unknown operation. Use store, read, or delete.")),
    }

    Ok(())
}
