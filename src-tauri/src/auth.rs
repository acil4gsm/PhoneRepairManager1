//! Password hashing primitives for the local authentication service.
//!
//! Passwords are never persisted in plaintext. The PHC-encoded Argon2id hash
//! contains a unique random salt and the parameters needed for verification.

use argon2::{
    Algorithm, Argon2, Params, Version,
    password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString},
};
use zeroize::Zeroizing;

const SALT_LENGTH: usize = 16;
const OUTPUT_LENGTH: usize = 32;
const MEMORY_KIB: u32 = 64 * 1024;
const ITERATIONS: u32 = 3;
const PARALLELISM: u32 = 1;
const MIN_PASSWORD_BYTES: usize = 12;
const MAX_PASSWORD_BYTES: usize = 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PasswordHashError {
    InvalidLength,
    RandomSourceUnavailable,
    HashingFailed,
}

/// Hash a password with Argon2id v=19 using a fresh 128-bit salt.
///
/// Parameters are deliberately explicit and encoded in the resulting PHC
/// string so verification remains compatible if defaults change later.
pub fn hash_password(password: &str) -> Result<String, PasswordHashError> {
    validate_password_length(password)?;

    let mut salt_bytes = Zeroizing::new([0_u8; SALT_LENGTH]);
    getrandom::fill(&mut *salt_bytes).map_err(|_| PasswordHashError::RandomSourceUnavailable)?;

    let salt =
        SaltString::encode_b64(&*salt_bytes).map_err(|_| PasswordHashError::HashingFailed)?;

    let params = Params::new(MEMORY_KIB, ITERATIONS, PARALLELISM, Some(OUTPUT_LENGTH))
        .map_err(|_| PasswordHashError::HashingFailed)?;

    let argon2 = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
    let hash = argon2
        .hash_password(password.as_bytes(), &salt)
        .map_err(|_| PasswordHashError::HashingFailed)?;

    Ok(hash.to_string())
}

/// Verify a candidate against a stored PHC-encoded Argon2 password hash.
/// The verifier honors the parameters embedded in the PHC string. Malformed
/// hashes and all verification failures are treated as a mismatch.
pub fn verify_password(password: &str, encoded_hash: &str) -> bool {
    if password.is_empty() || password.len() > MAX_PASSWORD_BYTES {
        return false;
    }

    let Ok(parsed_hash) = PasswordHash::new(encoded_hash) else {
        return false;
    };

    Argon2::default()
        .verify_password(password.as_bytes(), &parsed_hash)
        .is_ok()
}

fn validate_password_length(password: &str) -> Result<(), PasswordHashError> {
    if !(MIN_PASSWORD_BYTES..=MAX_PASSWORD_BYTES).contains(&password.len()) {
        return Err(PasswordHashError::InvalidLength);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashes_use_argon2id_with_explicit_work_factors() {
        let hash = hash_password("correct horse battery staple").unwrap();

        assert!(hash.starts_with("$argon2id$v=19$m=65536,t=3,p=1$"));
        assert!(hash_password("correct horse battery staple").unwrap() != hash);
    }

    #[test]
    fn verifies_only_the_matching_password() {
        let hash = hash_password("a-long-and-unique-password").unwrap();

        assert!(verify_password("a-long-and-unique-password", &hash));
        assert!(!verify_password("a-different-password", &hash));
        assert!(!verify_password(
            "a-long-and-unique-password",
            "not-a-phc-hash"
        ));
    }

    #[test]
    fn password_length_is_bounded_before_hashing() {
        assert_eq!(
            hash_password("short").unwrap_err(),
            PasswordHashError::InvalidLength
        );
        assert_eq!(
            hash_password(&"x".repeat(MAX_PASSWORD_BYTES + 1)).unwrap_err(),
            PasswordHashError::InvalidLength
        );
        assert!(!verify_password("", "$argon2id$malformed"));
        assert!(!verify_password(
            &"x".repeat(MAX_PASSWORD_BYTES + 1),
            "$argon2id$malformed"
        ));
    }
}
