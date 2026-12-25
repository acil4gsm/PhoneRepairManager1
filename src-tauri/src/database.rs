use sqlx::{
    SqliteConnection, SqlitePool,
    pool::PoolConnection,
    sqlite::{SqliteConnectOptions, SqlitePoolOptions},
};

use std::path::{Path, PathBuf};

use crate::{
    app_error::AppError,
    key_manager::load_or_create_database_key,
    lifecycle::{DatabaseLifecycle, MaintenancePermit, OperationPermit},
    process_lock::DatabaseProcessLock,
};

/// Owns the application's database pool and its process-local lifecycle gate.
///
/// Database-facing commands must obtain a guarded connection through
/// [DatabaseState::acquire_operation] and keep the returned operation alive
/// until their database work has completed. The raw pool is intentionally private.
pub struct DatabaseState {
    pool: SqlitePool,
    database_path: PathBuf,
    lifecycle: DatabaseLifecycle,
    // Keep OS-level exclusive ownership until the pool has shut down and this state drops.
    #[cfg(not(test))]
    _process_lock: DatabaseProcessLock,
}

impl DatabaseState {
    /// Builds a database state around a disposable pool for command-level tests.
    #[cfg(test)]
    pub(crate) fn from_test_pool(pool: SqlitePool) -> Self {
        Self {
            pool,
            database_path: PathBuf::new(),
            lifecycle: DatabaseLifecycle::new(),
        }
    }

    #[cfg(test)]
    pub(crate) fn test_pool(&self) -> &SqlitePool {
        &self.pool
    }

    /// Initializes SQLCipher and runs the currently bundled migrations.
    ///
    /// Existing databases without a stored key are rejected by the key manager.
    pub async fn initialize(database_path: &Path) -> Result<Self, Box<dyn std::error::Error>> {
        // Acquire exclusive process ownership before key access, DB open, or migration.
        let _process_lock = DatabaseProcessLock::acquire(database_path)?;

        // Complete any password-verified restore before reading the database key.
        crate::backup::apply_pending_restore(database_path).await?;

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
            database_path: database_path.to_path_buf(),
            lifecycle: DatabaseLifecycle::new(),
            #[cfg(not(test))]
            _process_lock,
        })
    }

    pub(crate) fn database_path(&self) -> &Path {
        &self.database_path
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

    /// Acquires exclusive database maintenance access (backup/restore).
    pub(crate) async fn acquire_maintenance_operation(
        &self,
    ) -> Result<MaintenanceDatabaseOperation, AppError> {
        let permit = self.lifecycle.acquire_maintenance().await?;
        let connection = self.pool.acquire().await?;
        Ok(MaintenanceDatabaseOperation {
            connection,
            _permit: permit,
        })
    }

    /// Stop accepting database work, wait for guarded work to finish, then close
    /// the SQLx pool. The process lock remains held until DatabaseState is dropped.
    pub async fn shutdown(&self) {
        self.lifecycle.begin_close().await;
        self.pool.close().await;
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

/// A checked-out connection held under the exclusive database maintenance gate.
pub(crate) struct MaintenanceDatabaseOperation {
    connection: PoolConnection<sqlx::Sqlite>,
    _permit: MaintenancePermit,
}

impl MaintenanceDatabaseOperation {
    pub(crate) fn connection(&mut self) -> &mut SqliteConnection {
        &mut self.connection
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use sqlx::Row;
    use std::sync::Arc;
    use tokio::time::{Duration, timeout};

    async fn test_database_state() -> DatabaseState {
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .expect("In-memory SQLite pool should initialize");

        DatabaseState {
            pool,
            database_path: std::path::PathBuf::new(),
            lifecycle: DatabaseLifecycle::new(),
        }
    }

    #[test]
    fn guarded_database_operation_executes_queries() {
        tokio::runtime::Builder::new_multi_thread()
            .enable_time()
            .build()
            .unwrap()
            .block_on(async {
                let database = test_database_state().await;
                let mut operation = database
                    .acquire_operation()
                    .await
                    .expect("An open database should allow an operation");

                let row = sqlx::query("SELECT 42 AS answer")
                    .fetch_one(operation.connection())
                    .await
                    .expect("The guarded connection should execute a query");

                let answer: i64 = row
                    .try_get("answer")
                    .expect("The query result should contain its answer");

                assert_eq!(answer, 42);

                drop(operation);
                database.shutdown().await;
            });
    }

    #[test]
    fn shutdown_waits_for_database_operations_and_rejects_new_work() {
        tokio::runtime::Builder::new_multi_thread()
            .enable_time()
            .build()
            .unwrap()
            .block_on(async {
                let database = Arc::new(test_database_state().await);
                let operation = database
                    .acquire_operation()
                    .await
                    .expect("An open database should allow an operation");

                let closing_database = Arc::clone(&database);
                let closing = tokio::spawn(async move {
                    closing_database.shutdown().await;
                });

                timeout(Duration::from_secs(2), async {
                    while !database.lifecycle.is_closing() {
                        tokio::task::yield_now().await;
                    }
                })
                .await
                .expect("Shutdown should enter the closing state promptly");

                let closing_error = match database.acquire_operation().await {
                    Err(error) => error,
                    Ok(operation) => {
                        drop(operation);
                        panic!("Shutdown must reject new work after closing starts");
                    }
                };

                assert_eq!(closing_error, AppError::database_closing());
                assert!(
                    !closing.is_finished(),
                    "Shutdown must wait while an operation still owns its permit"
                );

                drop(operation);

                timeout(Duration::from_secs(2), closing)
                    .await
                    .expect("Shutdown should finish after the active operation releases")
                    .expect("Shutdown task should not panic");

                assert_eq!(
                    database.acquire_operation().await.err(),
                    Some(AppError::database_closing()),
                    "A closed database must permanently reject new operations"
                );
            });
    }
}
