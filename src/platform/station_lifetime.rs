use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Weak,
};

use tokio::sync::Notify;

#[derive(Default)]
pub(super) struct StationLifetime {
    retired: AtomicBool,
    changed: Notify,
}

impl StationLifetime {
    pub(super) fn retire(&self) {
        if !self.retired.swap(true, Ordering::AcqRel) {
            self.changed.notify_waiters();
        }
    }

    pub(super) fn is_current(&self) -> bool {
        !self.retired.load(Ordering::Acquire)
    }

    pub(super) fn generation(&self) -> u64 {
        u64::from(!self.is_current())
    }

    pub(super) async fn changed(&self, generation: u64) {
        let notified = self.changed.notified();
        tokio::pin!(notified);
        notified.as_mut().enable();
        if self.generation() == generation {
            notified.await;
        }
    }
}

pub(super) struct StationWatch {
    netif: usize,
    lifetime: Weak<StationLifetime>,
}

impl StationWatch {
    pub(super) fn new(netif: usize, lifetime: &Arc<StationLifetime>) -> Self {
        Self {
            netif,
            lifetime: Arc::downgrade(lifetime),
        }
    }

    pub(super) fn lifetime_for(&self, netif: usize) -> Option<Arc<StationLifetime>> {
        if netif == self.netif {
            self.lifetime.upgrade()
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        future::{poll_fn, Future},
        task::Poll,
        time::Duration,
    };

    #[tokio::test]
    async fn address_change_retires_only_the_watched_netif_and_wakes_its_lease() {
        let lifetime = Arc::new(StationLifetime::default());
        let watch = StationWatch::new(7, &lifetime);
        let generation = lifetime.generation();
        let mut lease = Box::pin(lifetime.changed(generation));
        assert!(poll_fn(|cx| Poll::Ready(lease.as_mut().poll(cx).is_pending())).await);

        assert!(watch.lifetime_for(8).is_none());
        assert_eq!(lifetime.generation(), generation);

        watch.lifetime_for(7).unwrap().retire();
        tokio::time::timeout(Duration::from_secs(1), lease)
            .await
            .expect("address change wakes an existing lease");
        assert_ne!(lifetime.generation(), generation);
    }

    #[tokio::test]
    async fn reconnect_on_the_same_netif_cannot_revive_a_disconnected_lease() {
        let disconnected = Arc::new(StationLifetime::default());
        let generation = disconnected.generation();
        disconnected.retire();

        let reconnected = Arc::new(StationLifetime::default());
        let watch = StationWatch::new(7, &reconnected);
        assert!(watch.lifetime_for(7).unwrap().is_current());
        assert!(reconnected.is_current());
        assert!(!disconnected.is_current());
        tokio::time::timeout(Duration::from_secs(1), disconnected.changed(generation))
            .await
            .expect("retirement is visible even if the lease starts waiting later");
    }
}
