use std::io;
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::time::Duration;

pub trait Network: Send + Sync {
    fn places(&self, address: &str) -> io::Result<Vec<SocketAddr>>;

    fn connect(&self, place: &SocketAddr, most: Duration) -> io::Result<TcpStream>;
}

pub struct SystemNetwork;

impl Network for SystemNetwork {
    fn places(&self, address: &str) -> io::Result<Vec<SocketAddr>> {
        address.to_socket_addrs().map(Iterator::collect)
    }

    fn connect(&self, place: &SocketAddr, most: Duration) -> io::Result<TcpStream> {
        let stream = TcpStream::connect_timeout(place, most)?;
        stream.peer_addr().map(|_peer| stream)
    }
}
