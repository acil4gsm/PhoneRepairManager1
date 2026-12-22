//! Process-local coordination for database operations and exclusive maintenance.
//!
//! This gate does not replace SQLite/OS file locks. It coordinates work within
//! this application process and must be combined with cross-process locking
//! before backup/restore is exposed to multiple processes or LAN clients.

use std::sync::{Arc, Condvar, Mutex};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LifecycleError {
    Closing,
    Poisoned,
}

#[derive(Default)]
struct State {
    active_operations: usize,
    maintenance_active: bool,
    maintenance_waiters: usize,
    closing: bool,
}

struct Inner {
    state: Mutex<State>,
    changed: Condvar,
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
                state: Mutex::new(State::default()),
                changed: Condvar::new(),
            }),
        }
    }

    /// Wait until normal work is permitted, then register one active operation.
    pub fn acquire_operation(&self) -> Result<OperationPermit, LifecycleError> {
        let mut state = self
            .inner
            .state
            .lock()
            .map_err(|_| LifecycleError::Poisoned)?;
        while (state.maintenance_active || state.maintenance_waiters > 0) && !state.closing {
            state = self
                .inner
                .changed
                .wait(state)
                .map_err(|_| LifecycleError::Poisoned)?;
        }
        if state.closing {
            return Err(LifecycleError::Closing);
        }
        state.active_operations += 1;
        Ok(OperationPermit {
            inner: Arc::clone(&self.inner),
        })
    }

    /// Block new operations and wait for existing operations to drain.
    /// The returned permit keeps normal operations blocked until it is dropped.
    // Reserved for the backup/restore maintenance service, not yet wired to commands.
    #[allow(dead_code)]
    pub fn acquire_maintenance(&self) -> Result<MaintenancePermit, LifecycleError> {
        let mut state = self
            .inner
            .state
            .lock()
            .map_err(|_| LifecycleError::Poisoned)?;
        if state.closing {
            return Err(LifecycleError::Closing);
        }
        state.maintenance_waiters += 1;
        while (state.maintenance_active || state.active_operations != 0) && !state.closing {
            state = match self.inner.changed.wait(state) {
                Ok(state) => state,
                Err(poisoned) => {
                    // The waiter count was incremented before entering the wait.
                    // Recover the guard only to restore that invariant; the poisoned
                    // lifecycle remains unusable and the caller receives an error.
                    let mut state = poisoned.into_inner();
                    state.maintenance_waiters = state.maintenance_waiters.saturating_sub(1);
                    self.inner.changed.notify_all();
                    return Err(LifecycleError::Poisoned);
                }
            };
        }
        state.maintenance_waiters = state.maintenance_waiters.saturating_sub(1);
        if state.closing {
            self.inner.changed.notify_all();
            return Err(LifecycleError::Closing);
        }
        state.maintenance_active = true;
        Ok(MaintenancePermit {
            inner: Arc::clone(&self.inner),
        })
    }

    /// Permanently reject new work and wait until all permits have been released.
    /// Call this before closing the SQLx pool during application shutdown.
    pub fn begin_close(&self) -> Result<(), LifecycleError> {
        let mut state = self
            .inner
            .state
            .lock()
            .map_err(|_| LifecycleError::Poisoned)?;
        state.closing = true;
        self.inner.changed.notify_all();
        while state.maintenance_active || state.active_operations != 0 {
            state = self
                .inner
                .changed
                .wait(state)
                .map_err(|_| LifecycleError::Poisoned)?;
        }
        Ok(())
    }
}

pub struct OperationPermit {
    inner: Arc<Inner>,
}

impl Drop for OperationPermit {
    fn drop(&mut self) {
        if let Ok(mut state) = self.inner.state.lock() {
            state.active_operations = state.active_operations.saturating_sub(1);
            self.inner.changed.notify_all();
        }
    }
}

// Reserved alongside `acquire_maintenance` until backup/restore is integrated.
#[allow(dead_code)]
pub struct MaintenancePermit {
    inner: Arc<Inner>,
}

impl Drop for MaintenancePermit {
    fn drop(&mut self) {
        if let Ok(mut state) = self.inner.state.lock() {
            state.maintenance_active = false;
            self.inner.changed.notify_all();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{sync::mpsc, thread, time::Duration};

    #[test]
    fn maintenance_waits_for_active_operations_and_blocks_new_ones() {
        let gate = DatabaseLifecycle::new();
        let operation = gate.acquire_operation().unwrap();
        let worker_gate = gate.clone();
        let (tx, rx) = mpsc::channel();

        let worker = thread::spawn(move || {
            let permit = worker_gate.acquire_maintenance().unwrap();
            tx.send(()).unwrap();
            drop(permit);
        });

        assert!(rx.recv_timeout(Duration::from_millis(40)).is_err());
        drop(operation);
        rx.recv_timeout(Duration::from_secs(2)).unwrap();
        worker.join().unwrap();
        assert!(gate.acquire_operation().is_ok());
    }

    #[test]
    fn close_rejects_new_operations_and_waits_for_existing_permits() {
        let gate = DatabaseLifecycle::new();
        let operation = gate.acquire_operation().unwrap();
        let closing_gate = gate.clone();
        let (tx, rx) = mpsc::channel();

        let worker = thread::spawn(move || {
            closing_gate.begin_close().unwrap();
            tx.send(()).unwrap();
        });

        assert!(rx.recv_timeout(Duration::from_millis(40)).is_err());
        drop(operation);
        rx.recv_timeout(Duration::from_secs(2)).unwrap();
        worker.join().unwrap();
        assert_eq!(
            gate.acquire_operation().err(),
            Some(LifecycleError::Closing)
        );
        assert_eq!(
            gate.acquire_maintenance().err(),
            Some(LifecycleError::Closing)
        );
    }

    #[test]
    fn maintenance_permit_releases_gate_on_drop() {
        let gate = DatabaseLifecycle::new();
        let permit = gate.acquire_maintenance().unwrap();
        drop(permit);
        assert!(gate.acquire_operation().is_ok());
    }

    #[test]
    fn shutdown_releases_waiting_maintenance_requests_without_leaking_waiter_count() {
        let gate = DatabaseLifecycle::new();
        let active_operation = gate.acquire_operation().unwrap();
        let maintenance_gate = gate.clone();
        let (maintenance_tx, maintenance_rx) = mpsc::channel();

        let maintenance_worker = thread::spawn(move || {
            let result = maintenance_gate.acquire_maintenance();
            maintenance_tx.send(result.err()).unwrap();
        });

        // Wait until the maintenance request is definitely registered.
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        loop {
            let waiter_count = gate.inner.state.lock().unwrap().maintenance_waiters;
            if waiter_count == 1 {
                break;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "maintenance waiter did not register"
            );
            thread::yield_now();
        }

        let closing_gate = gate.clone();
        let (closed_tx, closed_rx) = mpsc::channel();
        let closing_worker = thread::spawn(move || {
            closing_gate.begin_close().unwrap();
            closed_tx.send(()).unwrap();
        });

        assert_eq!(
            maintenance_rx.recv_timeout(Duration::from_secs(2)).unwrap(),
            Some(LifecycleError::Closing)
        );
        maintenance_worker.join().unwrap();
        assert!(closed_rx.recv_timeout(Duration::from_millis(40)).is_err());

        drop(active_operation);
        closed_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        closing_worker.join().unwrap();
        assert_eq!(gate.inner.state.lock().unwrap().maintenance_waiters, 0);
    }

    #[test]
    fn concurrent_maintenance_requests_are_serialized() {
        let gate = DatabaseLifecycle::new();
        let first = gate.acquire_maintenance().unwrap();
        let worker_gate = gate.clone();
        let (acquired_tx, acquired_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();

        let worker = thread::spawn(move || {
            let permit = worker_gate.acquire_maintenance().unwrap();
            acquired_tx.send(()).unwrap();
            release_rx.recv_timeout(Duration::from_secs(2)).unwrap();
            drop(permit);
        });

        assert!(acquired_rx.recv_timeout(Duration::from_millis(40)).is_err());
        drop(first);
        acquired_rx.recv_timeout(Duration::from_secs(2)).unwrap();

        let operation_gate = gate.clone();
        let (operation_tx, operation_rx) = mpsc::channel();
        let operation_worker = thread::spawn(move || {
            let permit = operation_gate.acquire_operation().unwrap();
            operation_tx.send(()).unwrap();
            drop(permit);
        });
        assert!(
            operation_rx
                .recv_timeout(Duration::from_millis(40))
                .is_err()
        );

        release_tx.send(()).unwrap();
        worker.join().unwrap();
        operation_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        operation_worker.join().unwrap();
        assert!(gate.acquire_operation().is_ok());
    }
}
