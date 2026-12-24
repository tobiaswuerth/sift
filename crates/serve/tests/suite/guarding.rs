use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use sift_engine::door::DOOR;
use sift_engine::home::{Home, TOKENS};
use sift_serve::host::Host;
use sift_testkit::clock::until;
use sift_testkit::latch::Latch;
use sift_testkit::wire::{exchange, request};
use sift_testkit::withheld::Withheld;

use crate::rig::{ANY_PORT, Rig, Tested, at, json};

const CALLERS: usize = 4;

#[test]
fn a_disk_that_holds_the_tokens_back_stops_neither_the_mark_nor_a_call_of_this_machine() -> Tested {
    let rig = Rig::new()?;
    let mut config = rig.notes()?;
    config.listen = Some(ANY_PORT.to_owned());
    rig.home.write(&config)?;
    let (inner, waiting) = (Arc::clone(&rig.files), AtomicUsize::default());
    let disk = Arc::new(Withheld { inner, name: TOKENS, waiting, given: Latch::default() });
    let home = Home { files: Arc::<Withheld>::clone(&disk), ..rig.home.clone() };
    let engine = Rig { dir: rig.dir, home, files: rig.files }.engine()?;
    let host = Host::open(&engine)?;
    let network = host.network().ok_or("no network door")?.to_string();
    let asking: Vec<_> = (0..CALLERS)
        .map(|_caller| {
            let network = network.clone();
            std::thread::spawn(move || request(&network, "/v1/collections", Some("wrong"), "{}"))
        })
        .collect();
    until(|| disk.waiting.load(Ordering::SeqCst) == CALLERS);
    let door = json(&engine.home().get(DOOR)?.ok_or("a door file")?)?;
    let (address, token) = (at(&door, "/address"), at(&door, "/token"));
    let marked = exchange(&address, format!("GET /v1/mark HTTP/1.1\r\nHost: {address}\r\n\r\n").as_bytes());
    let listed = request(&address, "/v1/collections", Some(&token), "{}");
    disk.given.release();
    assert_eq!((marked?.status, listed?.status), (200, 200));
    for one in asking {
        assert_eq!(one.join().map_err(|_broke| "a caller broke off")??.status, 401);
    }
    Ok(())
}
