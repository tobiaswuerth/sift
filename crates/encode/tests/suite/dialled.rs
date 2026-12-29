use std::io::{self, ErrorKind, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::time::Duration;

use sift_core::time::Clock;
use sift_encode::WorkerFault;
use sift_encode::dial::{AgentAt, dialled};
use sift_reach::dial::Dialer;
use sift_reach::network::{Network, SystemNetwork};
use sift_testkit::clock::{Still, Ticking};
use sift_testkit::vouched::{received, trusted};

use crate::rig::Tested;

const A_WHILE: Duration = Duration::from_secs(8);

struct Refusing(ErrorKind);

impl Network for Refusing {
    fn places(&self, address: &str) -> io::Result<Vec<SocketAddr>> {
        SystemNetwork.places(address)
    }

    fn connect(&self, _place: &SocketAddr, _most: Duration) -> io::Result<TcpStream> {
        Err(self.0.into())
    }
}

fn still() -> Arc<dyn Clock> {
    Arc::new(Still::default())
}

fn refused_by(address: &str, kind: ErrorKind) -> Result<WorkerFault, Box<dyn std::error::Error>> {
    refused_at(&AgentAt { address: address.to_owned(), trusted: None }, kind)
}

fn refused_at(at: &AgentAt, kind: ErrorKind) -> Result<WorkerFault, Box<dyn std::error::Error>> {
    let dialer = Dialer::new(Arc::new(Refusing(kind)), still());
    Ok(dialled(&dialer, at, &still()).err().ok_or("a fault")?)
}

#[test]
fn only_an_address_where_nobody_answers_is_an_agent_that_was_not_reached() -> Tested {
    let address = "127.0.0.1:7420";
    let said = |kind: ErrorKind| {
        format!("the agent {address} that runs the models could not be reached: {}", io::Error::from(kind))
    };
    for kind in
        [ErrorKind::ConnectionRefused, ErrorKind::TimedOut, ErrorKind::HostUnreachable, ErrorKind::NetworkUnreachable]
    {
        assert_eq!(refused_by(address, kind)?, WorkerFault::Unreachable(said(kind)));
    }
    let denied = ErrorKind::PermissionDenied;
    assert_eq!(refused_by(address, denied)?, WorkerFault::Ended(said(denied)));
    Ok(())
}

#[test]
fn an_agent_of_another_machine_that_is_not_reached_is_told_by_the_cause_alone() -> Tested {
    let at = AgentAt { address: "127.0.0.1:7420".to_owned(), trusted: Some(trusted()?) };
    let kind = ErrorKind::ConnectionRefused;
    assert_eq!(refused_at(&at, kind)?, WorkerFault::Unreachable(io::Error::from(kind).to_string()));
    Ok(())
}

#[test]
fn an_address_without_a_port_names_the_address() -> Tested {
    for address in ["127.0.0.1", "no port here"] {
        let fault = refused_by(address, ErrorKind::ConnectionRefused)?;
        let begins = format!("the agent {address} that runs the models could not be reached: ");
        assert!(matches!(&fault, WorkerFault::Ended(said) if said.starts_with(&begins)), "{fault:?}");
    }
    Ok(())
}

fn listened() -> io::Result<(TcpListener, String)> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let address = listener.local_addr()?.to_string();
    Ok((listener, address))
}

#[test]
fn a_plain_agent_is_written_to_and_read_and_hung_up_on() -> Tested {
    let (listener, address) = listened()?;
    let agent = std::thread::spawn(move || -> io::Result<Vec<u8>> {
        let (mut stream, _peer) = listener.accept()?;
        stream.write_all(b"down")?;
        let mut heard = Vec::new();
        stream.read_to_end(&mut heard)?;
        Ok(heard)
    });
    let at = AgentAt { address, trusted: None };
    let mut wires = dialled(&Dialer::default(), &at, &still())?;
    let mut said = [0; 4];
    wires.from.read_exact(&mut said)?;
    wires.to.write_all(b"up")?;
    (wires.hang_up)();
    assert_eq!(&said, b"down");
    assert_eq!(agent.join().map_err(|_broke| "the agent broke off")??, b"up");
    Ok(())
}

#[test]
fn a_trusted_agent_is_greeted_over_tls_and_hung_up_on() -> Tested {
    let (listener, address) = listened()?;
    let agent = std::thread::spawn(move || -> io::Result<Vec<u8>> {
        let (stream, _peer) = listener.accept()?;
        let mut link = received(stream)?;
        link.write_all(b"down")?;
        link.flush()?;
        let mut heard = [0; 2];
        link.read_exact(&mut heard)?;
        Ok(heard.to_vec())
    });
    let at = AgentAt { address, trusted: Some(trusted()?) };
    let mut wires = dialled(&Dialer::default(), &at, &still())?;
    let mut said = [0; 4];
    wires.from.read_exact(&mut said)?;
    wires.to.write_all(b"up")?;
    wires.to.flush()?;
    assert_eq!(&said, b"down");
    assert_eq!(agent.join().map_err(|_broke| "the agent broke off")??, b"up");
    (wires.hang_up)();
    Ok(())
}

#[test]
fn an_agent_that_speaks_no_tls_is_refused_with_why_and_what_to_do() -> Tested {
    let (listener, address) = listened()?;
    let accepting = listener.try_clone()?;
    let plain = std::thread::spawn(move || -> io::Result<TcpStream> {
        let (mut stream, _peer) = accepting.accept()?;
        stream.write_all(b"HTTP/1.1 400 Bad Request\r\n\r\n")?;
        Ok(stream)
    });
    let at = AgentAt { address, trusted: Some(trusted()?) };
    let mistrusted = dialled(&Dialer::default(), &at, &still()).err().ok_or("a fault")?;
    assert!(matches!(mistrusted, WorkerFault::Refused(_)), "{mistrusted:?}");
    let spoken = mistrusted.to_string();
    let plainly = "it does not speak TLS: its operator gives a sift door a certificate and a key with `sift door`, and \
                   an agent with `sift agent --listen`, `--certificate` and `--key`";
    assert_eq!(spoken, plainly);
    drop(plain.join().map_err(|_broke| "the plain agent broke off")??);
    Ok(())
}

#[test]
fn a_tls_greeting_that_stalled_is_an_agent_that_was_not_reached() -> Tested {
    let (_listener, address) = listened()?;
    let at = AgentAt { address, trusted: Some(trusted()?) };
    let ticking = Ticking::default();
    ticking.tick(Duration::from_millis(4_950));
    let hurried: Arc<dyn Clock> = Arc::new(ticking);
    let stalled = dialled(&Dialer::default(), &at, &hurried).err().ok_or("a fault")?;
    assert_eq!(stalled, WorkerFault::Unreachable("it did not finish the TLS greeting in time".to_owned()));
    Ok(())
}

#[test]
fn a_tls_greeting_that_broke_off_is_an_agent_that_was_not_reached() -> Tested {
    let (listener, address) = listened()?;
    let at = AgentAt { address, trusted: Some(trusted()?) };
    let closing = std::thread::spawn(move || -> io::Result<()> {
        let (mut stream, _peer) = listener.accept()?;
        let mut greeting = [0; 5];
        stream.read_exact(&mut greeting)?;
        stream.shutdown(std::net::Shutdown::Write)?;
        let mut rest = Vec::new();
        stream.read_to_end(&mut rest)?;
        Ok(())
    });
    let closed = dialled(&Dialer::default(), &at, &still()).err().ok_or("a fault")?;
    closing.join().map_err(|_broke| "the closing agent broke off")??;
    let said = "it closed the connection during the TLS greeting";
    assert_eq!(closed, WorkerFault::Unreachable(said.to_owned()));
    Ok(())
}

#[test]
fn an_agent_that_is_silent_for_longer_than_its_greeting_may_take_is_still_heard() -> Tested {
    for over_tls in [false, true] {
        let (listener, address) = listened()?;
        let (go, silent) = std::sync::mpsc::channel::<()>();
        let agent = std::thread::spawn(move || -> io::Result<()> {
            let (mut stream, _peer) = listener.accept()?;
            if over_tls {
                let mut link = received(stream)?;
                silent.recv_timeout(A_WHILE).map_err(io::Error::other)?;
                return link.write_all(b"down");
            }
            silent.recv_timeout(A_WHILE).map_err(io::Error::other)?;
            stream.write_all(b"down")
        });
        let trusted = if over_tls { Some(trusted()?) } else { None };
        let held = Arc::new(Still::default());
        let clock: Arc<dyn Clock> = Arc::<Still>::clone(&held);
        let mut wires = dialled(&Dialer::default(), &AgentAt { address, trusted }, &clock)?;
        held.advance(Duration::from_mins(1));
        go.send(())?;
        let mut said = [0; 4];
        wires.from.read_exact(&mut said)?;
        assert_eq!(&said, b"down");
        agent.join().map_err(|_broke| "the agent broke off")??;
    }
    Ok(())
}
