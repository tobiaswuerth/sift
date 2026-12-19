use std::future::Future;
use std::io;
use std::net::TcpStream;
use std::pin::Pin;

pub type Arriving<'a> = Pin<Box<dyn Future<Output = io::Result<TcpStream>> + Send + 'a>>;

pub type Opening = Box<dyn FnOnce() -> io::Result<Box<dyn Arrivals>> + Send>;

pub trait Arrivals: Send + Sync + 'static {
    fn arrive(&self) -> Arriving<'_>;
}
