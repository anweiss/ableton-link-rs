//! ESP-IDF discovery is scoped to an explicitly selected Wi-Fi station.

use std::{
    io,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex, Weak,
    },
};

use esp_idf_svc::{
    eventloop::{
        EspEvent, EspEventDeserializer, EspEventSource, EspSubscription, EspSystemEventLoop, System,
    },
    handle::RawHandle,
    netif::{EspNetif, IpEvent},
    sys::{self, EspError},
    wifi::WifiEvent,
};
use tokio::sync::Notify;

use super::network::Ipv4Interface;

static ACTIVE: Mutex<Weak<Station>> = Mutex::new(Weak::new());

#[derive(Default)]
struct Lifetime {
    retired: AtomicBool,
    changed: Notify,
}

impl Lifetime {
    fn retire(&self) {
        self.retired.store(true, Ordering::SeqCst);
        self.changed.notify_waiters();
    }

    fn is_current(&self) -> bool {
        !self.retired.load(Ordering::SeqCst)
    }
}

pub(crate) struct Station {
    pub(crate) interface: Ipv4Interface,
    lifetime: Arc<Lifetime>,
}

impl Station {
    pub(crate) fn is_current(&self) -> bool {
        self.lifetime.is_current()
    }
}

/// A registration for one IPv4 lifetime of the default ESP-IDF Wi-Fi station.
///
/// Attach after Wi-Fi has an IPv4 address, before creating `BasicLink`. Keep
/// this guard and the netif alive until all Link instances using it are dropped.
/// A disconnect or address change permanently retires the registration. Drop
/// Link and the guard, obtain an address again, then create a fresh registration.
pub struct WifiStation<'a> {
    station: Arc<Station>,
    _netif: &'a EspNetif,
    _wifi: EspSubscription<'static, System>,
    _ip: EspSubscription<'static, System>,
}

impl<'a> WifiStation<'a> {
    pub fn attach(netif: &'a EspNetif, events: &EspSystemEventLoop) -> io::Result<Self> {
        let mut active = ACTIVE
            .lock()
            .map_err(|_| io::Error::other("Wi-Fi station registration lock poisoned"))?;
        if active.upgrade().is_some() {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "drop the previous Wi-Fi station registration and Link instances first",
            ));
        }
        if netif.get_key().as_str() != "WIFI_STA_DEF" {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "discovery requires the default ESP-IDF Wi-Fi station",
            ));
        }

        let lifetime = Arc::new(Lifetime::default());
        let wifi_lifetime = lifetime.clone();
        let wifi = events
            .subscribe::<WifiEvent, _>(move |event| {
                if matches!(event, WifiEvent::StaDisconnected(_) | WifiEvent::StaStopped) {
                    wifi_lifetime.retire();
                }
            })
            .map_err(esp_error)?;
        let ip_lifetime = lifetime.clone();
        let handle = netif.handle() as usize;
        let ip_source = IpEvent::source();
        let ip = events
            .subscribe::<EspEvent, _>(move |event| {
                if Some(event.source) != ip_source {
                    return;
                }
                match event.event_id as u32 {
                    // esp-idf-svc 0.54 interprets the lost-IP payload address
                    // as the netif handle. The ESP-IDF event ID is station-specific.
                    sys::ip_event_t_IP_EVENT_STA_LOST_IP => ip_lifetime.retire(),
                    sys::ip_event_t_IP_EVENT_STA_GOT_IP => {
                        let event = IpEvent::deserialize(&event);
                        if event.is_for_handle(handle as *mut _)
                            && matches!(event, IpEvent::DhcpIpAssigned(assignment) if assignment.is_ip_changed())
                        {
                            ip_lifetime.retire();
                        }
                    }
                    _ => {}
                }
            })
            .map_err(esp_error)?;

        let addr = netif.get_ip_info().map_err(esp_error)?.ip;
        let index = netif.get_index();
        if !lifetime.is_current()
            || !netif.is_up().map_err(esp_error)?
            || !(1..=u32::from(u8::MAX)).contains(&index)
            || addr.is_unspecified()
            || addr.is_loopback()
            || addr.is_multicast()
            || addr.is_broadcast()
        {
            return Err(io::Error::new(
                io::ErrorKind::AddrNotAvailable,
                "Wi-Fi station has no current usable IPv4 address",
            ));
        }
        let station = Arc::new(Station {
            interface: Ipv4Interface {
                addr,
                index,
                name: netif.get_name().as_str().to_owned(),
            },
            lifetime,
        });
        *active = Arc::downgrade(&station);
        Ok(Self {
            station,
            _netif: netif,
            _wifi: wifi,
            _ip: ip,
        })
    }

    /// False once ESP-IDF reports that this station lifetime has ended.
    pub fn is_current(&self) -> bool {
        self.station.is_current()
    }
}

impl Drop for WifiStation<'_> {
    fn drop(&mut self) {
        self.station.lifetime.retire();
    }
}

fn esp_error(error: EspError) -> io::Error {
    io::Error::other(error.to_string())
}

pub(crate) fn active_station() -> io::Result<Arc<Station>> {
    ACTIVE
        .lock()
        .map_err(|_| io::Error::other("Wi-Fi station registration lock poisoned"))?
        .upgrade()
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotConnected,
                "attach a WifiStation before creating BasicLink",
            )
        })
}

pub(crate) fn current_interface() -> io::Result<Option<Ipv4Interface>> {
    let station = active_station()?;
    Ok(station.is_current().then(|| station.interface.clone()))
}

pub(crate) struct Topology(Arc<Station>);

impl Topology {
    pub(crate) fn new() -> io::Result<Self> {
        Ok(Self(active_station()?))
    }

    pub(crate) fn check(&self) -> io::Result<u64> {
        Ok(u64::from(!self.0.is_current()))
    }

    pub(crate) async fn changed(&self, epoch: u64) -> io::Result<()> {
        let notified = self.0.lifetime.changed.notified();
        tokio::pin!(notified);
        notified.as_mut().enable();
        if self.check()? == epoch {
            notified.await;
        }
        Ok(())
    }
}
