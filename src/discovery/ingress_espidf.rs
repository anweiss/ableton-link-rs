use std::{
    io,
    mem::MaybeUninit,
    net::{IpAddr, SocketAddr, SocketAddrV4},
    ops::Deref,
    os::fd::AsRawFd,
    sync::Arc,
};

use esp_idf_svc::sys;
use socket2::{Domain, SockRef, Socket, Type};
use tokio::net::UdpSocket;

use crate::platform::{
    esp_wifi::{active_station, current_interface, Station},
    network::Ipv4Interface,
};

use super::{MULTICAST_ADDR, MULTICAST_IP_ANY};

pub(super) fn set_membership(
    socket: &UdpSocket,
    interface: &Ipv4Interface,
    join: bool,
) -> io::Result<()> {
    if join {
        socket.join_multicast_v4(MULTICAST_ADDR, interface.addr)
    } else {
        socket.leave_multicast_v4(MULTICAST_ADDR, interface.addr)
    }
}

pub(super) struct PacketInfo {
    pub if_index: u64,
    pub addr_src: SocketAddr,
    pub addr_dst: IpAddr,
}

pub(super) struct PacketSocket {
    pub socket: Arc<UdpSocket>,
    index: u32,
    local: SocketAddrV4,
}

impl Deref for PacketSocket {
    type Target = UdpSocket;

    fn deref(&self) -> &Self::Target {
        &self.socket
    }
}

impl PacketSocket {
    pub fn new(mut addr: SocketAddrV4, index: Option<u32>) -> io::Result<Self> {
        let station = current_interface()?
            .filter(|station| index.is_none_or(|index| index == station.index))
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotConnected, "Wi-Fi station retired"))?;
        let socket = Socket::new(Domain::IPV4, Type::DGRAM, None)?;
        if addr == MULTICAST_IP_ANY {
            // A group-bound listener cannot take other groups or unicast
            // datagrams for the discovery port and label them as Link multicast.
            addr.set_ip(MULTICAST_ADDR);
            socket.set_reuse_address(true)?;
        } else if addr.ip() != &station.addr {
            return Err(io::Error::new(
                io::ErrorKind::AddrNotAvailable,
                "bind discovery on the registered station address",
            ));
        } else {
            socket.set_multicast_if_v4(&station.addr)?;
        }
        bind_device(&socket, &station.name)?;
        socket.set_nonblocking(true)?;
        socket.bind(&addr.into())?;
        let udp = UdpSocket::from_std(socket.into())?;
        Ok(Self {
            socket: Arc::new(udp),
            index: station.index,
            local: addr,
        })
    }

    pub fn try_recv(&self, buf: &mut [u8]) -> io::Result<(usize, PacketInfo)> {
        let (size, addr_src) = self.socket.try_recv_from(buf)?;
        Ok((
            size,
            PacketInfo {
                if_index: u64::from(self.index),
                addr_src,
                addr_dst: IpAddr::V4(*self.local.ip()),
            },
        ))
    }
}

pub(super) fn scope_measurement_socket(socket: &UdpSocket) -> io::Result<Arc<Station>> {
    let station = active_station()?;
    if !matches!(socket.local_addr()?, SocketAddr::V4(addr)
        if addr.ip().is_unspecified() || addr.ip() == &station.interface.addr)
    {
        return Err(io::Error::new(
            io::ErrorKind::AddrNotAvailable,
            "measurement socket must use the registered station or IPv4 wildcard",
        ));
    }

    let socket = SockRef::from(socket);
    bind_device(&socket, &station.interface.name)?;
    // The socket may have queued datagrams before its device was set.
    // Drain through the descriptor, not Tokio's cached readiness.
    let mut discarded = [MaybeUninit::uninit(); 1];
    for _ in 0..256 {
        match socket.recv_from(&mut discarded) {
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => return Ok(station),
            Err(error) => return Err(error),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::WouldBlock,
        "measurement socket receive queue did not drain",
    ))
}

pub(super) fn send_byebye(message: &[u8], destination: SocketAddrV4) -> io::Result<()> {
    let station = active_station()?;
    if !station.is_current() {
        return Ok(());
    }

    let socket = Socket::new(Domain::IPV4, Type::DGRAM, None)?;
    bind_device(&socket, &station.interface.name)?;
    socket.set_multicast_ttl_v4(2)?;
    socket.set_nonblocking(true)?;
    socket.bind(&SocketAddrV4::new(station.interface.addr, 0).into())?;
    match station.send_if_current(|| socket.send_to(message, &destination.into())) {
        Ok(_) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotConnected => Ok(()),
        Err(error) => Err(error),
    }
}

// ESP-IDF's lwIP takes a native ifreq here, not the Linux interface-name
// buffer. socket2's safe device bind does not support ESP-IDF, and neither
// esp-idf-svc nor std exposes a socket-to-netif binding.
#[allow(unsafe_code)]
fn bind_device(socket: &Socket, name: &str) -> io::Result<()> {
    let mut request = sys::ifreq {
        ifr_name: [0; sys::IFNAMSIZ as usize],
    };
    if name.is_empty() || name.len() >= request.ifr_name.len() || name.contains('\0') {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "invalid lwIP interface name",
        ));
    }
    for (out, byte) in request.ifr_name.iter_mut().zip(name.bytes()) {
        *out = byte as _;
    }
    // SAFETY: the live UDP descriptor and initialized SDK-native option are
    // borrowed only for this synchronous setsockopt call.
    let result = unsafe {
        sys::lwip_setsockopt(
            socket.as_raw_fd(),
            sys::SOL_SOCKET as _,
            sys::SO_BINDTODEVICE as _,
            std::ptr::from_ref(&request).cast(),
            std::mem::size_of_val(&request) as _,
        )
    };
    if result == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}
