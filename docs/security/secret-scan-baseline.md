# Secret-scan baseline

The single baseline entry in `.gitleaksignore` is a reviewed false positive from the initial source snapshot:

- Commit: `b8e236c1b0797b33b7b2b4944f55c29cd16c25fc`
- File: `src-tauri/examples/sqlcipher_proof.rs`
- Context: the example deliberately supplies an incorrect SQLCipher passphrase to verify that the encrypted database rejects the wrong key.
- Classification: test-only fixture, not an account password, API credential, signing key, production database key, or externally issued secret.

The old fixed test string had enough character variety to trigger Gitleaks' generic API-key entropy heuristic. The current example now derives a deterministic low-entropy wrong-key fixture that is guaranteed to differ from the supplied test key. The ignore entry is limited to the exact historical finding fingerprint; do not broaden it to the file or rule.

If the test fixture or its purpose changes, re-review and remove the baseline entry when it is no longer needed.
