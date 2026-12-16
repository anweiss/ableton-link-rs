//! ESP-IDF discovery is scoped to an explicitly selected Wi-Fi station.

use std::{
    io,
    sync::{Arc, Mutex, Weak},
};

use super::{network::Ipv4Interface, station_lifetime::StationLifetime};
use esp_idf_svc::{
    eventloop::{
        EspEvent, EspEventDeserializer, EspEventSource, EspSubscription, EspSystemEventLoop, System,
    },
    handle::RawHandle,
    netif::{EspNetif, IpEvent},
    sys::{self, EspError},
    wifi::WifiEvent,
};

static ACTIVE: Mutex<Weak<Station>> = Mutex::new(Weak::new());

pub(crate) struct Station {
    pub(crate) interface: Ipv4Interface,
    lifetime: Arc<StationLifetime>,
}

impl Station {
    pub(crate) fn is_current(&self) -> bool {
        self.lifetime.is_current()
    }

    pub(crate) async fn retired(&self) {
        self.lifetime.changed(0).await;
    }

    pub(crate) fn send_if_current<T>(&self, send: impl FnOnce() -> io::Result<T>) -> io::Result<T> {
        // Keep this Station borrowed through the syscall. ACTIVE cannot
        // accept a replacement while a sender still owns the old Station.
        self.lifetime.with_send(send).unwrap_or_else(|| {
            Err(io::Error::new(
                io::ErrorKind::NotConnected,
                "Wi-Fi station retired",
            ))
        })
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

        let lifetime = Arc::new(StationLifetime::default());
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

        live_netif::watch(netif, &lifetime)?;
        let addr = netif.get_ip_info().map_err(esp_error)?.ip;
        let index = netif.get_index();
        if !netif.is_up().map_err(esp_error)?
            || !(1..=u32::from(u8::MAX)).contains(&index)
            || addr.is_unspecified()
            || addr.is_loopback()
            || addr.is_multicast()
            || addr.is_broadcast()
            || !lifetime.is_current()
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
        Ok(self.0.lifetime.generation())
    }

    pub(crate) async fn changed(&self, epoch: u64) -> io::Result<()> {
        self.0.lifetime.changed(epoch).await;
        Ok(())
    }

    pub(crate) fn send_if_current<T>(&self, send: impl FnOnce() -> io::Result<T>) -> io::Result<T> {
        self.0.send_if_current(send)
    }
}

// esp-idf-svc exposes only ESP events, and the lost-IP event is timer-delayed.
// The SDK's lwIP callback observes address removal even if DHCP restores the
// same address before that timer fires.
#[allow(unsafe_code)]
mod live_netif {
    use super::{sys, Arc, EspNetif, Mutex, RawHandle, StationLifetime};
    use crate::platform::station_lifetime::StationWatch;
    use std::{ffi::c_void, io, ptr, sync::OnceLock};

    static INSTALL: OnceLock<()> = OnceLock::new();
    static WATCH: Mutex<Option<StationWatch>> = Mutex::new(None);
    static mut CALLBACK: sys::netif_ext_callback_t = sys::netif_ext_callback_t {
        callback_fn: None,
        next: ptr::null_mut(),
    };

    pub(super) fn watch(netif: &EspNetif, lifetime: &Arc<StationLifetime>) -> io::Result<()> {
        // All registrations are serialized by ACTIVE in WifiStation::attach.
        if INSTALL.get().is_none() {
            // SAFETY: the synchronous SDK call installs a process-lifetime
            // node in the lwIP callback list on the TCP/IP thread.
            let result = unsafe { sys::esp_netif_tcpip_exec(Some(install), ptr::null_mut()) };
            if let Some(error) = sys::EspError::from(result) {
                return Err(super::esp_error(error));
            }
            let _ = INSTALL.set(());
        }
        // SAFETY: netif is borrowed for this call. Store the returned pointer
        // only as an identity; neither WATCH nor the callback dereferences it.
        let handle = unsafe { sys::esp_netif_get_netif_impl(netif.handle()) };
        if handle.is_null() {
            return Err(io::Error::new(
                io::ErrorKind::AddrNotAvailable,
                "Wi-Fi station has no lwIP interface",
            ));
        }
        *WATCH.lock().unwrap_or_else(|error| error.into_inner()) =
            Some(StationWatch::new(handle as usize, lifetime));
        Ok(())
    }

    unsafe extern "C" fn install(_: *mut c_void) -> sys::esp_err_t {
        // SAFETY: only called once, from the SDK TCP/IP context. lwIP owns
        // the static list node from here on.
        unsafe { sys::netif_add_ext_callback(&raw mut CALLBACK, Some(netif_changed)) };
        sys::ESP_OK
    }

    extern "C" fn netif_changed(
        netif: *mut sys::netif,
        reason: sys::netif_nsc_reason_t,
        _: *const sys::netif_ext_callback_args_t,
    ) {
        const RETIRE: u32 = sys::LWIP_NSC_IPV4_ADDRESS_CHANGED
            | sys::LWIP_NSC_NETIF_REMOVED
            | sys::LWIP_NSC_STATUS_CHANGED;
        if u32::from(reason) & RETIRE != 0 {
            let lifetime = WATCH
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .as_ref()
                .and_then(|watch| watch.lifetime_for(netif as usize));
            if let Some(lifetime) = lifetime {
                lifetime.retire();
            }
        }
    }
}
