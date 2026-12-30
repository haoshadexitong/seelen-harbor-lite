//! Shared bounded FIFO event dispatcher for `event_manager!` macros.
//!
//! Upstream spawned 1 dedicated permanent OS thread per `event_manager!` (~25-30 idle threads).
//! This shared worker pool preserves exact per-manager strict FIFO sequential delivery
//! (each manager drains on at most one worker at a time, while independent managers execute
//! concurrently across the pool), cutting ~20-24 permanent OS threads safely.

use std::sync::LazyLock;

use crossbeam_channel::{Sender, unbounded};

const EVENT_DISPATCHER_WORKERS: usize = 6;

static DISPATCHER_TX: LazyLock<Sender<fn()>> = LazyLock::new(|| {
    let (tx, rx) = unbounded::<fn()>();
    for idx in 0..EVENT_DISPATCHER_WORKERS {
        let rx = rx.clone();
        std::thread::Builder::new()
            .name(format!("SLU - EventWorker-{idx}"))
            .spawn(move || {
                for drain_fn in rx {
                    drain_fn();
                }
            })
            .expect("failed to spawn SLU EventWorker thread");
    }
    tx
});

#[inline]
pub fn enqueue(drain_fn: fn()) {
    let _ = DISPATCHER_TX.send(drain_fn);
}

#[cfg(test)]
mod tests {
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };
    use std::time::{Duration, Instant};

    use parking_lot::Mutex;

    struct DummyManager;
    crate::event_manager!(DummyManager, usize);

    #[test]
    fn shared_dispatcher_preserves_strict_per_manager_fifo_order() {
        let received = Arc::new(Mutex::new(Vec::<usize>::new()));
        let seen = Arc::new(AtomicUsize::new(0));
        let sink = received.clone();
        let count = seen.clone();

        let sub = DummyManager::subscribe(move |val| {
            sink.lock().push(val);
            count.fetch_add(1, Ordering::Release);
        });

        let expected: Vec<usize> = (0..200).collect();
        for &n in &expected {
            DummyManager::send(n);
        }

        let deadline = Instant::now() + Duration::from_secs(3);
        while seen.load(Ordering::Acquire) < expected.len() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }

        DummyManager::unsubscribe(&sub);
        assert_eq!(*received.lock(), expected);
    }
}
