use std::io;
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;

pub const NO_LISTENER: &str = "127.0.0.1:1";

pub struct Guard {
    address: String,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Drop for Guard {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        TcpStream::connect(&self.address).ok();
        let Some(thread) = self.thread.take() else { return };
        thread.join().ok();
    }
}

pub struct Acceptor {
    pub address: String,
    pub guard: Guard,
}

impl Acceptor {
    pub fn start(handle: impl Fn(TcpStream) + Send + Sync + 'static) -> io::Result<Self> {
        Self::on(TcpListener::bind("127.0.0.1:0")?, handle)
    }

    pub fn on(listener: TcpListener, handle: impl Fn(TcpStream) + Send + Sync + 'static) -> io::Result<Self> {
        let address = listener.local_addr()?.to_string();
        let stop = Arc::new(AtomicBool::new(false));
        let halted = Arc::clone(&stop);
        let handle = Arc::new(handle);
        let thread = std::thread::spawn(move || accept(&listener, &halted, &handle));
        let guard = Guard { address: address.clone(), stop, thread: Some(thread) };
        Ok(Self { address, guard })
    }
}

fn accept<Handle>(listener: &TcpListener, halted: &AtomicBool, handle: &Arc<Handle>)
where
    Handle: Fn(TcpStream) + Send + Sync + 'static,
{
    for stream in listener.incoming().flatten() {
        if halted.load(Ordering::SeqCst) {
            return;
        }
        let handle = Arc::clone(handle);
        std::thread::spawn(move || handle(stream));
    }
}
