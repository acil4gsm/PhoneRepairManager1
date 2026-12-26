use sqlx::{
    ConnectOptions,
    sqlite::{SqliteConnectOptions, SqlitePoolOptions},
};
use std::{error::Error, path::PathBuf};

const DB_PATH: &str = "/tmp/phonerepair-sqlcipher-proof.db";

fn main() {
    let result = tauri::async_runtime::block_on(run());

    match result {
        Ok(()) => println!("\nSQLCIPHER PROOF: ALL TESTS PASSED"),
        Err(error) => {
            eprintln!("\nSQLCIPHER PROOF FAILED: {error}");
            std::process::exit(1);
        }
    }
}

fn connection_options(path: &PathBuf, key: &str, create: bool) -> SqliteConnectOptions {
    SqliteConnectOptions::new()
        .filename(path)
        .create_if_missing(create)
        .pragma("key", format!("'{key}'"))
        .disable_statement_logging()
}

async fn run() -> Result<(), Box<dyn Error>> {
    let key = std::env::var("SQLCIPHER_TEST_KEY")?;

    if key.len() < 32 || !key.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return Err("Test key must contain at least 32 ASCII alphanumeric characters".into());
    }

    let path = PathBuf::from(DB_PATH);

    println!("===== 1. Create encrypted database =====");

    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(connection_options(&path, &key, true))
        .await?;

    let cipher_version: String = sqlx::query_scalar("PRAGMA cipher_version")
        .fetch_one(&pool)
        .await?;

    println!("SQLCipher version: {cipher_version}");

    sqlx::query(
        "CREATE TABLE proof (
            id INTEGER PRIMARY KEY,
            value TEXT NOT NULL
        )",
    )
    .execute(&pool)
    .await?;

    sqlx::query("INSERT INTO proof (id, value) VALUES (1, 'SQLCipher works')")
        .execute(&pool)
        .await?;

    pool.close().await;

    println!("Encrypted database created and connection closed.");

    println!("\n===== 2. Reject incorrect key =====");

    let wrong_key = if key == "x".repeat(32) {
        "y".repeat(32)
    } else {
        "x".repeat(32)
    };

    match SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(connection_options(&path, &wrong_key, false))
        .await
    {
        Ok(wrong_pool) => {
            let result: Result<String, sqlx::Error> =
                sqlx::query_scalar("SELECT value FROM proof WHERE id = 1")
                    .fetch_one(&wrong_pool)
                    .await;

            wrong_pool.close().await;

            if result.is_ok() {
                return Err("Incorrect key unexpectedly read the database".into());
            }

            println!("Incorrect key rejected during database query.");
        }
        Err(_) => {
            println!("Incorrect key rejected during connection.");
        }
    }

    println!("\n===== 3. Reopen using correct key =====");

    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(connection_options(&path, &key, false))
        .await?;

    let value: String = sqlx::query_scalar("SELECT value FROM proof WHERE id = 1")
        .fetch_one(&pool)
        .await?;

    if value != "SQLCipher works" {
        pool.close().await;
        return Err("Unexpected database content".into());
    }

    println!("Correct key successfully read the stored record.");

    pool.close().await;

    println!("\nDatabase path: {DB_PATH}");
    println!("All SQLx encryption and key-validation tests passed.");

    Ok(())
}
