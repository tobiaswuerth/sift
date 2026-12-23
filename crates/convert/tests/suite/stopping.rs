use std::fs;
use std::io;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use sift_convert::{ConvertFault, Converter, Process};
use sift_core::time::Clock;
use sift_proto::message::{Message, SkippedFile};
use sift_proto::readout::Readout;
use sift_testkit::clock::Still;
use sift_testkit::latch::Latch;

use crate::worker::asked;
use crate::zipped::{listing, packed, raw, refused};
use crate::{PATIENCE, Tested, answer, clock, drain, finished, server};

const SILENT: &str = "the convert worker ended without an answer: run it by hand to see why";
const MOST_PATIENCES: u32 = 10;
const BIG: usize = 20 << 20;
const SMALL_CAP: u64 = 64 << 20;

fn reading(id: u64, path: &str) -> Message {
    Message::Reading { id, path: path.to_owned() }
}

fn skipped(count: usize) -> Vec<SkippedFile> {
    (0..count).map(|number| SkippedFile { path: format!("{number}.pdf"), reason: "ended".to_owned() }).collect()
}

fn stopped_after(
    paths: &'static [&'static str],
    others: usize,
) -> Result<ConvertFault, Box<dyn std::error::Error + Send + Sync>> {
    let (worker, running) = server(
        |from, to| {
            let call = asked(from)?;
            paths.iter().try_for_each(|path| answer(to, &reading(call.id, path)))
        },
        PATIENCE,
    )?;
    let fault = worker.convert("pack.zip", Vec::new(), &skipped(others)).err().ok_or("a fault")?;
    drop(worker);
    finished(running)?;
    Ok(fault)
}

#[test]
fn a_worker_that_ends_on_an_inner_file_is_said_to_have_ended_there() -> Tested {
    let ended = ConvertFault::Ended(SILENT.to_owned());
    let inside =
        |path: &str, others| ConvertFault::Inside { path: path.to_owned(), others, fault: Box::new(ended.clone()) };
    assert_eq!(stopped_after(&["a.pdf"], 0)?, inside("a.pdf", 0));
    assert_eq!(stopped_after(&["a.pdf", "", "in.zip", "in.zip/b.pdf"], 8)?, inside("in.zip/b.pdf", 8));
    assert_eq!(stopped_after(&["in.zip", "in.zip/b.pdf", "in.zip"], 0)?, inside("in.zip", 0));
    assert_eq!(stopped_after(&["a.pdf", ""], 0)?, ended);
    assert_eq!(stopped_after(&[], 0)?, ended);
    let told = inside("a.pdf", 8);
    assert_eq!(
        told.to_string(),
        format!(
            "holds `a.pdf`, which stops the convert worker as 8 other files in it did, and no more are left out \
             ({SILENT}): unpack it"
        )
    );
    assert_eq!(told.skipping(), Some(SkippedFile { path: "a.pdf".to_owned(), reason: SILENT.to_owned() }));
    assert_eq!((told.ends_worker(), told.root(), ended.skipping(), ended.root()), (true, &ended, None, &ended));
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
    assert_eq!(worker.convert("pack.zip", Vec::new(), &[]), Err(inside));
    let next = worker.convert("next.log", Vec::new(), &[]);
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
            answer(to, &Message::Failed { id: call.id, reason: "holds too much".to_owned() })?;
            let next = asked(from)?;
            answer(to, &reading(call.id, "a.pdf"))?;
            answer(to, &Message::Readouts { id: next.id, readouts: Vec::new() })?;
            drain(from)
        },
        PATIENCE,
    )?;
    let refused = worker.convert("pack.zip", Vec::new(), &[]).err();
    assert_eq!(refused, Some(ConvertFault::Refused("holds too much".to_owned())));
    let unasked = "the convert worker answered a call it was not asked: run the same sift on both ends";
    let odd = worker.convert("pack.zip", Vec::new(), &[]).err();
    assert_eq!(odd, Some(ConvertFault::Ended(unasked.to_owned())));
    drop(worker);
    finished(running)
}

fn after(
    span: Duration,
    last: fn(u64) -> Message,
) -> Result<Result<Vec<Readout>, ConvertFault>, Box<dyn std::error::Error + Send + Sync>> {
    let still = Arc::new(Still::default());
    let time = Arc::clone(&still);
    let (from_client_read, from_client_write) = io::pipe()?;
    let (to_client_read, to_client_write) = io::pipe()?;
    let running = std::thread::spawn(move || -> Tested {
        let (mut from, mut to) = (from_client_read, to_client_write);
        let call = asked(&mut from)?;
        answer(&mut to, &reading(call.id, "a.pdf"))?;
        time.advance(span);
        answer(&mut to, &reading(call.id, "b.pdf"))?;
        answer(&mut to, &last(call.id))?;
        drain(&mut from)
    });
    let timer: Arc<dyn Clock> = still;
    let worker = Process::paired(Box::new(from_client_write), Box::new(to_client_read), PATIENCE, timer)?;
    let read = worker.convert("pack.zip", Vec::new(), &[]);
    drop(worker);
    finished(running)?;
    Ok(read)
}

#[test]
fn a_file_that_holds_others_gets_ten_times_the_patience_in_all_and_no_inner_file_is_blamed() -> Tested {
    let most = PATIENCE.saturating_mul(MOST_PATIENCES);
    let read = |id| Message::Readouts { id, readouts: Vec::new() };
    assert_eq!(after(most.saturating_sub(PATIENCE), read)?, Ok(Vec::new()));
    assert_eq!(after(most, read)?, Err(ConvertFault::Late(most)));
    let last_moment = most.saturating_sub(Duration::from_nanos(1));
    assert_eq!(after(last_moment, |id| reading(id, "c.pdf"))?, Err(ConvertFault::Late(most)));
    Ok(())
}

#[test]
fn a_real_worker_that_an_inner_file_ends_reads_the_others_once_that_one_is_left_out() -> Tested {
    let big = [b"<!--".to_vec(), vec![0xe9; BIG], b"-->".to_vec()].concat();
    let entries: [(&str, &[u8]); 3] = [("a.txt", b"Alder"), ("big.html", &big), ("z.txt", b"Zelkova")];
    let folder = tempfile::tempdir()?;
    let path = folder.path().join("pack.zip");
    let bytes = packed(zip::CompressionMethod::Stored, &entries)?;
    fs::write(&path, &bytes)?;
    let size = u64::try_from(bytes.len())?;
    let program = Path::new(env!("CARGO_BIN_EXE_sift-convert"));
    let started = || Process::start(program, PATIENCE, Some(SMALL_CAP), clock());
    let fault = started()?.convert_file("pack.zip", &path, size, &[]).err().ok_or("a fault")?;
    let file = fault.skipping().ok_or("the inner file")?;
    assert_eq!((file.path.as_str(), file.reason.as_str()), ("big.html", SILENT));
    let read = started()?.convert_file("pack.zip", &path, size, &[file])?;
    let expected = vec![
        listing("", &["a.txt", "big.html", "z.txt"]),
        raw("a.txt", b"Alder"),
        refused("big.html", SILENT),
        raw("z.txt", b"Zelkova"),
    ];
    assert_eq!(read, expected);
    Ok(())
}
