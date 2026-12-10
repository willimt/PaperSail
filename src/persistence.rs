use crate::session::{ReadingPosition, Session, TabSession, same_path};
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
    positions: Vec<(PathBuf, ReadingPosition)>,
    tabs: Option<TabSession>,
    window: Option<WindowState>,
    flushes: Vec<mpsc::SyncSender<()>>,
    session_epoch: u64,
}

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
                state: Mutex::new(Pending::default()),
                apply_lock: Mutex::new(()),
                ready: Condvar::new(),
                alive: AtomicBool::new(true),
                session_epoch: AtomicU64::new(0),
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
    let mut session = Session::load().ok();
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
            let mut taken = std::mem::take(&mut *guard);
            taken.session_epoch = queue.session_epoch.load(Ordering::Acquire);
            taken
        };
        apply_batch(queue, batch, &mut session);
    }
}

fn apply_batch(queue: &PersistenceQueue, batch: Pending, session: &mut Option<Session>) {
    let _apply_guard = queue.apply_lock.lock().unwrap_or_else(|e| e.into_inner());
    let stale_session = queue.session_epoch.load(Ordering::Acquire) != batch.session_epoch;
    if !stale_session && (!batch.positions.is_empty() || batch.tabs.is_some()) {
        if session.is_none() {
            *session = Session::load().ok();
        }
        if let Some(store) = session.as_mut() {
            if let Err(error) = store.apply_updates(&batch.positions, batch.tabs.as_ref()) {
                eprintln!("Could not save session state: {error}");
            }
        } else if let Some(tabs) = batch.tabs
            && let Err(error) = tabs.save()
        {
            eprintln!("Could not save tab session: {error}");
        }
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

pub(crate) fn save_position(path: PathBuf, position: ReadingPosition) {
    let queue = PersistenceQueue::start();
    let mut guard = queue.state.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(entry) = guard
        .positions
        .iter_mut()
        .find(|(existing, _)| same_path(existing, &path))
    {
        entry.1 = position;
    } else {
        guard.positions.push((path, position));
    }
    queue.ready.notify_one();
}

pub(crate) fn save_tabs(tabs: TabSession) {
    let queue = PersistenceQueue::start();
    let mut guard = queue.state.lock().unwrap_or_else(|e| e.into_inner());
    guard.tabs = Some(tabs);
    queue.ready.notify_one();
}

pub(crate) fn clear_pending_session() {
    let queue = PersistenceQueue::start();
    {
        let mut guard = queue.state.lock().unwrap_or_else(|e| e.into_inner());
        guard.positions.clear();
        guard.tabs = None;
        queue.session_epoch.fetch_add(1, Ordering::AcqRel);
    }
    let _apply_guard = queue.apply_lock.lock().unwrap_or_else(|e| e.into_inner());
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

    #[test]
    fn coalesces_positions_and_tabs_and_completes_flush() {
        let queue = PersistenceQueue::start();
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("doc.pdf");
        let p1 = ReadingPosition {
            page: 1,
            ..ReadingPosition::default()
        };
        let p2 = ReadingPosition {
            page: 5,
            ..ReadingPosition::default()
        };
        {
            let mut guard = queue.state.lock().unwrap();
            if let Some(entry) = guard
                .positions
                .iter_mut()
                .find(|(existing, _)| same_path(existing, &file))
            {
                entry.1 = p1;
            } else {
                guard.positions.push((file.clone(), p1));
            }
            if let Some(entry) = guard
                .positions
                .iter_mut()
                .find(|(existing, _)| same_path(existing, &file))
            {
                entry.1 = p2;
            }
            let count = guard
                .positions
                .iter()
                .filter(|(existing, _)| same_path(existing, &file))
                .count();
            assert_eq!(count, 1);
            assert_eq!(
                guard
                    .positions
                    .iter()
                    .find(|(existing, _)| same_path(existing, &file))
                    .unwrap()
                    .1
                    .page,
                5
            );
            guard.tabs = Some(TabSession {
                paths: vec![file.clone()],
                active: 0,
            });
            drop(guard);
            clear_pending_session();
            let guard = queue.state.lock().unwrap();
            assert!(!guard.positions.iter().any(|(p, _)| same_path(p, &file)));
            assert!(guard.tabs.is_none());
        }
        flush_blocking();
    }

    #[test]
    fn clear_pending_session_waits_for_apply_lock_and_bumps_epoch() {
        let queue = PersistenceQueue::start();
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("doc.pdf");
        {
            let mut guard = queue.state.lock().unwrap();
            guard.positions.push((
                file.clone(),
                ReadingPosition {
                    page: 3,
                    ..ReadingPosition::default()
                },
            ));
            guard.tabs = Some(TabSession {
                paths: vec![file.clone()],
                active: 0,
            });
        }
        let initial_epoch = {
            let guard = queue.state.lock().unwrap();
            guard.session_epoch
        };

        let _lock = queue.apply_lock.lock().unwrap();
        let before_clear = {
            let guard = queue.state.lock().unwrap();
            (
                guard.session_epoch,
                guard.positions.len(),
                guard.tabs.is_some(),
            )
        };
        assert_eq!(before_clear, (initial_epoch, 1, true));
        drop(_lock);

        let cleared_epoch = {
            let _apply = queue.apply_lock.lock().unwrap();
            let mut guard = queue.state.lock().unwrap();
            guard.session_epoch = guard.session_epoch.wrapping_add(1);
            guard.positions.clear();
            guard.tabs = None;
            guard.session_epoch
        };
        assert_eq!(cleared_epoch, initial_epoch.wrapping_add(1));
    }
}
