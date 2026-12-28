use std::fs;
use std::io::{Read, Write};
use std::ops::ControlFlow;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use sift_convert::{ConvertFault, Converter, MEMORY_CAP, PageDrawer, Process, TURN_PATIENCES};
use sift_core::page::PageView;
use sift_proto::converting::{Message, Sent};
use sift_proto::inside::InnerPlace;
use sift_proto::page::{DrawnPage, PagesWanted};
use sift_proto::stream::receive;
use sift_testkit::clock::Ticking;
use sift_testkit::latch::Latch;

use crate::pdf_kit::{drawn_of, wanted};
use crate::picture_kit::{gray_page, tiff_of};
use crate::zipped::archive;
use crate::{PATIENCE, Tested, answer, clock, drain, finished, nothing, served_at, server};

const UNASKED: &str = "the convert worker answered a page out of turn: run the same sift on both ends";
const UNWANTED: &str = "the convert worker is ended: the pages it draws are wanted no more";

type Given = Vec<(u32, Result<u32, String>)>;

fn page(number: u32) -> DrawnPage {
    let width = number.max(1);
    let pixels = [7; 3].repeat(usize::try_from(width).unwrap_or(0));
    DrawnPage { number, part: 0, width, height: 1, pixels }
}

fn asked(from: &mut dyn Read) -> Result<(u64, PagesWanted), Box<dyn std::error::Error + Send + Sync>> {
    match receive(from)? {
        Some(Message::Draw { call, name, sent, wanted }) if name == "quay.pdf" && sent == nothing() => {
            assert_eq!((call.urgent, call.budget_ms), (false, 5000));
            Ok((call.id, wanted))
        }
        other => Err(format!("an unexpected call: {other:?}").into()),
    }
}

fn tell(to: &mut dyn Write, id: u64, numbers: &[u32]) -> Tested {
    numbers.iter().try_for_each(|number| answer(to, &Message::Drawn { id, page: page(*number) }))
}

fn drawn(worker: &Process, pages: &[u32], most: usize) -> (Given, Result<(), ConvertFault>) {
    let mut given = Given::new();
    let ended = worker.draw("quay.pdf", &nothing(), &wanted("", pages, 100), &mut |view, page| {
        let side = page.map(|page| page.width).map_err(|fault| fault.to_string());
        given.push((view.page, side));
        if given.len() < most { ControlFlow::Continue(()) } else { ControlFlow::Break(()) }
    });
    (given, ended)
}

fn whole(numbers: &[u32]) -> Given {
    numbers.iter().map(|number| (*number, Ok(*number))).collect()
}

#[test]
fn a_window_of_pages_comes_page_by_page_in_the_order_asked_and_the_worker_stays() -> Tested {
    let (worker, running) = server(
        |from, to| {
            let (id, first) = asked(from)?;
            assert_eq!(first, wanted("", &[2, 3, 9], 100));
            tell(to, id, &[2])?;
            answer(to, &Message::Undrawn { id, number: 3, part: 0, reason: "is too narrow".to_owned() })?;
            tell(to, id, &[9])?;
            let (next, second) = asked(from)?;
            assert_eq!((next > id, second.pages), (true, vec![PageView::whole(10)]));
            tell(to, next, &[10])?;
            drain(from)
        },
        PATIENCE,
    )?;
    let narrow = (3, Err("is too narrow".to_owned()));
    assert_eq!(drawn(&worker, &[2, 3, 9], 9), (vec![(2, Ok(2)), narrow, (9, Ok(9))], Ok(())));
    assert_eq!(drawn(&worker, &[10], 9), (whole(&[10]), Ok(())));
    assert_eq!(worker.broken(), None);
    drop(worker);
    finished(running)
}

fn answered(messages: impl FnOnce(u64) -> Vec<Message> + Send + 'static) -> Result<(Given, ConvertFault), String> {
    let script = move |from: &mut dyn Read, to: &mut dyn Write| {
        let (id, _) = asked(from)?;
        messages(id).iter().try_for_each(|message| answer(to, message))?;
        drain(from)
    };
    let (worker, running) = server(script, PATIENCE).map_err(|error| error.to_string())?;
    let (given, ended) = drawn(&worker, &[2, 3, 5], 9);
    let fault = ended.err().ok_or("a fault")?;
    let broken = worker.broken().map(|broken| broken.to_string());
    let expected = fault.ends_worker().then(|| fault.to_string());
    drop(worker);
    finished(running).map_err(|error| error.to_string())?;
    if broken == expected { Ok((given, fault)) } else { Err(format!("{fault} left the worker {broken:?}")) }
}

fn answered_after(
    before: &[u32],
    last: impl Fn(u64) -> Message + Send + 'static,
) -> Result<(Given, ConvertFault), String> {
    let good = before.to_vec();
    answered(move |id| {
        let drawn = |number: &u32| Message::Drawn { id, page: page(*number) };
        good.iter().map(drawn).chain([last(id)]).collect()
    })
}

#[test]
fn a_page_out_of_turn_ends_the_worker_and_costs_no_page_that_came_before() -> Tested {
    let out_of_turn: [(&[u32], u32); 7] = [(&[], 0), (&[], 1), (&[], 3), (&[2], 2), (&[2], 5), (&[2], 4), (&[2, 3], 9)];
    for (before, number) in out_of_turn {
        let undrawn = move |id| Message::Undrawn { id, number, part: 0, reason: "is damaged".to_owned() };
        let drawn = move |id| Message::Drawn { id, page: page(number) };
        for (given, fault) in [answered_after(before, drawn)?, answered_after(before, undrawn)?] {
            assert_eq!((given, fault), (whole(before), ConvertFault::Ended(UNASKED.to_owned())), "{before:?} {number}");
        }
    }
    Ok(())
}

#[test]
fn an_answer_of_another_call_or_kind_ends_the_worker() -> Tested {
    let other_call = |id: u64| vec![Message::Drawn { id: id.saturating_add(1), page: page(2) }];
    assert_eq!(answered(other_call)?, (vec![], ConvertFault::Ended(UNASKED.to_owned())));
    let undrawn =
        |id: u64| vec![Message::Undrawn { id: id.saturating_add(1), number: 2, part: 0, reason: String::new() }];
    assert_eq!(answered(undrawn)?, (vec![], ConvertFault::Ended(UNASKED.to_owned())));
    let failed = |id: u64| vec![Message::Failed { id: id.saturating_add(1), reason: "is locked".to_owned() }];
    assert_eq!(answered(failed)?, (vec![], ConvertFault::Ended(UNASKED.to_owned())));
    let refused = |id: u64| vec![Message::Refused { id: id.saturating_add(1), reason: "is locked".to_owned() }];
    assert_eq!(answered(refused)?, (vec![], ConvertFault::Ended(UNASKED.to_owned())));
    let readouts = |id: u64| vec![Message::Readouts { id, readouts: Vec::new() }];
    let odd = "the convert worker answered something else than pages: run the same sift on both ends";
    assert_eq!(answered(readouts)?, (vec![], ConvertFault::Ended(odd.to_owned())));
    let spent = |_| vec![Message::Failed { id: 0, reason: "only convert and draw are answered".to_owned() }];
    assert_eq!(answered(spent)?, (vec![], ConvertFault::Ended("only convert and draw are answered".to_owned())));
    Ok(())
}

#[test]
fn a_file_that_gives_no_pages_is_refused_with_its_reason_and_keeps_the_worker() -> Tested {
    let locked = |id: u64| vec![Message::Refused { id, reason: "is locked".to_owned() }];
    assert_eq!(answered(locked)?, (vec![], ConvertFault::Refused("is locked".to_owned())));
    let midway = |id: u64| {
        vec![Message::Drawn { id, page: page(2) }, Message::Refused { id, reason: "the reader broke".to_owned() }]
    };
    assert_eq!(answered(midway)?, (whole(&[2]), ConvertFault::Refused("the reader broke".to_owned())));
    Ok(())
}

#[test]
fn the_patience_counts_for_each_page_and_a_page_that_outlasts_it_ends_the_worker() -> Tested {
    let gate = Arc::new(Latch::default());
    let held = Arc::clone(&gate);
    let (worker, running) = server(
        move |from, to| {
            let Some(Message::Draw { call, .. }) = receive(from)? else { return Err("a call to draw".into()) };
            tell(to, call.id, &[1, 2, 3])?;
            held.closed_after(PATIENCE);
            drain(from)
        },
        Duration::from_millis(80),
    )?;
    let (given, ended) = drawn(&worker, &[1, 2, 3, 4, 5], 9);
    assert_eq!((given, ended), (whole(&[1, 2, 3]), Err(ConvertFault::Late(Duration::from_millis(80)))));
    let late = "the convert worker did not answer within 80 ms: it is ended";
    assert_eq!(worker.broken(), Some(ConvertFault::Ended(late.to_owned())));
    assert_eq!(drawn(&worker, &[5], 9), (vec![], Err(ConvertFault::Untaken(late.to_owned()))));
    gate.release();
    drop(worker);
    finished(running)
}

fn alive(to: &mut dyn Write, id: u64, times: usize) -> Tested {
    let sign = Message::Reading { id, path: "film.mkv".to_owned(), place: InnerPlace::default() };
    (0..times).try_for_each(|_| answer(to, &sign))
}

#[test]
fn a_worker_that_looks_for_a_page_deep_in_an_archive_is_waited_for_while_it_gives_signs_of_life() -> Tested {
    let clock = Arc::new(Ticking::default());
    clock.tick(PATIENCE);
    let (worker, running) = served_at(
        |from, to| {
            let (id, _) = asked(from)?;
            alive(to, id, 3)?;
            tell(to, id, &[1])?;
            alive(to, id, 1)?;
            tell(to, id, &[2])?;
            drain(from)
        },
        PATIENCE,
        clock,
    )?;
    assert_eq!(drawn(&worker, &[1, 2], 9), (whole(&[1, 2]), Ok(())));
    drop(worker);
    finished(running)
}

#[test]
fn signs_of_life_hold_off_the_end_for_a_turn_and_no_longer_and_only_those_of_the_call() -> Tested {
    let turn = PATIENCE.saturating_mul(TURN_PATIENCES);
    let clock = Arc::new(Ticking::default());
    clock.tick(PATIENCE);
    let (hanging, ended) = served_at(
        |from, to| {
            let (id, _) = asked(from)?;
            alive(to, id, 12)?;
            drain(from)
        },
        PATIENCE,
        clock,
    )?;
    assert_eq!(drawn(&hanging, &[1], 9), (vec![], Err(ConvertFault::Late(turn))));
    drop(hanging);
    finished(ended)?;
    let (worker, running) = server(
        |from, to| {
            let (id, _) = asked(from)?;
            alive(to, id.saturating_add(1), 1)?;
            drain(from)
        },
        PATIENCE,
    )?;
    assert!(matches!(drawn(&worker, &[1], 9).1, Err(ConvertFault::Ended(_))));
    drop(worker);
    finished(running)
}

#[test]
fn a_worker_that_ends_among_the_pages_says_so_and_keeps_what_came() -> Tested {
    let (worker, running) = server(
        |from, to| {
            let (id, _) = asked(from)?;
            tell(to, id, &[1])
        },
        PATIENCE,
    )?;
    let silent = "the convert worker ended without an answer: run it by hand to see why";
    let ended = Err(ConvertFault::Ended(silent.to_owned()));
    assert_eq!(drawn(&worker, &[1, 2, 3], 9), (whole(&[1]), ended));
    finished(running)?;
    assert_eq!(worker.broken(), Some(ConvertFault::Ended(silent.to_owned())));
    Ok(())
}

#[test]
fn a_caller_that_wants_no_more_pages_ends_the_worker_unless_the_last_has_come() -> Tested {
    let (worker, running) = server(
        |from, to| {
            for pages in [[1, 2].as_slice(), &[3, 4, 5]] {
                let (id, _) = asked(from)?;
                tell(to, id, pages)?;
            }
            drain(from)
        },
        PATIENCE,
    )?;
    assert_eq!(drawn(&worker, &[1, 2], 2), (whole(&[1, 2]), Ok(())));
    assert_eq!(worker.broken(), None);
    let unwanted = ConvertFault::Ended(UNWANTED.to_owned());
    assert_eq!(drawn(&worker, &[3, 4, 5], 2), (whole(&[3, 4]), Err(unwanted.clone())));
    assert_eq!(worker.broken(), Some(unwanted));
    drop(worker);
    finished(running)
}

#[test]
fn the_program_draws_pages_of_a_file_inside_a_file_named_by_its_path() -> Tested {
    let folder = tempfile::tempdir()?;
    let scan = tiff_of(&[gray_page(4, 2, vec![])?, gray_page(5, 2, vec![])?, gray_page(6, 2, vec![])?])?;
    let bytes = archive(&[("notes.txt", b"marl"), ("scans/quay.tiff", &scan)])?;
    let path = folder.path().join("pack.zip");
    fs::write(&path, &bytes)?;
    let sent = Sent::Path { path: path.to_string_lossy().into_owned(), size: u64::try_from(bytes.len())? };
    let program = Path::new(env!("CARGO_BIN_EXE_sift-convert"));
    let worker = Process::start(program, PATIENCE, Some(MEMORY_CAP), clock()).map_err(|fault| fault.to_string())?;
    let window = wanted("scans/quay.tiff", &[1, 3, 9], 100);
    let mut told = Vec::new();
    worker.draw("pack.zip", &sent, &window, &mut |view, page| {
        told.push(match page {
            Ok(page) => Message::Drawn { id: 7, page },
            Err(fault) => Message::Undrawn { id: 7, number: view.page, part: view.part, reason: fault.to_string() },
        });
        ControlFlow::Continue(())
    })?;
    assert_eq!(told, drawn_of("pack.zip", sent, window)?);
    assert!(matches!(told.as_slice(), [Message::Drawn { .. }, Message::Drawn { .. }, Message::Undrawn { .. }]));
    assert_eq!(fs::read_dir(folder.path())?.count(), 1);
    Ok(())
}
