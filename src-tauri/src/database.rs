use sqlx::{
    SqliteConnection, SqlitePool,
    pool::PoolConnection,
    sqlite::{SqliteConnectOptions, SqlitePoolOptions},
};

use std::path::Path;

use crate::{
    app_error::AppError,
    key_manager::load_or_create_database_key,
    lifecycle::{DatabaseLifecycle, LifecycleError, OperationPermit},
};

/// Owns the application's database pool and its process-local lifecycle gate.
///
/// Database-facing commands must obtain a guarded connection through
/// [`DatabaseState::acquire_operation`] and keep the returned operation alive
/// until their database work has completed. The raw pool is intentionally private.
pub struct DatabaseState {
    pool: SqlitePool,
    lifecycle: DatabaseLifecycle,
}

impl DatabaseState {
    /// Initializes SQLCipher and runs the currently bundled migrations.
    ///
    /// Existing databases without a stored key are rejected by the key manager.
    pub async fn initialize(database_path: &Path) -> Result<Self, Box<dyn std::error::Error>> {
        // Retrieve or securely provision the database encryption key.
        let encryption_key = load_or_create_database_key(database_path)?;

        // Configure SQLCipher before establishing the connection.
        let options = SqliteConnectOptions::new()
            .filename(database_path)
            .create_if_missing(true)
            .foreign_keys(true)
            .with_sqlcipher_key(&encryption_key);

        // Establish an encrypted database connection.
        let pool = SqlitePoolOptions::new()
            .max_connections(5)
            .connect_with(options)
            .await?;

        // Run the existing bundled migrations only after encrypted access succeeds.
        sqlx::migrate!("./migrations").run(&pool).await?;

        Ok(Self {
            pool,
            lifecycle: DatabaseLifecycle::new(),
        })
    }

    /// Acquires one checked-out connection while holding a lifecycle permit.
    pub(crate) async fn acquire_operation(&self) -> Result<DatabaseOperation, AppError> {
        let permit = self.lifecycle.acquire_operation().await?;
        let connection = self.pool.acquire().await?;
        Ok(DatabaseOperation {
            connection,
            _permit: permit,
        })
    }

    /// Stop accepting database work, wait for guarded work to finish, then close
    /// the SQLx pool. Call from the Tauri `RunEvent::Exit` callback.
    pub async fn shutdown(&self) -> Result<(), LifecycleError> {
        // Pool closure is attempted even if lifecycle coordination reports an error.
        let lifecycle_result = self.lifecycle.begin_close().await;
        self.pool.close().await;
        lifecycle_result
    }
}

/// A single checked-out connection whose lifetime is coupled to a lifecycle permit.
/// Keep this value alive for the entire database operation, including awaits.
pub(crate) struct DatabaseOperation {
    connection: PoolConnection<sqlx::Sqlite>,
    _permit: OperationPermit,
}

impl DatabaseOperation {
    pub(crate) fn connection(&mut self) -> &mut SqliteConnection {
        &mut self.connection
    }
}
