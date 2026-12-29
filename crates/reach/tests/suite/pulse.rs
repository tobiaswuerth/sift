use std::io::{Read, Write};
use std::net::{Shutdown, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use sift_core::held::Asker;
use sift_reach::dial::Dialer;
use sift_reach::exchange::{Awaiting, Outgoing, Patience, Pulse, Responded, awaited};
use sift_reach::unanswered::Unanswered;
use sift_testkit::clock::Still;
use sift_testkit::latch::Latch;
use sift_testkit::listen::Acceptor;

type Pulsed = Result<(), Box<dyn std::error::Error>>;

const AMPLE: Duration = Duration::from_secs(60);
const SPAN: Duration = Duration::from_millis(1);
const SILENT: Duration = Duration::from_secs(10);
const FRAME_SILENT: Duration = Duration::from_millis(250);
const FRAMES: &[u8] =
    b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nabc\r\n3\r\ndef\r\n2\r\ngh\r\n0\r\n\r\n";
const FIRST_FRAME: &[u8] = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nabc\r\n";

fn serving(reply: &'static [u8], released: Option<Arc<Latch>>) -> std::io::Result<Acceptor> {
    Acceptor::start(move |mut stream: TcpStream| {
        stream.read(&mut [0_u8; 4096]).unwrap_or_default();
        if released.as_ref().is_some_and(|latch| latch.closed_after(AMPLE)) {
            return;
        }
        stream.write_all(reply).unwrap_or_default();
        if reply == FRAMES {
            stream.shutdown(Shutdown::Write).unwrap_or_default();
        }
        stream.read_to_end(&mut Vec::new()).unwrap_or_default();
    })
}

struct Beating {
    clock: Arc<Still>,
    asked: AtomicUsize,
}

impl Beating {
    fn new() -> Self {
        Self { clock: Arc::new(Still::default()), asked: AtomicUsize::new(0) }
    }

    fn beat(&self) -> usize {
        self.asked.fetch_add(1, Ordering::SeqCst).saturating_add(1)
    }

    fn asked(&self) -> usize {
        self.asked.load(Ordering::SeqCst)
    }

    fn pulsed(&self, address: &str, pulse: Pulse<'_>) -> Result<Responded, Unanswered> {
        self.asked_for(address, pulse, None)
    }

    fn asked_for(&self, address: &str, pulse: Pulse<'_>, asker: Option<&Asker>) -> Result<Responded, Unanswered> {
        let patience = Patience { reach: AMPLE, greeting: AMPLE, answer: AMPLE };
        let asking = Outgoing { address, host: "example.org", path: "/a", headers: &[], posted: None };
        let dialer = Dialer::timed(Arc::<Still>::clone(&self.clock));
        awaited(&dialer, &asking, &Awaiting { patience, pulse: Some(pulse), asker }, &|_peer| Ok(None))
    }

    fn outcome(&self, address: &str, silent: Duration, alive: &dyn Fn() -> bool) -> Option<String> {
        self.pulsed(address, Pulse { every: SPAN, silent, alive }).err().map(|unanswered| format!("{unanswered:?}"))
    }
}

fn read(answered: Result<Responded, Unanswered>, most: usize) -> Result<Vec<u8>, String> {
    answered.and_then(|answered| answered.whole(most)).map_err(|unanswered| format!("{unanswered:?}"))
}

#[test]
fn a_head_that_comes_before_the_first_span_ends_is_answered_without_a_pulse_and_its_frames_are_read_whole() -> Pulsed {
    let (server, beating) = (serving(FRAMES, None)?, Beating::new());
    let alive = || beating.beat() > 0;
    let pulse = Pulse { every: AMPLE, silent: SILENT, alive: &alive };
    assert_eq!(read(beating.pulsed(&server.address, pulse), 8)?, b"abcdefgh");
    assert_eq!(beating.asked(), 0);
    Ok(())
}

#[test]
fn a_head_that_comes_after_three_spans_of_a_living_peer_is_answered() -> Pulsed {
    let released = Arc::new(Latch::default());
    let (server, beating) = (serving(FRAMES, Some(Arc::clone(&released)))?, Beating::new());
    let alive = || {
        if beating.beat() == 3 {
            released.release();
        }
        beating.clock.advance(SILENT);
        true
    };
    let pulse = Pulse { every: SPAN, silent: SILENT, alive: &alive };
    assert_eq!(read(beating.pulsed(&server.address, pulse), 8)?, b"abcdefgh");
    Ok(())
}

#[test]
fn a_silent_peer_is_given_up_on_as_soon_as_the_clock_has_passed_its_silence_and_not_before() -> Pulsed {
    for (step, asks) in [(Duration::from_secs(5), 2), (Duration::from_millis(4_999), 3)] {
        let (server, beating) = (serving(b"", Some(Arc::default()))?, Beating::new());
        let alive = || {
            beating.beat();
            beating.clock.advance(step);
            false
        };
        let given_up = beating.outcome(&server.address, SILENT, &alive);
        assert_eq!((given_up.as_deref(), beating.asked()), (Some("Silent"), asks), "{step:?}");
    }
    Ok(())
}

#[test]
fn a_sign_of_life_starts_the_count_of_the_silence_anew() -> Pulsed {
    let (server, beating) = (serving(b"", Some(Arc::default()))?, Beating::new());
    let alive = || {
        let asked = beating.beat();
        beating.clock.advance(Duration::from_secs(6));
        asked == 2
    };
    let given_up = beating.outcome(&server.address, SILENT, &alive);
    assert_eq!((given_up.as_deref(), beating.asked()), (Some("Silent"), 4));
    Ok(())
}

#[test]
fn a_body_frame_that_does_not_come_within_the_silence_of_a_pulsed_exchange_ends_it_as_silent() -> Pulsed {
    let (server, beating) = (serving(FIRST_FRAME, None)?, Beating::new());
    let alive = || true;
    let pulse = Pulse { every: AMPLE, silent: FRAME_SILENT, alive: &alive };
    assert_eq!(read(beating.pulsed(&server.address, pulse), 8), Err("Silent".to_owned()));
    Ok(())
}

#[test]
fn a_pulsed_body_of_several_frames_that_holds_one_byte_more_than_the_bound_is_refused() -> Pulsed {
    let (server, beating) = (serving(FRAMES, None)?, Beating::new());
    let alive = || true;
    let pulse = Pulse { every: AMPLE, silent: SILENT, alive: &alive };
    let refused = read(beating.pulsed(&server.address, pulse), 7);
    assert_eq!(refused, Err("Overlong(\"length limit exceeded\")".to_owned()));
    Ok(())
}

fn hung_on(ended: &Arc<Latch>) -> std::io::Result<Acceptor> {
    let ended = Arc::clone(ended);
    Acceptor::start(move |mut stream: TcpStream| {
        let mut heard = [0_u8; 4096];
        stream.read(&mut heard).unwrap_or_default();
        stream.read_to_end(&mut Vec::new()).unwrap_or_default();
        ended.release();
    })
}

#[test]
fn a_pulsed_wait_whose_asker_leaves_ends_as_withdrawn_at_the_next_span_and_drops_the_connection() -> Pulsed {
    for (leaving_at, pulses) in [(0, 0), (2, 2)] {
        let ended = Arc::new(Latch::default());
        let (server, beating, asker) = (hung_on(&ended)?, Beating::new(), Asker::default());
        if leaving_at == 0 {
            asker.leave();
        }
        let alive = || {
            if beating.beat() == leaving_at {
                asker.leave();
            }
            true
        };
        let pulse = Pulse { every: SPAN, silent: SILENT, alive: &alive };
        let given_up = beating.asked_for(&server.address, pulse, Some(&asker)).err();
        assert_eq!(given_up.map(|unanswered| format!("{unanswered:?}")), Some("Withdrawn".to_owned()));
        assert_eq!(beating.asked(), pulses);
        assert!(!ended.closed_after(AMPLE), "the other side never read the end of the connection");
    }
    Ok(())
}

#[test]
fn a_pulsed_wait_whose_asker_stays_is_answered() -> Pulsed {
    let released = Arc::new(Latch::default());
    let (server, beating, asker) = (serving(FRAMES, Some(Arc::clone(&released)))?, Beating::new(), Asker::default());
    let alive = || {
        if beating.beat() == 3 {
            released.release();
        }
        true
    };
    let pulse = Pulse { every: SPAN, silent: SILENT, alive: &alive };
    assert_eq!(read(beating.asked_for(&server.address, pulse, Some(&asker)), 8)?, b"abcdefgh");
    Ok(())
}
