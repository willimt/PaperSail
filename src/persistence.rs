use crate::session::{ReadingProgress, Session, TabSession, same_path};
use crate::window_state::WindowState;
use std::path::PathBuf;
use std::sync::{
    Condvar, Mutex, OnceLock,
    atomic::{AtomicBool, AtomicU64, Ordering},
    mpsc,
};
use std::thread;
use std::time::Duration;

#[derive(Default)]
struct Pending {
    positions: Vec<(PathBuf, ReadingProgress)>,
    tabs: Option<TabSession>,
    window: Option<WindowState>,
    flushes: Vec<mpsc::SyncSender<()>>,
    session_epoch: u64,
}

#[derive(Default)]
struct PersistenceQueue {
    state: Mutex<Pending>,
    apply_lock: Mutex<()>,
    ready: Condvar,
    alive: AtomicBool,
    session_epoch: AtomicU64,
}

impl PersistenceQueue {
    fn start() -> &'static Self {
        static QUEUE: OnceLock<PersistenceQueue> = OnceLock::new();
        QUEUE.get_or_init(|| {
            let queue = Self {
                alive: AtomicBool::new(true),
                ..Self::default()
            };
            if thread::Builder::new()
                .name("state-persistence".into())
                .spawn(worker_loop)
                .is_err()
            {
                queue.alive.store(false, Ordering::Release);
            }
            queue
        })
    }

    fn take_batch(&self, pending: &mut Pending) -> Pending {
        let mut batch = std::mem::take(pending);
        batch.session_epoch = self.session_epoch.load(Ordering::Acquire);
        batch
    }

    fn save_position(&self, path: PathBuf, position: ReadingProgress) {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(entry) = guard
            .positions
            .iter_mut()
            .find(|(existing, _)| same_path(existing, &path))
        {
            entry.1 = position;
        } else {
            guard.positions.push((path, position));
        }
        self.ready.notify_one();
    }

    fn save_tabs(&self, tabs: TabSession) {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        guard.tabs = Some(tabs);
        self.ready.notify_one();
    }

    fn clear_pending_session(&self) {
        {
            let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
            guard.positions.clear();
            guard.tabs = None;
            self.session_epoch.fetch_add(1, Ordering::AcqRel);
        }
        let _apply_guard = self.apply_lock.lock().unwrap_or_else(|e| e.into_inner());
    }
}

struct AliveReset(&'static PersistenceQueue);

impl Drop for AliveReset {
    fn drop(&mut self) {
        self.0.alive.store(false, Ordering::Release);
        let mut guard = self.0.state.lock().unwrap_or_else(|e| e.into_inner());
        for done in guard.flushes.drain(..) {
            let _ = done.send(());
        }
        self.0.ready.notify_all();
    }
}

fn worker_loop() {
    let queue = PersistenceQueue::start();
    let _alive = AliveReset(queue);
    loop {
        let batch = {
            let mut guard = queue.state.lock().unwrap_or_else(|e| e.into_inner());
            while guard.positions.is_empty()
                && guard.tabs.is_none()
                && guard.window.is_none()
                && guard.flushes.is_empty()
            {
                guard = queue.ready.wait(guard).unwrap_or_else(|e| e.into_inner());
            }
            queue.take_batch(&mut guard)
        };
        apply_batch(queue, batch);
    }
}

fn apply_batch(queue: &PersistenceQueue, batch: Pending) {
    let _guard = queue.apply_lock.lock().unwrap_or_else(|e| e.into_inner());
    // Session::edit reads the latest state under the file lock. Use the same
    // guarded transaction for position-only and tab-only batches.
    if let Err(error) =
        Session::default().apply_updates(&batch.positions, batch.tabs.as_ref(), || {
            queue.session_epoch.load(Ordering::Acquire) == batch.session_epoch
        })
    {
        eprintln!("Could not save session state: {error}");
    }
    if let Some(window) = batch.window
        && let Err(error) = window.save()
    {
        eprintln!("Could not save window placement: {error}");
    }
    for done in batch.flushes {
        let _ = done.send(());
    }
}

pub(crate) fn save_position(path: PathBuf, position: ReadingProgress) {
    PersistenceQueue::start().save_position(path, position);
}

pub(crate) fn save_tabs(tabs: TabSession) {
    PersistenceQueue::start().save_tabs(tabs);
}

pub(crate) fn clear_pending_session() {
    PersistenceQueue::start().clear_pending_session();
}

pub(crate) fn save_window_state(state: WindowState) {
    let queue = PersistenceQueue::start();
    let mut guard = queue.state.lock().unwrap_or_else(|e| e.into_inner());
    guard.window = Some(state);
    queue.ready.notify_one();
}

pub(crate) fn flush_blocking() {
    let queue = PersistenceQueue::start();
    if !queue.alive.load(Ordering::Acquire) {
        // A failed worker startup must not silently lose the last session.
        let batch = {
            let mut guard = queue.state.lock().unwrap_or_else(|e| e.into_inner());
            queue.take_batch(&mut guard)
        };
        apply_batch(queue, batch);
        return;
    }
    let (tx, rx) = mpsc::sync_channel(1);
    {
        let mut guard = queue.state.lock().unwrap_or_else(|e| e.into_inner());
        guard.flushes.push(tx);
        queue.ready.notify_one();
    }
    while queue.alive.load(Ordering::Acquire) {
        match rx.recv_timeout(Duration::from_millis(50)) {
            Ok(()) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Exercise the production queue methods without starting the global
    // worker, racing other tests or publishing fixtures to the user's profile.
    #[test]
    fn coalesces_positions_and_tabs() {
        let queue = PersistenceQueue::default();
        let first = PathBuf::from("doc.pdf");
        let second = PathBuf::from("notes.pdf");
        let position = |page| ReadingProgress {
            position: crate::session::ReadingPosition {
                page,
                ..Default::default()
            },
            reference: None,
        };
        queue.save_position(first.clone(), position(1));
        queue.save_position(second.clone(), position(3));
        queue.save_position(first.clone(), position(5));
        for active in [0, 1] {
            queue.save_tabs(TabSession {
                paths: vec![first.clone(), second.clone()],
                active,
                ..Default::default()
            });
        }
        let mut pending = queue.state.lock().unwrap();
        let batch = queue.take_batch(&mut pending);
        assert_eq!(
            batch.positions,
            vec![(first, position(5)), (second, position(3))]
        );
        assert_eq!(batch.tabs.unwrap().active, 1);
        assert!(pending.positions.is_empty() && pending.tabs.is_none());
    }

    #[test]
    fn clearing_history_invalidates_taken_updates_and_keeps_flush_requests() {
        let queue = PersistenceQueue::default();
        let file = PathBuf::from("doc.pdf");
        queue.save_tabs(TabSession {
            paths: vec![file.clone()],
            ..Default::default()
        });
        let taken = queue.take_batch(&mut queue.state.lock().unwrap());
        assert_eq!(
            taken.session_epoch,
            queue.session_epoch.load(Ordering::Acquire)
        );
        queue.save_position(file, ReadingProgress::default());
        queue.save_tabs(TabSession::default());
        let (tx, rx) = mpsc::sync_channel(1);
        queue.state.lock().unwrap().flushes.push(tx);
        queue.clear_pending_session();
        let after = queue.take_batch(&mut queue.state.lock().unwrap());
        assert_ne!(taken.session_epoch, after.session_epoch);
        assert_eq!(
            after.session_epoch,
            queue.session_epoch.load(Ordering::Acquire)
        );
        assert!(after.positions.is_empty() && after.tabs.is_none());
        apply_batch(&queue, after);
        assert_eq!(rx.try_recv(), Ok(()));
    }
}
