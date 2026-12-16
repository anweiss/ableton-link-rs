use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc, Weak,
};

use tokio::sync::Notify;

const CLOSED: usize = 1 << (usize::BITS - 1);

#[derive(Default)]
pub(super) struct StationLifetime {
    sends: AtomicUsize,
    changed: Notify,
}

impl StationLifetime {
    pub(super) fn retire(&self) {
        if self.sends.fetch_or(CLOSED, Ordering::AcqRel) & CLOSED == 0 {
            self.changed.notify_waiters();
        }
    }

    pub(super) fn is_current(&self) -> bool {
        self.sends.load(Ordering::Acquire) & CLOSED == 0
    }

    pub(super) fn with_send<T>(&self, send: impl FnOnce() -> T) -> Option<T> {
        // The close bit and active send count share one admission state. The
        // TCP/IP callback closes admission without waiting for a socket call.
        let mut state = self.sends.load(Ordering::Acquire);
        loop {
            if state >= CLOSED - 1 {
                return None;
            }
            match self.sends.compare_exchange_weak(
                state,
                state + 1,
                Ordering::AcqRel,
                Ordering::Acquire,
            ) {
                Ok(_) => break,
                Err(current) => state = current,
            }
        }
        let _admitted = SendAdmission(&self.sends);
        Some(send())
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

struct SendAdmission<'a>(&'a AtomicUsize);

impl Drop for SendAdmission<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Release);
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

    #[test]
    fn retirement_rejects_new_sends_without_waiting_for_an_admitted_send() {
        let lifetime = Arc::new(StationLifetime::default());
        let lease = Arc::downgrade(&lifetime);
        let sender = lifetime.clone();
        let (entered, entered_rx) = std::sync::mpsc::channel();
        let (finish, finish_rx) = std::sync::mpsc::channel();
        let send = std::thread::spawn(move || {
            sender.with_send(|| {
                entered.send(()).unwrap();
                finish_rx.recv_timeout(Duration::from_secs(2)).unwrap();
                1
            })
        });
        entered_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        lifetime.retire();
        assert!(lifetime
            .with_send(|| panic!("send admitted after retirement"))
            .is_none());
        drop(lifetime);
        assert!(
            lease.upgrade().is_some(),
            "send still retains the old registration"
        );
        finish.send(()).unwrap();
        assert_eq!(send.join().unwrap(), Some(1));
        assert!(lease.upgrade().is_none());
    }
}
