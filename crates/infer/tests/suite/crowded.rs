use std::collections::VecDeque;
use std::io::{self, Read};
use std::net::{Shutdown, TcpStream};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use sift_core::time::{Clock, Moment};
use sift_infer::journal::{LINE_SPAN, LINES_A_SPAN};
use sift_infer::listening::{CallerPatience, MOST_ARRIVALS, MOST_CALLERS, MOST_UNGREETED, Runnable};
use sift_infer::loaded::Loaded;
use sift_model::libraries::ModelRoute;
use sift_model::package::Device as PackageDevice;
use sift_proto::message::{Message, VERSION};
use sift_proto::stream::{receive, send};
use sift_testkit::clock::{Still, until};
use sift_testkit::latch::Latch;
use sift_testkit::tiny::TinyModel;
use sift_testkit::vouched::joined;

use crate::Tested;
use crate::binary::run;
use crate::graph;
use crate::network::{Told, asking, converse, door, listening, listening_by, listening_with};
use crate::rig::model;
use crate::serve::{described, failure, hello};
use crate::session::{embedding_reference, placed, recipe, runtime};
use crate::tether::{A_MINUTE, A_NIGHT, Watched};

const PATIENT: Duration = Duration::from_secs(5);

#[test]
fn as_many_callers_are_answered_as_may_wait_to_greet() {
    assert_eq!((MOST_CALLERS, MOST_ARRIVALS, MOST_UNGREETED), (64, 64, 512));
}

#[test]
fn callers_that_say_nothing_do_not_keep_out_one_that_greets() -> Tested {
    let listening = listening(usize::MAX, CallerPatience::default())?;
    let address = listening.address.as_str();
    let mut silent = (0..MOST_ARRIVALS).map(|_| TcpStream::connect(address)).collect::<io::Result<Vec<_>>>()?;
    let answers = converse(address, &[hello(), Message::Bye])?;
    assert!(matches!(answers.as_slice(), [Message::Ready(_)]), "{answers:?}");
    let said = "sift-model: a caller that did not greet was hung up on to make room: 64 were waiting already\n";
    assert_eq!(listening.told.text().matches(said).count(), 1, "{}", listening.told.text());
    let oldest = silent.first_mut().ok_or("the first")?;
    oldest.set_read_timeout(Some(PATIENT))?;
    let ended = oldest.read(&mut [0; 1]).map_err(|error| error.kind());
    assert!(
        matches!(ended, Ok(_) | Err(io::ErrorKind::ConnectionReset | io::ErrorKind::ConnectionAborted)),
        "{ended:?}"
    );
    Ok(())
}

fn gone_at_once(mut caller: &TcpStream) -> io::Result<bool> {
    caller.set_read_timeout(Some(PATIENT))?;
    let read = caller.read(&mut [0; 1]).map_err(|error| error.kind());
    Ok(matches!(read, Ok(0) | Err(io::ErrorKind::ConnectionReset | io::ErrorKind::ConnectionAborted)))
}

#[test]
fn callers_that_were_hung_up_on_and_have_left_keep_no_new_one_out() -> Tested {
    let unhurried = CallerPatience { greeting: A_NIGHT, ..CallerPatience::default() };
    let listening = listening(usize::MAX, unhurried)?;
    let address = listening.address.as_str();
    let mut waiting = VecDeque::new();
    for _ in 0..MOST_ARRIVALS {
        waiting.push_back(TcpStream::connect(address)?);
    }
    for left in 1..=MOST_UNGREETED {
        listening.clock.advance(LINE_SPAN);
        waiting.push_back(TcpStream::connect(address)?);
        let hung_up = gone_at_once(&waiting.pop_front().ok_or("the oldest")?)?;
        assert!(hung_up, "caller {left} waited {PATIENT:?} to be hung up on: {}", listening.told.text());
        listening.told.await_dropped(left, PATIENT)?;
    }
    let answers = converse(address, &[hello(), Message::Bye])?;
    assert!(matches!(answers.as_slice(), [Message::Ready(_)]), "{answers:?}");
    Ok(())
}

#[derive(Default)]
struct Detained {
    still: Still,
    let_go: Latch,
}

impl Clock for Detained {
    fn now(&self) -> Moment {
        assert!(!self.let_go.closed_after(A_MINUTE));
        self.still.now()
    }

    fn rest(&self, span: Duration) {
        self.still.rest(span);
    }
}

#[test]
fn a_flood_of_callers_that_say_nothing_is_turned_away_once_the_most_have_yet_to_greet() -> Tested {
    let detained = Arc::new(Detained::default());
    let listening = listening_by(MOST_UNGREETED.saturating_add(1), Arc::<Detained>::clone(&detained))?;
    let lines = |said: &str| listening.told.text().matches(said).count();
    let turned_away = || lines("sift-model: a caller was turned away: 512 have yet to greet");
    let mut held = VecDeque::new();
    while turned_away() == 0 {
        listening.clock.advance(LINE_SPAN);
        held.push_back(TcpStream::connect(&listening.address)?);
        until(|| lines("was hung up on") + turned_away() >= held.len().saturating_sub(MOST_ARRIVALS));
    }
    assert!(gone_at_once(&held.pop_back().ok_or("the last")?)?);
    assert_eq!(held.len(), MOST_UNGREETED);
    for waiting in held.iter().skip(held.len().saturating_sub(MOST_ARRIVALS)) {
        waiting.set_nonblocking(true)?;
        let mut waiting = waiting;
        assert_eq!(waiting.read(&mut [0; 1]).map_err(|error| error.kind()), Err(io::ErrorKind::WouldBlock));
    }
    drop(held);
    detained.let_go.release();
    listening.ended()?;
    Ok(())
}

#[test]
fn a_caller_that_greets_beyond_the_most_is_told_so_and_answered_once_another_has_left() -> Tested {
    let listening = listening(usize::MAX, CallerPatience::default())?;
    let address = listening.address.as_str();
    let mut held = Vec::new();
    for _ in 0..MOST_CALLERS {
        let mut link = joined(address)?;
        send(&mut link, &hello())?;
        assert!(matches!(receive(&mut link)?, Some(Message::Ready(_))));
        held.push(link);
    }
    let full = "the model worker answers as many callers as it can: ask again when one of them has left";
    assert_eq!(failure(converse(address, &[hello()])?.first()), Some((0, full)));
    assert!(listening.told.text().contains("sift-model: a caller was turned away: 64 are here already\n"));
    held.pop().ok_or("a caller")?.cut();
    until(|| converse(address, &[hello(), Message::Bye]).is_ok_and(|answers| failure(answers.first()).is_none()));
    Ok(())
}

#[test]
fn a_caller_that_comes_while_the_model_loads_is_told_so_and_a_stranger_is_not() -> Tested {
    let (_folder, package, model) = model(TinyModel::ModernBert)?;
    let (told, loading) = (Told::default(), Arc::new(Latch::default()));
    let door = door(Arc::new(Watched::default()), &told)?;
    let address = door.listener.local_addr()?.to_string();
    let (runnable, held) = (Runnable { model, described: described(&package) }, Arc::clone(&loading));
    std::thread::spawn(move || {
        let loaded = || {
            if held.closed_after(PATIENT) { Err(io::Error::from(io::ErrorKind::TimedOut)) } else { Ok(runnable) }
        };
        door.serve(loaded)
    });
    let still = "the model worker is still loading its model: ask again in a while";
    assert_eq!(converse(&address, &[hello()])?.as_slice(), [Message::Failed { id: 0, reason: still.to_owned() }]);
    let stranger = Message::Hello { version: VERSION, token: "wrong".to_owned(), allowance: None };
    let refused = converse(&address, &[stranger])?;
    assert!(failure(refused.first()).is_some_and(|(_, reason)| reason.contains("a wrong token")), "{refused:?}");
    loading.release();
    until(|| told.text().contains(&format!("sift-model: answering on {address} with cpu\n")));
    assert!(matches!(converse(&address, &[hello(), Message::Bye])?.as_slice(), [Message::Ready(_)]));
    Ok(())
}

#[test]
fn a_failed_run_is_told_in_one_sentence_to_the_caller_and_in_full_to_the_log_however_many_were_refused() -> Tested {
    let pair = [vec![1_u32], vec![2]];
    let recipe = recipe("embedding", graph::WIDTH, "lonely", 0.99);
    let fixture = placed(&graph::lonely()?, &recipe, &embedding_reference(&pair)?)?;
    let model = Loaded::load(&fixture.package, runtime()?, ModelRoute::Cpu)?;
    std::fs::remove_file(fixture.package.files(PackageDevice::Cpu).graph)?;
    let runnable = Runnable { model, described: described(&fixture.package) };
    let listening = listening_with(LINES_A_SPAN.saturating_add(2).try_into()?, CallerPatience::default(), runnable)?;
    for _ in 0..=LINES_A_SPAN {
        drop(TcpStream::connect(&listening.address)?);
    }
    until(|| listening.told.dropped() == 20);
    let said = [hello(), asking(5, &[vec![1, 5, 2]]), asking(6, &pair), asking(7, &[Vec::new()]), Message::Bye];
    let answers = converse(&listening.address, &said)?;
    let sentence = "the model failed on this call: the log of the model worker on its own machine says why";
    assert_eq!([1, 2].map(|at| failure(answers.get(at))), [Some((5, sentence)), Some((6, sentence))]);
    let told = listening.ended()?;
    let lines: Vec<&str> = told.lines().skip(20).collect();
    let [first, second, ..] = lines.as_slice() else { return Err(told.into()) };
    assert_eq!(*first, "sift-model: a call was not answered: the graph answered a value that is not a number");
    assert!(second.starts_with("sift-model: a call was not answered: the runtime failed: "), "{second}");
    Ok(())
}

#[test]
fn the_log_names_a_refused_caller_and_says_no_more_than_twenty_such_lines_a_minute() -> Tested {
    assert_eq!((LINES_A_SPAN, LINE_SPAN), (20, Duration::from_mins(1)));
    let listening = listening(23, CallerPatience::default())?;
    let stranger = Message::Hello { version: VERSION, token: "wrong".to_owned(), allowance: None };
    let refused = "sift-model: a caller was refused: it named another protocol version or a wrong token";
    let lines = || listening.told.text().matches(refused).count();
    assert_eq!(converse(&listening.address, std::slice::from_ref(&stranger))?.len(), 1);
    until(|| lines() == 1);
    for _ in 1..22 {
        let plain = TcpStream::connect(&listening.address)?;
        plain.shutdown(Shutdown::Write)?;
        let mut answer = Vec::new();
        let read = (&plain).read_to_end(&mut answer).map_err(|error| error.kind());
        assert!(matches!(read, Ok(_) | Err(io::ErrorKind::ConnectionReset)), "{read:?}");
    }
    until(|| listening.told.dropped() == 19);
    listening.clock.advance(LINE_SPAN);
    assert_eq!(converse(&listening.address, &[stranger])?.len(), 1);
    let told = listening.ended()?;
    assert_eq!(told.lines().count(), 21, "{told}");
    assert!(told.ends_with(&format!("{refused} (2 lines like it were left out before)\n")), "{told}");
    Ok(())
}

#[test]
fn a_worker_that_takes_no_more_callers_waits_for_the_one_it_answers_and_no_longer() -> Tested {
    let listening = listening(2, CallerPatience::default())?;
    let mut link = joined(&listening.address)?;
    send(&mut link, &hello())?;
    assert!(matches!(receive(&mut link)?, Some(Message::Ready(_))));
    drop(TcpStream::connect(&listening.address)?);
    until(|| listening.told.dropped() == 1);
    let ended = Arc::new(Latch::default());
    let telling = Arc::clone(&ended);
    let serving = std::thread::spawn(move || {
        let told = listening.ended().map_err(|error| error.to_string());
        telling.release();
        told
    });
    assert!(ended.closed_after(Duration::from_millis(200)));
    send(&mut link, &Message::Bye)?;
    assert!(!ended.closed_after(Duration::from_secs(3)));
    let told = serving.join().map_err(|_broke| "the worker broke off")??;
    assert_eq!(told.lines().count(), 1, "{told}");
    Ok(())
}

#[test]
fn a_token_longer_than_a_kibibyte_is_refused_at_the_start_on_both_ways_in() -> Tested {
    let absent = Path::new("no package");
    for listening in [[].as_slice(), &["--listen", "127.0.0.1:0", "--certificate", "a.pem", "--key", "a.key"]] {
        for (letters, refused) in [(1025, true), (1024, false)] {
            let token = "t".repeat(letters);
            let ran = run(absent, &[listening, &["--token", &token]].concat(), &[])?;
            assert_eq!(ran.code, Some(1), "{}", ran.errors);
            let said = "sift-model: the token has 1025 bytes: give one of at most 1024\n";
            assert_eq!(ran.errors == said, refused, "{}", ran.errors);
            assert_eq!(ran.errors.contains("the token has"), refused, "{}", ran.errors);
        }
    }
    Ok(())
}
