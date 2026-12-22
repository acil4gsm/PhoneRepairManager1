use super::*;

use sqlx::{
    Row,
    sqlite::{SqliteConnectOptions, SqlitePoolOptions},
};

#[test]
fn encrypted_database_key_lifecycle_is_safe() {
    tauri::async_runtime::block_on(async {
        let directory = TestDirectory::new();
        let database_path = directory.database_path();

        let store = MockSecretStore::new();

        // 1. First run: generate and store the encryption key.
        let first_key = load_or_create_with_store(&database_path, &store)
            .expect("First-run key generation should succeed");

        assert_eq!(first_key.len(), KEY_LENGTH);
        assert_eq!(store.set_calls.load(Ordering::SeqCst), 1);

        // 2. Create an encrypted database using the generated key.
        let options = SqliteConnectOptions::new()
            .filename(&database_path)
            .create_if_missing(true)
            .foreign_keys(true)
            .with_sqlcipher_key(&*first_key);

        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(options)
            .await
            .expect("Encrypted database creation should succeed");

        sqlx::query(
            "CREATE TABLE lifecycle_probe (
                id INTEGER PRIMARY KEY,
                value TEXT NOT NULL
            )",
        )
        .execute(&pool)
        .await
        .expect("Test table creation should succeed");

        sqlx::query("INSERT INTO lifecycle_probe (value) VALUES (?)")
            .bind("Persistent encrypted data")
            .execute(&pool)
            .await
            .expect("Test data insertion should succeed");

        pool.close().await;

        assert!(database_path.exists());

        // 3. Simulate application restart and retrieve the same key.
        let restored_key = load_or_create_with_store(&database_path, &store)
            .expect("Previously stored key should be retrieved");

        assert_eq!(
            &first_key[..],
            &restored_key[..],
            "Restart must retrieve the original encryption key"
        );

        assert_eq!(
            store.set_calls.load(Ordering::SeqCst),
            1,
            "Restart must not generate or store another key"
        );

        // 4. Reopen the existing encrypted database.
        let options = SqliteConnectOptions::new()
            .filename(&database_path)
            .create_if_missing(false)
            .with_sqlcipher_key(&*restored_key);

        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(options)
            .await
            .expect("Database should reopen with the restored key");

        let row = sqlx::query("SELECT value FROM lifecycle_probe WHERE id = 1")
            .fetch_one(&pool)
            .await
            .expect("Previously stored encrypted data should be readable");

        let value: String = row
            .try_get("value")
            .expect("Stored value should be readable");

        assert_eq!(value, "Persistent encrypted data");

        pool.close().await;

        // 5. Simulate loss of the stored key while the database remains.
        *store.secret.lock().unwrap() = None;

        let result = load_or_create_with_store(&database_path, &store);

        assert!(
            matches!(result, Err(KeyManagerError::MissingKeyForExistingDatabase)),
            "An existing encrypted database without its key must be rejected"
        );

        // 6. Never generate a replacement key for the existing database.
        assert_eq!(
            store.set_calls.load(Ordering::SeqCst),
            1,
            "A replacement key must never be generated for an existing database"
        );

        assert!(
            database_path.exists(),
            "The existing database must remain untouched"
        );
    });
}
