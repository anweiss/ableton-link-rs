use std::{
    io,
    net::{IpAddr, Ipv4Addr},
};

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Ipv4Interface {
    pub addr: Ipv4Addr,
    pub index: u32,
    pub name: String,
}

pub(crate) fn scan_discovery_interfaces() -> io::Result<Vec<Ipv4Interface>> {
    Ok(super::esp_wifi::current_interface()?.into_iter().collect())
}

/// Lists the current registered ESP-IDF Wi-Fi station address.
pub async fn scan_network_interfaces() -> Vec<IpAddr> {
    scan_network_interfaces_blocking()
}

/// Blocking variant of [`scan_network_interfaces`].
pub fn scan_network_interfaces_blocking() -> Vec<IpAddr> {
    scan_discovery_interfaces()
        .unwrap_or_default()
        .into_iter()
        .map(|interface| IpAddr::V4(interface.addr))
        .collect()
}
