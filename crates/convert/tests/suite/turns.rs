use std::io::{Read, Write};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

use sift_convert::{ConvertFault, Converter, Process, TURN_PATIENCES, TurnEnd, Unfolding, finish};
use sift_proto::inside::InnerPlace;
use sift_proto::message::Message;
use sift_proto::readout::{MOST_READOUTS, Readout};
use sift_proto::stream::receive;
use sift_testkit::clock::Ticking;
use sift_testkit::converter::readouts_of;

use crate::picture_kit::without_text;
use crate::zipped::{listing, raw, refused};
use crate::{PATIENCE, Tested, answer, drain, finished, nothing, served_at};

const FILES: u32 = 25;
const MOST_WAITING: u32 = 65_536;
const SHORT: Duration = Duration::from_secs(1);
const OVER: &str = "the convert worker is ended: the turn of the file it read is over";
const TOO_MANY: &str = "holds more files than are read at once: unpack it";
const ODD: &str = "the convert worker answered something else than blocks";

#[derive(Clone, Copy)]
struct Script {
    files: u32,
    hangs_at: Option<u32>,
    tells: bool,
}

const EVERY: Script = Script { files: FILES, hangs_at: None, tells: true };

fn place(step: u32) -> InnerPlace {
    InnerPlace::default().inner(step)
}

fn unfold(script: Script, from: &mut dyn Read, to: &mut dyn Write) -> Tested {
    let Some(Message::Convert { call, terms, .. }) = receive(from)? else { return Err("a convert call".into()) };
    let id = call.id;
    if !InnerPlace::default().encloses(&terms.after) {
        answer(to, &Message::Part { id, place: InnerPlace::default(), readout: listing("", &[]) })?;
    }
    for step in (1..=script.files).filter(|step| !place(*step).done_by(&terms.after)) {
        answer(to, &Message::Reading { id, path: step.to_string(), place: place(step) })?;
        if script.hangs_at == Some(step) {
            return drain(from);
        }
        if script.tells {
            answer(to, &Message::Part { id, place: place(step), readout: raw(&step.to_string(), b"") })?;
            answer(to, &Message::Reading { id, path: String::new(), place: InnerPlace::default() })?;
        }
    }
    answer(to, &Message::Readouts { id, readouts: Vec::new() })?;
    drain(from)
}

struct Bench {
    worker: Process,
    running: JoinHandle<Tested>,
}

fn bench(script: Script, patience: Duration) -> Result<Bench, Box<dyn std::error::Error + Send + Sync>> {
    let clock = Arc::new(Ticking::default());
    clock.tick(patience);
    let told = move |from: &mut dyn Read, to: &mut dyn Write| {
        unfold(script, from, to).unwrap_or_default();
        Ok(())
    };
    let (worker, running) = served_at(told, patience, clock)?;
    Ok(Bench { worker, running })
}

fn turn(
    script: Script,
    patience: Duration,
    unfolding: &mut Unfolding,
) -> Result<Result<TurnEnd, ConvertFault>, Box<dyn std::error::Error + Send + Sync>> {
    let Bench { worker, running } = bench(script, patience)?;
    let end = worker.convert("pack.zip", &nothing(), unfolding);
    drop(worker);
    finished(running)?;
    Ok(end)
}

fn numbers(readouts: &[Readout]) -> Vec<String> {
    readouts.iter().map(|readout| readout.name.clone()).collect()
}

fn counted(steps: std::ops::RangeInclusive<u32>) -> Vec<String> {
    steps.map(|step| step.to_string()).collect()
}

#[test]
fn a_file_of_twenty_five_patiences_is_read_whole_in_three_turns() -> Tested {
    let mut unfolding = Unfolding::default();
    let mut turns = Vec::new();
    for _ in 0..3 {
        let end = turn(EVERY, PATIENCE, &mut unfolding)??;
        turns.push((end, numbers(&unfolding.inner())));
    }
    let expected =
        vec![(TurnEnd::Paused, counted(1..=9)), (TurnEnd::Paused, counted(10..=18)), (TurnEnd::Read, counted(19..=25))];
    assert_eq!(turns, expected);
    assert_eq!(unfolding.own(), Some(listing("", &[])));
    Ok(())
}

#[test]
fn a_file_that_is_done_within_its_turn_is_not_paused() -> Tested {
    let mut unfolding = Unfolding::default();
    let nine = Script { files: 9, ..EVERY };
    assert_eq!(turn(nine, PATIENCE, &mut unfolding)?, Ok(TurnEnd::Read));
    assert_eq!(numbers(&readouts_of(unfolding)).len(), 10);
    Ok(())
}

#[test]
fn the_worker_of_a_turn_that_is_over_takes_no_other_call() -> Tested {
    let Bench { worker, running } = bench(EVERY, PATIENCE)?;
    assert_eq!(worker.convert("pack.zip", &nothing(), &mut Unfolding::default()), Ok(TurnEnd::Paused));
    assert_eq!(worker.broken(), Some(ConvertFault::Ended(OVER.to_owned())));
    let next = worker.convert("next.log", &nothing(), &mut Unfolding::default());
    assert_eq!(next, Err(ConvertFault::Untaken(OVER.to_owned())));
    drop(worker);
    finished(running)
}

fn assert_blamed(step: u32) -> Tested {
    let mut unfolding = Unfolding::default();
    let hanging = Script { files: 9, hangs_at: Some(step), tells: true };
    let fault = turn(hanging, SHORT, &mut unfolding)?.err().ok_or("a fault")?;
    let late = ConvertFault::Late(SHORT);
    let inside = ConvertFault::Inside { path: step.to_string(), others: 0, fault: Box::new(late.clone()) };
    assert_eq!(fault, inside);
    assert!(unfolding.leaves_out(&fault));
    while turn(hanging, PATIENCE, &mut unfolding)?? == TurnEnd::Paused {}
    let expected: Vec<Readout> = (1..=9)
        .map(|file: u32| {
            let name = file.to_string();
            if file == step { refused(&name, &late.to_string()) } else { raw(&name, b"") }
        })
        .collect();
    assert_eq!(unfolding.inner(), expected);
    Ok(())
}

#[test]
fn a_hang_in_any_part_of_a_turn_blames_the_file_the_worker_stood_at() -> Tested {
    let parts = [1, 2, 5, 8, 9].map(|step| std::thread::spawn(move || assert_blamed(step)));
    parts.into_iter().try_for_each(|part| part.join().map_err(|_panicked| "a part of the turn failed")?)
}

#[test]
fn a_turn_in_which_nothing_was_read_blames_the_file_the_worker_stood_at() -> Tested {
    let silent = Script { tells: false, ..EVERY };
    let mut begun = Unfolding::default();
    assert_eq!(turn(silent, PATIENCE, &mut begun)?, Ok(TurnEnd::Paused));
    assert_eq!(begun.terms().after, place(0));
    let fault = turn(silent, PATIENCE, &mut begun)?.err().ok_or("a fault")?;
    let late = Box::new(ConvertFault::Late(PATIENCE.saturating_mul(TURN_PATIENCES)));
    assert_eq!(fault, ConvertFault::Inside { path: "10".to_owned(), others: 0, fault: late });
    assert!(begun.leaves_out(&fault));
    assert_eq!(begun.terms().after, place(10));
    Ok(())
}

#[test]
fn a_file_beyond_the_most_that_are_kept_ends_the_worker_and_what_was_read_stays() -> Tested {
    let mut unfolding = Unfolding::default();
    for step in 1..=u32::try_from(MOST_READOUTS)? {
        unfolding.hold(place(step), raw(&step.to_string(), b""))?;
    }
    let Bench { worker, running } = bench(EVERY, PATIENCE)?;
    let refusal = ConvertFault::Refused(TOO_MANY.to_owned());
    assert_eq!(worker.convert("pack.zip", &nothing(), &mut unfolding), Err(refusal));
    assert_eq!(worker.broken(), Some(ConvertFault::Ended(TOO_MANY.to_owned())));
    drop(worker);
    finished(running)?;
    assert_eq!(u64::try_from(readouts_of(unfolding).len())?, MOST_READOUTS + 1);
    Ok(())
}

#[test]
fn pictures_that_wait_to_be_read_take_no_place_of_a_text_and_have_a_limit_of_their_own() -> Tested {
    let mut single = Unfolding::default();
    single.hold(place(1), without_text("quay.png", 1))?;
    assert_eq!(single.own(), Some(Readout::of(Vec::new())));
    let mut unfolding = Unfolding::default();
    let steps = u32::try_from(MOST_READOUTS)?.saturating_add(MOST_WAITING);
    for step in 1..=MOST_WAITING {
        unfolding.hold(place(step), without_text("quay.png", 1))?;
    }
    let scan = without_text("scan.pdf", 1);
    let partly = Readout { body: listing("", &["Quay"]).body, ..scan };
    for step in (MOST_WAITING.saturating_add(1)..=steps).step_by(2) {
        unfolding.hold(place(step), partly.clone())?;
        unfolding.hold(place(step.saturating_add(1)), Readout::of(Vec::new()))?;
    }
    let refusal = || Err(ConvertFault::Refused(TOO_MANY.to_owned()));
    let beyond = place(steps.saturating_add(1));
    assert_eq!(unfolding.hold(beyond.clone(), without_text("quay.png", 1)), refusal());
    assert_eq!(unfolding.hold(beyond, raw("tides.txt", b"")), refusal());
    Ok(())
}

#[test]
fn a_worker_that_gives_the_file_itself_back_as_bytes_is_refused() {
    let refusal = || Err(ConvertFault::Refused(ODD.to_owned()));
    let mut unfolding = Unfolding::default();
    assert_eq!(unfolding.hold(InnerPlace::default(), raw("", b"plain")), refusal());
    assert_eq!(finish(&mut unfolding, vec![raw("", b"plain"), raw("a.txt", b"one")]), refusal());
    assert_eq!(readouts_of(unfolding), []);
}
