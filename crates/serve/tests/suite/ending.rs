use std::error::Error;
use std::future;
use std::io;
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use sift_serve::arrivals::{Arrivals, Arriving, Opening};
use sift_serve::host::{Doors, Given, Host};
use sift_testkit::clock::until;

use crate::raw::{answer, drained, head, sent};
use crate::rig::{Hosted, Rig, Tested, json};

#[derive(Default)]
struct Waits {
    begun: AtomicUsize,
    left: AtomicUsize,
}

struct Wait(Arc<Waits>);

impl Drop for Wait {
    fn drop(&mut self) {
        self.0.left.fetch_add(1, Ordering::SeqCst);
    }
}

struct Silent(Arc<Waits>);

impl Arrivals for Silent {
    fn arrive(&self) -> Arriving<'_> {
        self.0.begun.fetch_add(1, Ordering::SeqCst);
        let wait = Wait(Arc::clone(&self.0));
        Box::pin(async move {
            let _held = wait;
            future::pending().await
        })
    }
}

#[test]
fn paused_doors_wait_for_no_caller_and_wait_again_once_they_open() -> Tested {
    let rig = Rig::seeded()?;
    let engine = rig.engine()?;
    let waits = Arc::new(Waits::default());
    let arrivals: Box<dyn Arrivals> = Box::new(Silent(Arc::clone(&waits)));
    let opening: Opening = Box::new(move || Ok(arrivals));
    let place = SocketAddr::from((Ipv4Addr::LOCALHOST, 0));
    let mut host = Host::open_given(&engine, Given { opening, place, pause: Duration::ZERO })?;
    let mut seen = Vec::new();
    host.serve_until(&mut |doors| {
        let opened = seen.len() / 4;
        if doors == Doors::Open {
            until(|| waits.begun.load(Ordering::SeqCst) > opened);
        }
        seen.push(waits.begun.load(Ordering::SeqCst));
        seen.push(waits.left.load(Ordering::SeqCst));
        seen.len() != 4
    })?;
    assert_eq!(seen, [1, 0, 1, 1, 2, 1, 2, 2]);
    host.close()?;
    Ok(())
}

fn search(token: &str) -> String {
    let body = "{\"query\":\"wireguard\"}";
    let fields = format!("Content-Length: {}\r\n", body.len());
    format!("{}{body}", head("POST /v1/search HTTP/1.1", token, &fields))
}

fn whole(raw: &[u8]) -> Result<bool, Box<dyn Error>> {
    let answered = answer(raw);
    Ok(answered.status == 200 && json(&answered.body)?.get("hits").is_some())
}

#[test]
fn a_call_arriving_as_the_engine_decides_to_end_is_answered_whole_and_so_is_one_after_the_doors_opened_again() -> Tested
{
    let mut hosted = Hosted::new()?;
    let (address, request) = (hosted.address.clone(), search(&hosted.token));
    let (mut looks, mut heard) = (Vec::new(), Vec::new());
    let mut arrived = None::<io::Result<TcpStream>>;
    hosted.host.serve_until(&mut |doors| {
        looks.push(doors);
        if doors == Doors::Paused {
            return looks.len() == 6;
        }
        heard.extend(arrived.take().map(|stream| stream.and_then(|stream| drained(&stream))));
        arrived = (looks.len() < 5).then(|| sent(&address, request.as_bytes()));
        true
    })?;
    assert_eq!(looks, [Doors::Open, Doors::Paused, Doors::Open, Doors::Paused, Doors::Open, Doors::Paused]);
    assert_eq!(heard.len(), 2);
    for raw in heard {
        let raw = raw?;
        assert!(whole(&raw)?, "{}", String::from_utf8_lossy(&raw));
    }
    hosted.host.close()?;
    Ok(())
}

#[test]
fn a_call_arriving_while_the_doors_are_paused_is_refused_at_the_door_when_the_host_closes() -> Tested {
    let mut hosted = Hosted::new()?;
    let (address, request) = (hosted.address.clone(), search(&hosted.token));
    let mut arrived = None::<io::Result<TcpStream>>;
    hosted.host.serve_until(&mut |doors| {
        if doors == Doors::Paused {
            arrived = Some(sent(&address, request.as_bytes()));
        }
        true
    })?;
    hosted.host.close()?;
    assert_eq!(drained(&arrived.ok_or("the call was never sent")??)?, Vec::<u8>::new());
    Ok(())
}

#[test]
fn a_call_arriving_as_the_engine_decides_to_end_and_closes_is_answered_whole_or_refused_at_the_door() -> Tested {
    let mut hosted = Hosted::new()?;
    let (address, request) = (hosted.address.clone(), search(&hosted.token));
    let (mut looks, mut arrived) = (Vec::new(), None::<io::Result<TcpStream>>);
    hosted.host.serve_until(&mut |doors| {
        if doors == Doors::Open {
            arrived = Some(sent(&address, request.as_bytes()));
        }
        looks.push(doors);
        true
    })?;
    hosted.host.close()?;
    assert_eq!(looks, [Doors::Open, Doors::Paused]);
    let raw = drained(&arrived.ok_or("the call was never sent")??)?;
    assert!(raw.is_empty() || whole(&raw)?, "a call was cut: {}", String::from_utf8_lossy(&raw));
    Ok(())
}
