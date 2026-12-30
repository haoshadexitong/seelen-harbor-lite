//! `event_manager!`: a per-type event channel with copy-on-write subscribers,
//! backed by Harbor Lite's shared bounded FIFO worker pool (`utils::event_dispatcher`).

#[macro_export]
macro_rules! event_manager {
    ($name:ident, $event:ty) => {
        static CHANNEL: std::sync::LazyLock<(
            crossbeam_channel::Sender<$event>,
            crossbeam_channel::Receiver<$event>,
        )> = std::sync::LazyLock::new(crossbeam_channel::unbounded);

        /// Copy-on-write list: the dispatcher takes a snapshot and runs the callbacks
        /// without holding any lock, so a callback blocking (e.g. waiting on a LazyLock
        /// being initialized) never prevents others from (un)subscribing.
        static SUBSCRIBERS: std::sync::LazyLock<
            arc_swap::ArcSwap<
                Vec<(
                    String,
                    std::sync::Arc<dyn Fn($event) + Sync + Send + 'static>,
                    u32,
                )>,
            >,
        > = std::sync::LazyLock::new(|| arc_swap::ArcSwap::from_pointee(Vec::new()));

        /// Ensures at most one shared worker drains `CHANNEL` at a time (strict per-manager FIFO).
        static DRAIN_SCHEDULED: std::sync::atomic::AtomicBool =
            std::sync::atomic::AtomicBool::new(false);

        #[allow(dead_code)]
        impl $name {
            fn _drain_channel() {
                let rx = &CHANNEL.1;
                loop {
                    while let Ok(event) = rx.try_recv() {
                        let subscribers = SUBSCRIBERS.load_full();
                        for (_id, callback, _) in subscribers.iter() {
                            callback(event.clone());
                        }
                    }
                    DRAIN_SCHEDULED.store(false, std::sync::atomic::Ordering::Release);
                    // Re-check after releasing the flag so a concurrent `send()` can never be lost.
                    if rx.is_empty()
                        || DRAIN_SCHEDULED
                            .compare_exchange(
                                false,
                                true,
                                std::sync::atomic::Ordering::AcqRel,
                                std::sync::atomic::Ordering::Acquire,
                            )
                            .is_err()
                    {
                        break;
                    }
                }
            }

            fn _schedule_drain() {
                if DRAIN_SCHEDULED
                    .compare_exchange(
                        false,
                        true,
                        std::sync::atomic::Ordering::AcqRel,
                        std::sync::atomic::Ordering::Acquire,
                    )
                    .is_ok()
                {
                    crate::utils::event_dispatcher::enqueue(Self::_drain_channel);
                }
            }

            pub fn send(event: $event) {
                if let Err(e) = CHANNEL.0.send(event) {
                    log::error!("Failed to send event: {e}");
                    return;
                }
                Self::_schedule_drain();
            }

            pub fn subscribe<F>(callback: F) -> String
            where
                F: Fn($event) + Sync + Send + 'static,
            {
                let id = uuid::Uuid::new_v4().to_string();
                let callback: std::sync::Arc<dyn Fn($event) + Sync + Send + 'static> =
                    std::sync::Arc::new(callback);
                SUBSCRIBERS.rcu(|subscribers| {
                    let mut subscribers = Vec::clone(subscribers);
                    subscribers.push((id.clone(), callback.clone(), 0));
                    subscribers
                });
                id
            }

            pub fn set_event_handler_priority(id: &str, priority: u32) {
                SUBSCRIBERS.rcu(|subscribers| {
                    let mut subscribers = Vec::clone(subscribers);
                    if let Some(s) = subscribers.iter_mut().find(|s| s.0 == id) {
                        s.2 = priority;
                    }
                    // Higher priority subscribers will be called first
                    subscribers.sort_by(|a, b| b.2.cmp(&a.2));
                    subscribers
                });
            }

            pub fn unsubscribe(id: &str) {
                SUBSCRIBERS.rcu(|subscribers| {
                    let mut subscribers = Vec::clone(subscribers);
                    subscribers.retain(|(i, _, _)| i != id);
                    subscribers
                });
            }
        }
    };
}
