use std::io::{self, ErrorKind, Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::path::Path;
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

use sift_core::time::{Clock, Deadline};
use sift_testkit::clock::{Still, Ticking};
use sift_testkit::papers::{Subject, issued};
use sift_testkit::seeded::Seeded;
use sift_tls::duplex::{Hurry, MOST_ARRIVED, TlsLink};
use sift_tls::identity::{Presented, Sourced};
use sift_tls::mistrust::{Lapse, Mistrust};
use sift_tls::trust::Trusted;

type Tested = Result<(), Box<dyn std::error::Error>>;

const FAR_AHEAD: u64 = 4_000_000_000;
const A_WHILE: Duration = Duration::from_secs(20);

struct Known {
    presented: Presented,
    trusted: Trusted,
}

fn known(seed: u8) -> Result<Known, Mistrust> {
    let papers = issued(&Subject { seed, host: "127.0.0.1", begins: 0, ends: FAR_AHEAD });
    let certificate = Sourced { file: Path::new("a.pem"), bytes: papers.certificate.as_bytes() };
    let key = Sourced { file: Path::new("a.key"), bytes: papers.key.as_bytes() };
    let trusted = Trusted::read(papers.certificate.as_bytes(), Path::new("a.pem"))?;
    Ok(Known { presented: Presented::read(&certificate, &key)?, trusted })
}

fn hurry(most: Duration) -> Hurry {
    let clock: Arc<dyn Clock> = Arc::new(Still::default());
    let deadline = Deadline::within(clock.as_ref(), most);
    Hurry { clock, deadline }
}

struct Pair {
    near: TlsLink,
    far: TlsLink,
}

type Awaited<T> = JoinHandle<io::Result<T>>;

fn received(listener: TcpListener, presented: Presented) -> Awaited<Result<TlsLink, Mistrust>> {
    std::thread::spawn(move || Ok(TlsLink::received(listener.accept()?.0, &presented, hurry(A_WHILE))))
}

fn joined_pair() -> Result<Pair, Box<dyn std::error::Error>> {
    let known = known(5)?;
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let address = listener.local_addr()?.to_string();
    let receiving = received(listener, known.presented);
    let near = TlsLink::joined(TcpStream::connect(&address)?, &known.trusted, &address, hurry(A_WHILE))?;
    let far = receiving.join().map_err(|_broke| "the far side broke off")???;
    near.settle(Some(A_WHILE), Some(A_WHILE))?;
    far.settle(Some(A_WHILE), Some(A_WHILE))?;
    Ok(Pair { near, far })
}

fn told(link: &TlsLink, bytes: &[u8]) -> Awaited<()> {
    let (mut link, bytes) = (link.clone(), bytes.to_vec());
    std::thread::spawn(move || link.write_all(&bytes))
}

fn heard(link: &TlsLink, length: usize) -> io::Result<Vec<u8>> {
    let (mut link, mut bytes) = (link.clone(), vec![0_u8; length]);
    link.read_exact(&mut bytes)?;
    Ok(bytes)
}

#[test]
fn a_link_holds_at_most_the_stated_number_of_bytes_it_has_not_opened() {
    assert_eq!(MOST_ARRIVED, 16 << 10);
}

#[test]
fn whatever_either_side_says_arrives_as_it_was_said_while_both_speak_at_once() -> Tested {
    let Pair { near, far } = joined_pair()?;
    let mut seeded = Seeded::new(280);
    for length in [0, 1, 16 << 10, (16 << 10) + 1, 300_000] {
        let said = seeded.bytes(length);
        let answered = seeded.bytes(length);
        let speaking = [told(&near, &said), told(&far, &answered)];
        let hearing = far.clone();
        let there = std::thread::spawn(move || heard(&hearing, length));
        assert_eq!(heard(&near, length)?, answered, "{length} bytes");
        assert_eq!(there.join().map_err(|_broke| "the far side broke off")??, said, "{length} bytes");
        for one in speaking {
            one.join().map_err(|_broke| "a speaker broke off")??;
        }
    }
    Ok(())
}

#[test]
fn the_pieces_that_two_writers_say_into_one_link_arrive_each_whole() -> Tested {
    const PIECES: usize = 400;
    const PIECE: usize = 100;
    let Pair { near, far } = joined_pair()?;
    let speaking = [1_u8, 2].map(|mark| {
        let mut link = near.clone();
        std::thread::spawn(move || (0..PIECES).try_for_each(|_piece| link.write_all(&[mark; PIECE])))
    });
    let heard = heard(&far, 2 * PIECE * PIECES)?;
    let whole = |mark: u8| heard.chunks(PIECE).filter(|piece| **piece == [mark; PIECE]).count();
    assert_eq!([whole(1), whole(2)], [PIECES; 2]);
    for one in speaking {
        one.join().map_err(|_broke| "a writer broke off")??;
    }
    drop(near);
    Ok(())
}

#[test]
fn what_two_readers_take_from_one_link_is_together_what_was_said() -> Tested {
    let Pair { near, far } = joined_pair()?;
    let said = Seeded::new(599).bytes(300_000);
    told(&far, b"!").join().map_err(|_broke| "the far side broke off")??;
    assert_eq!(heard(&near, 1)?, b"!");
    let speaking = told(&near, &said);
    let reading = [far.clone(), far].map(|mut link| {
        std::thread::spawn(move || {
            let mut heard = Vec::new();
            link.read_to_end(&mut heard).map(|_count| heard)
        })
    });
    speaking.join().map_err(|_broke| "the speaker broke off")??;
    drop(near);
    let mut heard = Vec::new();
    for one in reading {
        heard.extend(one.join().map_err(|_broke| "a reader broke off")??);
    }
    let sum = |bytes: &[u8]| bytes.iter().map(|byte| u64::from(*byte)).sum::<u64>();
    assert_eq!((heard.len(), sum(&heard)), (said.len(), sum(&said)));
    Ok(())
}

#[test]
fn a_link_that_is_cut_wakes_whoever_reads_on_either_side() -> Tested {
    let Pair { near, far } = joined_pair()?;
    let soon = Some(Duration::from_secs(2));
    near.settle(soon, soon)?;
    far.settle(soon, soon)?;
    let reading = [near.clone(), far.clone()].map(|mut link| std::thread::spawn(move || link.read(&mut [0_u8; 8])));
    near.cut();
    for one in reading {
        let ended = one.join().map_err(|_broke| "a reader broke off")?;
        assert_ne!(ended.as_ref().map_err(io::Error::kind), Err(ErrorKind::TimedOut));
        assert_eq!(ended.unwrap_or(0), 0);
    }
    assert_eq!(heard(&far, 1).unwrap_or_default(), Vec::<u8>::new());
    Ok(())
}

#[test]
fn a_side_that_goes_away_ends_the_others_reading_without_a_fault() -> Tested {
    let Pair { mut near, far } = joined_pair()?;
    drop(far);
    assert_eq!(near.read(&mut [0_u8; 8])?, 0);
    Ok(())
}

#[test]
fn a_side_that_hears_nothing_for_as_long_as_it_may_be_idle_stops_waiting() -> Tested {
    let Pair { mut near, far } = joined_pair()?;
    near.settle(Some(Duration::from_millis(50)), Some(A_WHILE))?;
    let kind = near.read(&mut [0_u8; 8]).map_err(|error| error.kind());
    assert_eq!(kind, Err(ErrorKind::TimedOut));
    far.settle(None, None)?;
    Ok(())
}

fn refused(attempt: Result<TlsLink, Mistrust>) -> Option<Mistrust> {
    attempt.err()
}

fn silent() -> io::Result<TcpListener> {
    TcpListener::bind("127.0.0.1:0")
}

#[test]
fn a_side_that_says_nothing_in_time_is_told_as_late_on_both_ends() -> Tested {
    let known = known(6)?;
    let listener = silent()?;
    let address = listener.local_addr()?.to_string();
    let calling = TcpStream::connect(&address)?;
    let (mute, _peer) = listener.accept()?;
    let brief = Duration::from_millis(50);
    assert_eq!(refused(TlsLink::received(mute, &known.presented, hurry(brief))), Some(Mistrust::Lapsed(Lapse::Late)));
    drop(calling);
    let mut halting = TcpStream::connect(&address)?;
    halting.write_all(&[0x16, 0x03, 0x01, 0x02, 0x00])?;
    let halted = TlsLink::received(listener.accept()?.0, &known.presented, hurry(brief));
    assert_eq!(refused(halted), Some(Mistrust::Lapsed(Lapse::Late)));
    let asking = TcpStream::connect(listener.local_addr()?)?;
    assert_eq!(
        refused(TlsLink::joined(asking, &known.trusted, &address, hurry(brief))),
        Some(Mistrust::Lapsed(Lapse::Late))
    );
    Ok(())
}

#[test]
fn a_socket_that_would_block_is_late_whatever_the_system_calls_it() -> Tested {
    let known = known(6)?;
    let listener = silent()?;
    let _calling = TcpStream::connect(listener.local_addr()?)?;
    let (blocked, _peer) = listener.accept()?;
    blocked.set_nonblocking(true)?;
    let refusal = refused(TlsLink::received(blocked, &known.presented, hurry(A_WHILE)));
    assert_eq!(refusal, Some(Mistrust::Lapsed(Lapse::Late)));
    Ok(())
}

#[test]
fn a_greeting_that_cannot_even_be_said_is_late() -> Tested {
    let known = known(6)?;
    let listener = silent()?;
    let address = listener.local_addr()?.to_string();
    let mut filled = TcpStream::connect(&address)?;
    let (_deaf, _peer) = listener.accept()?;
    filled.set_nonblocking(true)?;
    while filled.write(&[0; MOST_ARRIVED]).is_ok() {}
    filled.set_nonblocking(false)?;
    let late = refused(TlsLink::joined(filled, &known.trusted, &address, hurry(Duration::from_millis(50))));
    assert_eq!(late, Some(Mistrust::Lapsed(Lapse::Late)));
    Ok(())
}

#[test]
fn what_no_greeting_of_tls_begins_with_is_refused_and_a_damaged_record_ends_the_reading() -> Tested {
    let known = known(6)?;
    let listener = silent()?;
    let address = listener.local_addr()?.to_string();
    let (mut random, mut linked) = (Seeded::new(37), Vec::new());
    for _ in 0..40 {
        let mut hostile = TcpStream::connect(&address)?;
        let kept = usize::try_from(random.below(300))?;
        let noise = random.bytes(kept);
        let opening = if random.below(2) == 0 { &[0x16, 0x03, 0x01, 0x00, 0x40][..] } else { &[] };
        hostile.write_all(&[opening, &noise].concat())?;
        hostile.shutdown(Shutdown::Write)?;
        let link = TlsLink::received(listener.accept()?.0, &known.presented, hurry(A_WHILE));
        linked.extend(link.ok().map(|_link| noise));
    }
    assert_eq!(linked, Vec::<Vec<u8>>::new());
    let calling = TcpStream::connect(&address)?;
    let mut raw = calling.try_clone()?;
    let receiving = received(listener, known.presented);
    let _near = TlsLink::joined(calling, &known.trusted, &address, hurry(A_WHILE))?;
    let mut far = receiving.join().map_err(|_broke| "the far side broke off")???;
    far.settle(Some(A_WHILE), Some(A_WHILE))?;
    raw.write_all(&[[0x17, 0x03, 0x03, 0x00, 0x20].as_slice(), &[7; 32]].concat())?;
    let broken = far.read(&mut [0_u8; 8]).err().map(|error| error.to_string());
    assert_eq!(broken.as_deref(), Some("cannot decrypt peer's message"));
    Ok(())
}

#[test]
fn a_greeting_whose_time_is_over_before_it_begins_says_nothing_to_the_other_side() -> Tested {
    let known = known(6)?;
    let listener = silent()?;
    let address = listener.local_addr()?.to_string();
    let asking = TcpStream::connect(&address)?;
    let (mut asked, _peer) = listener.accept()?;
    let late = refused(TlsLink::joined(asking, &known.trusted, &address, hurry(Duration::ZERO)));
    assert_eq!(late, Some(Mistrust::Lapsed(Lapse::Late)));
    assert_eq!(asked.read(&mut [0_u8; 8])?, 0);
    Ok(())
}

#[test]
fn a_greeting_that_trickles_in_does_not_outlast_its_deadline() -> Tested {
    let known = known(7)?;
    let listener = silent()?;
    let mut trickling = TcpStream::connect(listener.local_addr()?)?;
    let (stream, _peer) = listener.accept()?;
    trickling.write_all(&[0x16, 0x03, 0x01, 0x02, 0x00])?;
    let ticking = Ticking::default();
    ticking.tick(Duration::from_secs(1));
    let clock: Arc<dyn Clock> = Arc::new(ticking);
    let deadline = Deadline::within(clock.as_ref(), Duration::from_secs(2));
    let late = refused(TlsLink::received(stream, &known.presented, Hurry { clock, deadline }));
    assert_eq!(late, Some(Mistrust::Lapsed(Lapse::Late)));
    Ok(())
}

#[test]
fn what_is_read_before_the_link_is_settled_still_owes_the_greetings_deadline() -> Tested {
    let known = known(8)?;
    let listener = silent()?;
    let address = listener.local_addr()?.to_string();
    let presented = known.presented.clone();
    let clock = Arc::new(Still::default());
    let ticking: Arc<dyn Clock> = Arc::<Still>::clone(&clock);
    let deadline = Deadline::within(ticking.as_ref(), A_WHILE);
    let receiving = std::thread::spawn(move || {
        Ok::<_, io::Error>(TlsLink::received(listener.accept()?.0, &presented, Hurry { clock: ticking, deadline }))
    });
    let mut near = TlsLink::joined(TcpStream::connect(&address)?, &known.trusted, &address, hurry(A_WHILE))?;
    let mut far = receiving.join().map_err(|_broke| "the far side broke off")???;
    clock.advance(A_WHILE);
    assert_eq!(far.read(&mut [0_u8; 1]).err().map(|error| error.kind()), Some(io::ErrorKind::TimedOut));
    far.settle(None, None)?;
    near.write_all(b"x")?;
    near.flush()?;
    assert_eq!(heard(&far, 1)?, b"x");
    Ok(())
}

#[test]
fn a_side_that_takes_nothing_fails_the_others_writes_and_is_heard_all_the_same() -> Tested {
    let Pair { mut near, mut far } = joined_pair()?;
    near.settle(Some(A_WHILE), Some(Duration::from_millis(50)))?;
    let failed = told(&near, &vec![7; 64 << 20]).join().map_err(|_broke| "the writer broke off")?;
    assert_eq!(failed.err().map(|error| error.kind()), Some(ErrorKind::TimedOut));
    let after = near.write_all(b"after a hole").map_err(|error| error.kind());
    assert_ne!(after, Err(ErrorKind::TimedOut));
    assert_ne!(after, Ok(()));
    far.write_all(b"last words")?;
    assert_eq!(heard(&near, 10)?, b"last words");
    Ok(())
}

#[test]
fn a_certificate_nobody_vouches_for_a_plain_peer_and_a_closed_one_are_told_apart() -> Tested {
    let (shown, other) = (known(9)?, known(10)?);
    let listener = silent()?;
    let address = listener.local_addr()?.to_string();
    let receiving = received(listener, shown.presented);
    let unvouched = refused(TlsLink::joined(TcpStream::connect(&address)?, &other.trusted, &address, hurry(A_WHILE)));
    assert!(matches!(unvouched, Some(Mistrust::Unvouched(_))), "{unvouched:?}");
    let told = receiving.join().map_err(|_broke| "the far side broke off")??;
    let turned_away = refused(told);
    let known_ends = matches!(turned_away, Some(Mistrust::Broken(_) | Mistrust::Lapsed(Lapse::Closed)));
    assert!(known_ends, "{turned_away:?}");
    for (said, wanted) in
        [(b"not a word of TLS".as_slice(), Mistrust::Lapsed(Lapse::Plain)), (b"", Mistrust::Lapsed(Lapse::Closed))]
    {
        let waiting = silent()?;
        let mut talking = TcpStream::connect(waiting.local_addr()?)?;
        talking.write_all(said)?;
        talking.shutdown(Shutdown::Write)?;
        let met = refused(TlsLink::received(waiting.accept()?.0, &other.presented, hurry(A_WHILE)));
        assert_eq!(met, Some(wanted));
    }
    Ok(())
}
