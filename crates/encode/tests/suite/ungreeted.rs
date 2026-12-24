use std::io::{self, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::time::Duration;

use sift_encode::WorkerPatience;
use sift_encode::worker::RemoteWorker;
use sift_reach::dial::Dialer;
use sift_reach::network::{Network, SystemNetwork};
use sift_testkit::clock::{Still, Ticking};
use sift_testkit::vouched::trusted;

use crate::{PATIENCE, TOKEN, Tested, opened, patient};

struct Refusing;

impl Network for Refusing {
    fn places(&self, address: &str) -> io::Result<Vec<SocketAddr>> {
        SystemNetwork.places(address)
    }

    fn connect(&self, _place: &SocketAddr, _most: Duration) -> io::Result<TcpStream> {
        Err(io::ErrorKind::ConnectionRefused.into())
    }
}

#[test]
fn an_address_without_a_port_or_to_a_closed_port_names_the_address() -> Tested {
    let (_folder, package) = opened(None)?;
    for address in ["127.0.0.1", "no port here", "127.0.0.1:7420"] {
        let dialer = Dialer::new(Arc::new(Refusing), Arc::new(Still::default()));
        let remote = RemoteWorker::through(dialer, address, TOKEN);
        let said = remote.joined(&package, &trusted()?, &patient()).err().ok_or("an error")?.to_string();
        assert!(said.starts_with(&format!("the model worker {address} could not be reached: ")), "{said}");
    }
    Ok(())
}

#[test]
fn a_worker_that_speaks_no_tls_or_says_nothing_is_told_with_its_address_and_what_to_do() -> Tested {
    let (_folder, package) = opened(None)?;
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let address = listener.local_addr()?.to_string();
    let remote = RemoteWorker::new(&address, TOKEN);
    let accepting = listener.try_clone()?;
    let plain = std::thread::spawn(move || -> io::Result<TcpStream> {
        let (mut stream, _peer) = accepting.accept()?;
        stream.write_all(b"HTTP/1.1 400 Bad Request\r\n\r\n")?;
        Ok(stream)
    });
    let spoken = remote.joined(&package, &trusted()?, &patient()).err().ok_or("an error")?.to_string();
    let ungreeted = format!("the model worker {address} was not greeted over TLS: ");
    let plainly = "it does not speak TLS: its operator gives a sift door a certificate and a key with `sift door`, and \
                   starts a model worker of this version with `--certificate` and `--key`";
    assert_eq!(spoken, format!("{ungreeted}{plainly}"));
    drop(plain.join().map_err(|_broke| "the plain worker broke off")??);
    let ticking = Ticking::default();
    ticking.tick(Duration::from_millis(4_950));
    let hurried = WorkerPatience { clock: Arc::new(ticking), most: PATIENCE };
    let hushed = remote.joined(&package, &trusted()?, &hurried).err().ok_or("an error")?.to_string();
    assert_eq!(hushed, format!("{ungreeted}it did not finish the TLS greeting in time: try again"));
    Ok(())
}
