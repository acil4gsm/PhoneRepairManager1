use sqlx::{
    Row, SqlitePool,
    sqlite::{SqliteConnectOptions, SqlitePoolOptions},
};

use std::{
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

const TEST_KEY: [u8; 32] = [0xA5; 32];
const WRONG_KEY: [u8; 32] = [0x5A; 32];

struct TestDirectory {
    path: PathBuf,
}

impl TestDirectory {
    fn new() -> Self {
        static COUNTER: AtomicU64 = AtomicU64::new(0);

        let id = COUNTER.fetch_add(1, Ordering::SeqCst);

        let path = std::env::temp_dir().join(format!(
            "phone-repair-sqlcipher-test-{}-{id}",
            std::process::id()
        ));

        std::fs::create_dir_all(&path).expect("Failed to create temporary test directory");

        Self { path }
    }

    fn database_path(&self) -> PathBuf {
        self.path.join("encrypted-test.db")
    }
}

impl Drop for TestDirectory {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

async fn create_encrypted_database(database_path: &Path, key: &[u8; 32]) -> SqlitePool {
    let options = SqliteConnectOptions::new()
        .filename(database_path)
        .create_if_missing(true)
        .foreign_keys(true)
        .with_sqlcipher_key(key);

    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(options)
        .await
        .expect("Failed to create encrypted database");

    sqlx::query(
        "CREATE TABLE encryption_probe (
            id INTEGER PRIMARY KEY,
            value TEXT NOT NULL
        )",
    )
    .execute(&pool)
    .await
    .expect("Failed to create test table");

    sqlx::query("INSERT INTO encryption_probe (value) VALUES (?)")
        .bind("SQLCipher integration test")
        .execute(&pool)
        .await
        .expect("Failed to insert test data");

    pool
}

#[test]
fn encrypted_database_opens_with_correct_key() {
    tauri::async_runtime::block_on(async {
        let directory = TestDirectory::new();
        let database_path = directory.database_path();

        let pool = create_encrypted_database(&database_path, &TEST_KEY).await;

        pool.close().await;

        let header = std::fs::read(&database_path).expect("Failed to read encrypted database");

        assert!(header.len() >= 16, "Database file is unexpectedly small");

        assert_ne!(
            &header[..16],
            b"SQLite format 3\0",
            "Database has a plain SQLite header"
        );

        let options = SqliteConnectOptions::new()
            .filename(&database_path)
            .create_if_missing(false)
            .with_sqlcipher_key(&TEST_KEY);

        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(options)
            .await
            .expect("Correct encryption key should open the database");

        let row = sqlx::query("SELECT value FROM encryption_probe WHERE id = 1")
            .fetch_one(&pool)
            .await
            .expect("Failed to read encrypted test data");

        let value: String = row.try_get("value").expect("Failed to extract test value");

        assert_eq!(value, "SQLCipher integration test");

        pool.close().await;
    });
}

#[test]
fn encrypted_database_rejects_wrong_key() {
    tauri::async_runtime::block_on(async {
        let directory = TestDirectory::new();
        let database_path = directory.database_path();

        let pool = create_encrypted_database(&database_path, &TEST_KEY).await;

        pool.close().await;

        let options = SqliteConnectOptions::new()
            .filename(&database_path)
            .create_if_missing(false)
            .with_sqlcipher_key(&WRONG_KEY);

        let result = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(options)
            .await;

        assert!(
            result.is_err(),
            "Database must reject an incorrect encryption key"
        );
    });
}

#[test]
fn encrypted_database_cannot_be_read_without_key() {
    tauri::async_runtime::block_on(async {
        let directory = TestDirectory::new();
        let database_path = directory.database_path();

        let pool = create_encrypted_database(&database_path, &TEST_KEY).await;

        pool.close().await;

        let options = SqliteConnectOptions::new()
            .filename(&database_path)
            .read_only(true)
            .create_if_missing(false);

        let result = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(options)
            .await;

        match result {
            Ok(pool) => {
                let query_result = sqlx::query("SELECT count(*) FROM sqlite_master")
                    .fetch_one(&pool)
                    .await;

                assert!(
                    query_result.is_err(),
                    "Encrypted database must not be readable without a key"
                );

                pool.close().await;
            }
            Err(_) => {
                // Connection failure without a key is also acceptable.
            }
        }
    });
}
