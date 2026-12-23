//! Async process-local coordination for database operations and exclusive maintenance.
//!
//! This gate does not replace SQLite/OS file locks. It coordinates work within
//! this application process and must be combined with cross-process locking
//! before backup/restore is exposed to multiple processes or LAN clients.

use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use tokio::sync::{OwnedRwLockReadGuard, OwnedRwLockWriteGuard, RwLock};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LifecycleError {
    Closing,
}

struct Inner {
    gate: Arc<RwLock<()>>,
    closing: AtomicBool,
}

/// A cloneable gate shared by all database-facing services in one process.
#[derive(Clone)]
pub struct DatabaseLifecycle {
    inner: Arc<Inner>,
}

impl Default for DatabaseLifecycle {
    fn default() -> Self {
        Self::new()
    }
}

impl DatabaseLifecycle {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(Inner {
                gate: Arc::new(RwLock::new(())),
                closing: AtomicBool::new(false),
            }),
        }
    }

    /// Wait asynchronously until normal work is permitted.
    pub async fn acquire_operation(&self) -> Result<OperationPermit, LifecycleError> {
        if self.inner.closing.load(Ordering::Acquire) {
            return Err(LifecycleError::Closing);
        }

        let guard = Arc::clone(&self.inner.gate).read_owned().await;

        // Closing may have started while this task was waiting for the read lock.
        if self.inner.closing.load(Ordering::Acquire) {
            drop(guard);
            return Err(LifecycleError::Closing);
        }

        Ok(OperationPermit { _guard: guard })
    }

    /// Exclusively block normal operations for backup/restore maintenance.
    // Reserved until the backup/restore service is integrated; do not remove this gate.
    #[allow(dead_code)]
    pub async fn acquire_maintenance(&self) -> Result<MaintenancePermit, LifecycleError> {
        if self.inner.closing.load(Ordering::Acquire) {
            return Err(LifecycleError::Closing);
        }

        let guard = Arc::clone(&self.inner.gate).write_owned().await;

        // Do not grant maintenance if shutdown began while this task was waiting.
        if self.inner.closing.load(Ordering::Acquire) {
            drop(guard);
            return Err(LifecycleError::Closing);
        }

        Ok(MaintenancePermit { _guard: guard })
    }

    /// Returns whether shutdown has started.
    #[cfg(test)]
    pub(crate) fn is_closing(&self) -> bool {
        self.inner.closing.load(Ordering::Acquire)
    }

    /// Permanently reject new work and asynchronously wait for all active
    /// operations and maintenance to release their guards.
    pub async fn begin_close(&self) {
        self.inner.closing.store(true, Ordering::Release);
        let guard = Arc::clone(&self.inner.gate).write_owned().await;
        drop(guard);
    }
}

/// A read guard held for the complete lifetime of one database operation.
pub struct OperationPermit {
    _guard: OwnedRwLockReadGuard<()>,
}

/// An exclusive write guard held for the complete maintenance operation.
// Constructed when the backup/restore maintenance service is integrated.
#[allow(dead_code)]
pub struct MaintenancePermit {
    _guard: OwnedRwLockWriteGuard<()>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::time::{Duration, timeout};

    #[test]
    fn maintenance_waits_for_active_operations_and_blocks_new_ones() {
        tokio::runtime::Builder::new_multi_thread()
            .enable_time()
            .build()
            .unwrap()
            .block_on(async {
                let gate = DatabaseLifecycle::new();
                let operation = gate.acquire_operation().await.unwrap();
                let maintenance_gate = gate.clone();

                let mut maintenance =
                    tokio::spawn(
                        async move { maintenance_gate.acquire_maintenance().await.unwrap() },
                    );

                assert!(
                    timeout(Duration::from_millis(40), &mut maintenance)
                        .await
                        .is_err()
                );
                drop(operation);

                let permit = timeout(Duration::from_secs(2), maintenance)
                    .await
                    .unwrap()
                    .unwrap();
                let operation_gate = gate.clone();
                let mut next_operation =
                    tokio::spawn(async move { operation_gate.acquire_operation().await });

                assert!(
                    timeout(Duration::from_millis(40), &mut next_operation)
                        .await
                        .is_err()
                );
                drop(permit);

                let next_permit = timeout(Duration::from_secs(2), next_operation)
                    .await
                    .unwrap()
                    .unwrap()
                    .unwrap();
                drop(next_permit);
            });
    }

    #[test]
    fn close_rejects_new_operations_and_waits_for_existing_permits() {
        tokio::runtime::Builder::new_multi_thread()
            .enable_time()
            .build()
            .unwrap()
            .block_on(async {
                let gate = DatabaseLifecycle::new();
                let operation = gate.acquire_operation().await.unwrap();
                let closing_gate = gate.clone();

                let mut closing = tokio::spawn(async move { closing_gate.begin_close().await });

                assert!(
                    timeout(Duration::from_millis(40), &mut closing)
                        .await
                        .is_err()
                );
                assert_eq!(
                    gate.acquire_operation().await.err(),
                    Some(LifecycleError::Closing)
                );
                assert_eq!(
                    gate.acquire_maintenance().await.err(),
                    Some(LifecycleError::Closing)
                );

                drop(operation);
                timeout(Duration::from_secs(2), closing)
                    .await
                    .unwrap()
                    .unwrap();
            });
    }

    #[test]
    fn maintenance_guard_releases_exclusive_access_on_drop() {
        tokio::runtime::Builder::new_multi_thread()
            .enable_time()
            .build()
            .unwrap()
            .block_on(async {
                let gate = DatabaseLifecycle::new();
                let maintenance = gate.acquire_maintenance().await.unwrap();
                let operation_gate = gate.clone();

                let mut operation =
                    tokio::spawn(async move { operation_gate.acquire_operation().await });
                assert!(
                    timeout(Duration::from_millis(40), &mut operation)
                        .await
                        .is_err()
                );

                drop(maintenance);
                let permit = timeout(Duration::from_secs(2), operation)
                    .await
                    .unwrap()
                    .unwrap()
                    .unwrap();
                drop(permit);
            });
    }

    #[test]
    fn concurrent_maintenance_requests_are_serialized() {
        tokio::runtime::Builder::new_multi_thread()
            .enable_time()
            .build()
            .unwrap()
            .block_on(async {
                let gate = DatabaseLifecycle::new();
                let first = gate.acquire_maintenance().await.unwrap();
                let second_gate = gate.clone();

                let mut second =
                    tokio::spawn(async move { second_gate.acquire_maintenance().await.unwrap() });
                assert!(
                    timeout(Duration::from_millis(40), &mut second)
                        .await
                        .is_err()
                );

                drop(first);
                let second_permit = timeout(Duration::from_secs(2), second)
                    .await
                    .unwrap()
                    .unwrap();

                let operation_gate = gate.clone();
                let mut operation =
                    tokio::spawn(async move { operation_gate.acquire_operation().await });
                assert!(
                    timeout(Duration::from_millis(40), &mut operation)
                        .await
                        .is_err()
                );

                drop(second_permit);
                let operation_permit = timeout(Duration::from_secs(2), operation)
                    .await
                    .unwrap()
                    .unwrap()
                    .unwrap();
                drop(operation_permit);
            });
    }
}
