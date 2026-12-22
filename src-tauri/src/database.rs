use sqlx::{
    SqlitePool,
    sqlite::{SqliteConnectOptions, SqlitePoolOptions},
};

use std::path::Path;

use crate::{
    key_manager::load_or_create_database_key,
    lifecycle::{DatabaseLifecycle, LifecycleError, OperationPermit},
};

/// Owns the application's database pool and its process-local lifecycle gate.
///
/// Database-facing commands must obtain a guarded pool through
/// [`DatabaseState::acquire_operation`] and keep the returned permit alive until
/// their database work has completed. The raw pool is intentionally private.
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

    /// Returns a pool clone together with a permit that must outlive all work
    /// performed through that clone. Closing the application rejects new permits.
    pub(crate) fn acquire_operation(&self) -> Result<DatabaseOperation, LifecycleError> {
        let permit = self.lifecycle.acquire_operation()?;
        Ok(DatabaseOperation {
            pool: self.pool.clone(),
            _permit: permit,
        })
    }

    /// Stop accepting database work, wait for guarded work to finish, then close
    /// the SQLx pool. Call from the Tauri `RunEvent::Exit` callback.
    pub fn shutdown(&self) -> Result<(), LifecycleError> {
        // Attempt pool closure even if lifecycle coordination is poisoned.
        // SQLx close also prevents new pool acquisitions and drains checked-out
        // connections before returning.
        let lifecycle_result = self.lifecycle.begin_close();
        tauri::async_runtime::block_on(self.pool.close());
        lifecycle_result
    }
}

/// A pool handle whose lifetime is coupled to a lifecycle permit.
/// Keep this value alive for the entire database operation, including awaits.
pub(crate) struct DatabaseOperation {
    pool: SqlitePool,
    _permit: OperationPermit,
}

impl DatabaseOperation {
    pub(crate) fn pool(&self) -> &SqlitePool {
        &self.pool
    }
}
