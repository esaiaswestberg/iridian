use std::{
    io,
    net::{Ipv4Addr, SocketAddrV4, UdpSocket},
};

use socket2::{Domain, Protocol, Socket, Type};

/// Opens a UDP socket on all interfaces, sharing the port with other programs that allow it.
pub fn open(port: u16) -> io::Result<UdpSocket> {
    open_at(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, port))
}

/// Likewise, on the interface that has an address.
pub fn open_at(address: SocketAddrV4) -> io::Result<UdpSocket> {
    let socket = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
    socket.set_reuse_address(true)?;
    socket.set_reuse_port(true)?;
    socket.set_broadcast(true)?;
    socket.bind(&address.into())?;
    Ok(socket.into())
}
