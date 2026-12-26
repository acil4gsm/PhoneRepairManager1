//! Cryptographic primitives for automatic-backup recovery.
//!
//! The recovery code has 256 bits of random entropy and a checksum. The code
//! itself is never persisted by this module. The master salt is public metadata
//! and must be carried in each automatic archive so another Windows profile
//! can derive the same master key during recovery.
use argon2::{Algorithm, Argon2, Params, Version};
use getrandom::fill;
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

const CODE_BYTES: usize = 32;
const CHECKSUM_BYTES: usize = 2;
const MASTER_KEY_BYTES: usize = 32;
const SALT_BYTES: usize = 16;
const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
const CODE_PREFIX: &str = "PRM1";
const MASTER_DOMAIN: &[u8] = b"PRM-AUTO-BACKUP-MASTER-V1\0";
const ARCHIVE_DOMAIN: &[u8] = b"PRM-AUTO-BACKUP-ARCHIVE-V1\0";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecoveryCodeError {
    RandomSourceUnavailable,
    InvalidCode,
    KdfFailure,
}

impl std::fmt::Display for RecoveryCodeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::RandomSourceUnavailable => write!(f, "Secure random generation failed"),
            Self::InvalidCode => write!(f, "Recovery code is invalid"),
            Self::KdfFailure => write!(f, "Recovery key derivation failed"),
        }
    }
}
impl std::error::Error for RecoveryCodeError {}

/// Volatile first-run setup material. It is intentionally never serialized or persisted.
pub(crate) struct PendingRecoverySetup {
    pub salt: [u8; SALT_BYTES],
    pub master_key: Zeroizing<[u8; MASTER_KEY_BYTES]>,
}

#[derive(Default)]
pub(crate) struct RecoverySetupState {
    pending: std::sync::Mutex<Option<PendingRecoverySetup>>,
}

impl RecoverySetupState {
    /// Generate a one-time display code and retain only the short-lived setup state in RAM.
    pub(crate) fn begin(&self) -> Result<String, RecoveryCodeError> {
        let mut pending = self
            .pending
            .lock()
            .map_err(|_| RecoveryCodeError::KdfFailure)?;
        if pending.is_some() {
            return Err(RecoveryCodeError::KdfFailure);
        }
        let code = Zeroizing::new(generate_recovery_code()?);
        let mut salt = [0u8; SALT_BYTES];
        fill(&mut salt).map_err(|_| RecoveryCodeError::RandomSourceUnavailable)?;
        let master_key = derive_master_key(&code, &salt)?;
        let display_code = code.to_string();
        *pending = Some(PendingRecoverySetup { salt, master_key });
        Ok(display_code)
    }

    /// Copy the short-lived derived material so a failed credential-store write can be retried.
    /// The pending state is cleared only after the caller confirms persistence succeeded.
    pub(crate) fn snapshot(&self) -> Result<Option<PendingRecoverySetup>, RecoveryCodeError> {
        self.pending
            .lock()
            .map(|pending| {
                pending.as_ref().map(|value| PendingRecoverySetup {
                    salt: value.salt,
                    master_key: Zeroizing::new(*value.master_key),
                })
            })
            .map_err(|_| RecoveryCodeError::KdfFailure)
    }

    pub(crate) fn take(&self) -> Result<Option<PendingRecoverySetup>, RecoveryCodeError> {
        self.pending
            .lock()
            .map(|mut pending| pending.take())
            .map_err(|_| RecoveryCodeError::KdfFailure)
    }
}

/// Generates a one-time-display recovery code containing 256 random bits.
/// Callers must display the returned string only during initial setup.
pub fn generate_recovery_code() -> Result<String, RecoveryCodeError> {
    let mut payload = Zeroizing::new([0u8; CODE_BYTES + CHECKSUM_BYTES]);
    fill(&mut payload[..CODE_BYTES]).map_err(|_| RecoveryCodeError::RandomSourceUnavailable)?;
    let mut checksum_input = Zeroizing::new(Vec::with_capacity(CODE_BYTES + CODE_PREFIX.len()));
    checksum_input.extend_from_slice(CODE_PREFIX.as_bytes());
    checksum_input.extend_from_slice(&payload[..CODE_BYTES]);
    let digest = Sha256::digest(&checksum_input);
    payload[CODE_BYTES..].copy_from_slice(&digest[..CHECKSUM_BYTES]);
    Ok(format!("{CODE_PREFIX}-{}", encode_base32(&payload[..])))
}

/// Derives the stable master key. The caller stores only this key in the OS
/// credential manager; neither this function nor its inputs are persisted.
pub fn derive_master_key(
    recovery_code: &str,
    master_salt: &[u8; SALT_BYTES],
) -> Result<Zeroizing<[u8; MASTER_KEY_BYTES]>, RecoveryCodeError> {
    let decoded = decode_recovery_code(recovery_code)?;
    let mut password = Zeroizing::new(Vec::with_capacity(MASTER_DOMAIN.len() + CODE_BYTES));
    password.extend_from_slice(MASTER_DOMAIN);
    password.extend_from_slice(&decoded[..CODE_BYTES]);
    derive_argon_key(&password, master_salt)
}

/// Derives a distinct SQLCipher key for one archive. A fresh random archive
/// salt is mandatory for every archive; the domain prefix prevents key reuse
/// with the master-key derivation operation.
pub fn derive_archive_key(
    master_key: &[u8; MASTER_KEY_BYTES],
    archive_salt: &[u8; SALT_BYTES],
) -> Result<Zeroizing<[u8; MASTER_KEY_BYTES]>, RecoveryCodeError> {
    let mut password = Zeroizing::new(Vec::with_capacity(ARCHIVE_DOMAIN.len() + MASTER_KEY_BYTES));
    password.extend_from_slice(ARCHIVE_DOMAIN);
    password.extend_from_slice(master_key);
    derive_argon_key(&password, archive_salt)
}

fn derive_argon_key(
    password: &[u8],
    salt: &[u8; SALT_BYTES],
) -> Result<Zeroizing<[u8; MASTER_KEY_BYTES]>, RecoveryCodeError> {
    let params = Params::new(64 * 1024, 3, 1, Some(MASTER_KEY_BYTES))
        .map_err(|_| RecoveryCodeError::KdfFailure)?;
    let argon = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
    let mut key = Zeroizing::new([0u8; MASTER_KEY_BYTES]);
    argon
        .hash_password_into(password, salt, &mut *key)
        .map_err(|_| RecoveryCodeError::KdfFailure)?;
    Ok(key)
}

fn decode_recovery_code(
    code: &str,
) -> Result<Zeroizing<[u8; CODE_BYTES + CHECKSUM_BYTES]>, RecoveryCodeError> {
    let normalized = code.trim().to_ascii_uppercase().replace('-', "");
    let expected_prefix = CODE_PREFIX;
    if !normalized.starts_with(expected_prefix) {
        return Err(RecoveryCodeError::InvalidCode);
    }
    let encoded = &normalized[expected_prefix.len()..];
    let decoded = decode_base32(encoded)?;
    let mut payload = Zeroizing::new([0u8; CODE_BYTES + CHECKSUM_BYTES]);
    if decoded.len() != payload.len() {
        return Err(RecoveryCodeError::InvalidCode);
    }
    payload.copy_from_slice(&decoded);
    let mut checksum_input = Zeroizing::new(Vec::with_capacity(CODE_BYTES + CODE_PREFIX.len()));
    checksum_input.extend_from_slice(CODE_PREFIX.as_bytes());
    checksum_input.extend_from_slice(&payload[..CODE_BYTES]);
    let digest = Sha256::digest(&checksum_input);
    if payload[CODE_BYTES..] != digest[..CHECKSUM_BYTES] {
        return Err(RecoveryCodeError::InvalidCode);
    }
    Ok(payload)
}

fn encode_base32(bytes: &[u8]) -> String {
    let mut output = String::new();
    let mut accumulator: u32 = 0;
    let mut bits = 0u8;
    for byte in bytes {
        accumulator = (accumulator << 8) | u32::from(*byte);
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            output.push(ALPHABET[((accumulator >> bits) & 31) as usize] as char);
        }
    }
    if bits > 0 {
        output.push(ALPHABET[((accumulator << (5 - bits)) & 31) as usize] as char);
    }
    output
}

fn decode_base32(encoded: &str) -> Result<Zeroizing<Vec<u8>>, RecoveryCodeError> {
    let mut output = Zeroizing::new(Vec::with_capacity(encoded.len() * 5 / 8));
    let mut accumulator: u32 = 0;
    let mut bits = 0u8;
    for byte in encoded.bytes() {
        let value = ALPHABET
            .iter()
            .position(|candidate| *candidate == byte)
            .ok_or(RecoveryCodeError::InvalidCode)? as u32;
        accumulator = (accumulator << 5) | value;
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            output.push(((accumulator >> bits) & 0xff) as u8);
        }
    }
    if bits > 0 && (accumulator & ((1u32 << bits) - 1)) != 0 {
        return Err(RecoveryCodeError::InvalidCode);
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn setup_snapshot_preserves_pending_material_until_explicit_take() {
        let state = RecoverySetupState {
            pending: std::sync::Mutex::new(Some(PendingRecoverySetup {
                salt: [0x42; SALT_BYTES],
                master_key: Zeroizing::new([0xA5; MASTER_KEY_BYTES]),
            })),
        };

        let snapshot = state.snapshot().unwrap().unwrap();
        assert_eq!(snapshot.salt, [0x42; SALT_BYTES]);
        assert_eq!(&snapshot.master_key[..], &[0xA5; MASTER_KEY_BYTES]);
        assert!(state.pending.lock().unwrap().is_some());

        let _consumed = state.take().unwrap().unwrap();
        assert!(state.snapshot().unwrap().is_none());
    }

    #[test]
    fn generated_recovery_code_round_trips_and_detects_typographical_errors() {
        let code = generate_recovery_code().unwrap();
        let decoded = decode_recovery_code(&code).unwrap();
        assert_eq!(decoded.len(), CODE_BYTES + CHECKSUM_BYTES);
        let mut damaged = code.into_bytes();
        let index = damaged.len() - 2;
        damaged[index] = if damaged[index] == b'0' { b'1' } else { b'0' };
        let damaged = String::from_utf8(damaged).unwrap();
        assert!(matches!(
            decode_recovery_code(&damaged),
            Err(RecoveryCodeError::InvalidCode)
        ));
    }

    #[test]
    fn recovery_code_has_256_bits_and_unique_generation() {
        let first = generate_recovery_code().unwrap();
        let second = generate_recovery_code().unwrap();
        assert_ne!(first, second);
        assert!(first.starts_with("PRM1-"));
        assert_eq!(first.len(), 5 + 55);
    }

    #[test]
    fn master_and_archive_keys_are_deterministic_but_salt_specific() {
        let code = generate_recovery_code().unwrap();
        let master_salt = [0x31; SALT_BYTES];
        let master = derive_master_key(&code, &master_salt).unwrap();
        let same_master = derive_master_key(&code, &master_salt).unwrap();
        assert_eq!(&master[..], &same_master[..]);

        let first = derive_archive_key(&master, &[0x11; SALT_BYTES]).unwrap();
        let same = derive_archive_key(&master, &[0x11; SALT_BYTES]).unwrap();
        let other = derive_archive_key(&master, &[0x22; SALT_BYTES]).unwrap();
        assert_eq!(&first[..], &same[..]);
        assert_ne!(&first[..], &other[..]);
        assert_ne!(&master[..], &first[..]);
    }

    #[test]
    fn recovery_code_checksum_is_not_a_substitute_for_randomness_or_password_validation() {
        assert!(matches!(
            derive_master_key("PRM1-INVALID", &[0u8; SALT_BYTES]),
            Err(RecoveryCodeError::InvalidCode)
        ));
    }
}
