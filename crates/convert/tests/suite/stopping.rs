use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use sift_convert::{ConvertFault, Converter, MOST_LEFT_OUT, Process, TurnEnd, Unfolding};
use sift_proto::converting::{Message, Sent};
use sift_proto::inside::InnerPlace;
use sift_testkit::converter::{read_whole, readouts_of};
use sift_testkit::latch::Latch;

use crate::worker::asked;
use crate::zipped::{listing, packed, raw, refused};
use crate::{PATIENCE, Tested, answer, clock, drain, finished, nothing, server};

const SILENT: &str = "the convert worker ended without an answer: run it by hand to see why";
const BIG: usize = 20 << 20;
const SMALL_CAP: u64 = 64 << 20;

fn place(path: &str) -> InnerPlace {
    let steps = path.split('/').filter_map(|name| u32::try_from(name.len()).ok().filter(|length| *length > 0));
    steps.fold(InnerPlace::default(), |place, step| place.inner(step))
}

fn reading(id: u64, path: &str) -> Message {
    Message::Reading { id, path: path.to_owned(), place: place(path) }
}

fn having_left_out(count: usize) -> Unfolding {
    let mut unfolding = Unfolding::default();
    for number in 0..count {
        unfolding.enters(format!("{number}.pdf"), InnerPlace::default().inner(1));
        let fault = unfolding.stopped(ConvertFault::Ended(SILENT.to_owned()));
        assert!(unfolding.leaves_out(&fault), "{number}");
    }
    unfolding
}

fn stopped_after(
    paths: &'static [&'static str],
    unfolding: &mut Unfolding,
) -> Result<ConvertFault, Box<dyn std::error::Error + Send + Sync>> {
    let (worker, running) = server(
        |from, to| {
            let call = asked(from)?;
            paths.iter().try_for_each(|path| answer(to, &reading(call.id, path)))
        },
        PATIENCE,
    )?;
    let fault = worker.convert("pack.zip", &nothing(), unfolding).err().ok_or("a fault")?;
    drop(worker);
    finished(running)?;
    Ok(fault)
}

#[test]
fn a_worker_that_ends_on_an_inner_file_is_said_to_have_ended_there() -> Tested {
    let ended = ConvertFault::Ended(SILENT.to_owned());
    let inside =
        |path: &str, others| ConvertFault::Inside { path: path.to_owned(), others, fault: Box::new(ended.clone()) };
    let stopped = |paths, others| stopped_after(paths, &mut having_left_out(others));
    assert_eq!(stopped(&["a.pdf"], 0)?, inside("a.pdf", 0));
    assert_eq!(stopped(&["a.pdf", "", "in.zip", "in.zip/b.pdf"], 7)?, inside("in.zip/b.pdf", 7));
    assert_eq!(stopped(&["in.zip", "in.zip/b.pdf", "in.zip"], 0)?, inside("in.zip", 0));
    assert_eq!(stopped(&["a.pdf", ""], 0)?, ended);
    assert_eq!(stopped(&[], 0)?, ended);
    let told = inside("a.pdf", 8);
    assert_eq!(
        told.to_string(),
        format!(
            "holds `a.pdf`, which stops the convert worker as 8 other files in it did, and no more are left out \
             ({SILENT}): unpack it"
        )
    );
    assert_eq!((told.ends_worker(), told.root(), ended.root()), (true, &ended, &ended));
    Ok(())
}

#[test]
fn a_ninth_file_that_stops_the_worker_is_not_left_out_and_the_fault_of_the_whole_never_is() -> Tested {
    let mut unfolding = having_left_out(MOST_LEFT_OUT);
    let ninth = stopped_after(&["ninth.pdf"], &mut unfolding)?;
    assert!(!unfolding.leaves_out(&ninth));
    assert!(ninth.to_string().starts_with("holds `ninth.pdf`, which stops the convert worker as 8 other"), "{ninth}");
    let mut fresh = Unfolding::default();
    let whole = stopped_after(&["a.pdf", ""], &mut fresh)?;
    assert!(!fresh.leaves_out(&whole));
    assert_eq!((fresh.inner(), fresh.own()), (Vec::new(), None));
    Ok(())
}

#[test]
fn a_worker_that_is_silent_on_an_inner_file_is_late_there_and_the_next_call_is_not_taken_up() -> Tested {
    let gate = Arc::new(Latch::default());
    let held = Arc::clone(&gate);
    let patience = Duration::from_millis(80);
    let (worker, running) = server(
        move |from, to| {
            let call = asked(from)?;
            answer(to, &reading(call.id, "scan.tif"))?;
            held.closed_after(PATIENCE);
            drain(from)
        },
        patience,
    )?;
    let late = ConvertFault::Late(patience);
    let inside = ConvertFault::Inside { path: "scan.tif".to_owned(), others: 0, fault: Box::new(late.clone()) };
    assert_eq!(read_whole(&worker, "pack.zip", Vec::new()), Err(inside));
    let next = read_whole(&worker, "next.log", Vec::new());
    assert_eq!(next, Err(ConvertFault::Untaken(late.to_string())));
    assert_eq!(next.err().map(|fault| (fault.ends_worker(), fault.to_string())), Some((true, late.to_string())));
    gate.release();
    drop(worker);
    finished(running)
}

#[test]
fn a_refusal_after_inner_files_is_the_refusal_of_the_whole_file() -> Tested {
    let (worker, running) = server(
        |from, to| {
            let call = asked(from)?;
            answer(to, &reading(call.id, "a.pdf"))?;
            answer(to, &Message::Refused { id: call.id, reason: "holds too much".to_owned() })?;
            let next = asked(from)?;
            answer(to, &reading(call.id, "a.pdf"))?;
            answer(to, &Message::Readouts { id: next.id, readouts: Vec::new() })?;
            drain(from)
        },
        PATIENCE,
    )?;
    let refused = read_whole(&worker, "pack.zip", Vec::new()).err();
    assert_eq!(refused, Some(ConvertFault::Refused("holds too much".to_owned())));
    let unasked = "the convert worker answered a call it was not asked: run the same sift on both ends";
    let odd = read_whole(&worker, "pack.zip", Vec::new()).err();
    assert_eq!(odd, Some(ConvertFault::Ended(unasked.to_owned())));
    drop(worker);
    finished(running)
}

#[test]
fn a_part_of_another_call_is_an_answer_that_was_not_asked_for() -> Tested {
    let (worker, running) = server(
        |from, to| {
            let call = asked(from)?;
            let id = call.id.wrapping_add(1);
            answer(to, &Message::Part { id, place: InnerPlace::default(), readout: raw("a.txt", b"Alder") })?;
            drain(from)
        },
        PATIENCE,
    )?;
    let unasked = "the convert worker answered a call it was not asked: run the same sift on both ends";
    assert_eq!(read_whole(&worker, "pack.zip", Vec::new()), Err(ConvertFault::Ended(unasked.to_owned())));
    drop(worker);
    finished(running)
}

#[test]
fn a_real_worker_that_an_inner_file_ends_reads_the_others_once_that_one_is_left_out() -> Tested {
    let big = [b"<!--".to_vec(), vec![0xe9; BIG], b"-->".to_vec()].concat();
    let entries: [(&str, &[u8]); 3] = [("a.txt", b"Alder"), ("big.html", &big), ("z.txt", b"Zelkova")];
    let folder = tempfile::tempdir()?;
    let path = folder.path().join("pack.zip");
    let bytes = packed(zip::CompressionMethod::Stored, &entries)?;
    fs::write(&path, &bytes)?;
    let sent = Sent::Path { path: path.to_string_lossy().into_owned(), size: u64::try_from(bytes.len())? };
    let program = Path::new(env!("CARGO_BIN_EXE_sift-convert"));
    let started = || Process::start(program, PATIENCE, Some(SMALL_CAP), clock());
    let mut unfolding = Unfolding::default();
    let fault = started()?.convert("pack.zip", &sent, &mut unfolding).err().ok_or("a fault")?;
    assert_eq!(fault.root(), &ConvertFault::Ended(SILENT.to_owned()));
    assert!(fault.to_string().starts_with("holds `big.html`, which"), "{fault}");
    assert!(unfolding.leaves_out(&fault));
    assert_eq!(started()?.convert("pack.zip", &sent, &mut unfolding)?, TurnEnd::Read);
    let expected = vec![
        listing("", &["a.txt", "big.html", "z.txt"]),
        raw("a.txt", b"Alder"),
        refused("big.html", SILENT),
        raw("z.txt", b"Zelkova"),
    ];
    assert_eq!(readouts_of(unfolding), expected);
    Ok(())
}
