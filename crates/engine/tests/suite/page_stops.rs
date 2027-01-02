use std::error::Error;
use std::fs;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::thread::scope;
use std::time::Duration;

use sift_engine::call::Call;
use sift_engine::engine::{Engine, Options};
use sift_engine::home::Home;
use sift_engine::page_reply::{PagesReading, PagesTold};
use sift_engine::reply::LeftUndone;
use sift_sched::pool::{Naps, Task};
use sift_sync::HeldBack;
use sift_testkit::clock::until;
use sift_testkit::memory::{Memory, stalled_write};
use sift_testkit::reader::{PageLot, answer_at_most, whole};
use sift_testkit::scan::scanned;
use sift_testkit::stall::Stall;

use crate::rig::{Tested, Wait};
use crate::scans::{
    A_SECOND, LOOKED_SOON, Remembered, Scans, detail, drawing_pdf, looking_soon, only, pdf_of, read_out, remembered,
};

const LAYERS_OF_A_HOLD_DRAWN_WHOLE: usize = 3;
const LOOKS_A_SECOND: usize = 50;
const QUICK_PAGES: usize = 8;
const SLOWER_THAN_THREADS_END: Duration = Duration::from_millis(700);
const SOON_GIVEN_UP: Duration = Duration::from_millis(20);
const PAGES_OF_A_LONG_SCAN: usize = QUICK_PAGES + 1;
const SHAPES_THAT_TAKE_LONG: usize = 1_500;

fn held_layers(files: &Memory) -> usize {
    let paths = files.faults.paths();
    paths.iter().filter(|path| path.parent().is_some_and(|folder| folder.ends_with("held"))).count()
}

fn killed_after_its_last_page_was_read() -> Result<Remembered, Box<dyn Error>> {
    let Remembered { mut scans, files } = remembered()?;
    let laid = scans.collection("scans", &["a.bmp"])?;
    let engine = looking_soon(&scans)?;
    only(&engine, "scans", Wait::Pages)?;
    fs::write(laid.join("again.bmp"), [scanned("a.bmp")?, vec![0]].concat())?;
    let entering = stalled_write(&files.faults, ".lex");
    only(&engine, "scans", Wait::Nothing)?;
    until(|| entering.met() && held_layers(&files) == LAYERS_OF_A_HOLD_DRAWN_WHOLE);
    let cataloguing = stalled_write(&files.faults, "catalog");
    entering.end();
    until(|| cataloguing.met());
    let left = Arc::new(files.faults.restarted());
    cataloguing.end();
    read_out(&scans);
    drop(engine);
    let Home { folder, clock, .. } = scans.rig.home.clone();
    scans.rig.home = Home::new(&folder, Arc::<Memory>::clone(&left), clock);
    Ok(Remembered { scans, files: left })
}

#[test]
fn what_is_held_and_read_whole_is_let_in_by_the_sync_under_way_also_before_that_has_told_its_words() -> Tested {
    let Remembered { scans, .. } = killed_after_its_last_page_was_read()?;
    let mut chosen = scans.options()?;
    let standard = Arc::clone(&chosen.starter);
    chosen.starter =
        Arc::new(move |name: String, work: Task| if name == "sift-sync-scans" { Ok(()) } else { standard(name, work) });
    let engine = scans.engine_with(chosen)?;
    let held = HeldBack { documents: 1, pages_left: 0 };
    assert_eq!(detail(&engine, "scans")?.pages.told, PagesTold { held, ..PagesTold::default() });
    only(&engine, "scans", Wait::Nothing)?;
    let reading = PagesReading::Underway { finished: 0, pictures_wait: None };
    assert_eq!(detail(&engine, "scans")?.pages.told, PagesTold { held, reading, ..PagesTold::default() });
    Ok(())
}

fn long_scan() -> String {
    let page =
        |content: usize| format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents {content} 0 R >>");
    let drawn = |side: usize, times: usize| {
        let shapes = format!("0.2 0.4 0.8 rg 90 90 {side} 400 re f\n").repeat(times);
        format!("<< /Length {} >>\nstream\n{shapes}\nendstream", shapes.len())
    };
    let kids: Vec<String> = (3..).take(PAGES_OF_A_LONG_SCAN).map(|object| format!("{object} 0 R")).collect();
    let mut objects = vec![
        "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
        format!("<< /Type /Pages /Kids [{}] /Count {PAGES_OF_A_LONG_SCAN} >>", kids.join(" ")),
    ];
    objects.extend((3..).skip(PAGES_OF_A_LONG_SCAN).take(PAGES_OF_A_LONG_SCAN).map(page));
    objects.extend((100..).step_by(10).take(QUICK_PAGES).map(|side| drawn(side, 1)));
    objects.push(drawn(300, SHAPES_THAT_TAKE_LONG));
    pdf_of(objects)
}

#[test]
fn a_stop_while_a_scan_is_drawn_for_the_first_time_keeps_what_was_read_of_it() -> Tested {
    let scans = Scans::new()?;
    let folder = scans.collection("scans", &[])?;
    fs::write(folder.join("long.pdf"), long_scan())?;
    scans.fake.stranger(PageLot::Read(whole("the tide rose at noon")));
    answer_at_most(&scans.fake, 3);
    scans.reader()?;
    let converter = drawing_pdf(&scans)?.converter;
    let opened = || scans.engine_with(Options { converter: converter.clone(), ..scans.options()? });
    let engine = opened()?;
    only(&engine, "scans", Wait::Nothing)?;
    let looks = AtomicUsize::new(0);
    until(|| {
        if looks.fetch_add(1, Ordering::SeqCst).is_multiple_of(LOOKS_A_SECOND) {
            scans.rig.clock.advance(A_SECOND);
        }
        detail(&engine, "scans").is_ok_and(|seen| seen.pages.told.held.pages_left == 6)
    });
    engine.call(&Call::Stop)?;
    read_out(&scans);
    assert_eq!(engine.close(), Ok(LeftUndone::Pages));
    drop(engine);
    assert_eq!(detail(&opened()?, "scans")?.pages.told.held, HeldBack { documents: 1, pages_left: 6 });
    Ok(())
}

struct StoppedBehind {
    scans: Scans,
    engine: Engine,
    writing: Arc<Stall>,
}

fn stopped_with_a_page_read_behind_a_store_that_is_written(
    patience: Duration,
) -> Result<StoppedBehind, Box<dyn Error>> {
    let Remembered { scans, files } = remembered()?;
    scans.collection("scans", &["a.bmp", "b.bmp", "c.bmp"])?;
    for scan in ["a.bmp", "b.bmp", "c.bmp"] {
        scans.hold(scan)?;
    }
    let naps = Naps { patience, ..Naps::default() };
    let engine = scans.engine_with(Options { naps, look: LOOKED_SOON, ..scans.options()? })?;
    only(&engine, "scans", Wait::Meaning)?;
    assert_eq!(scans.fake.asked(3).len(), 3);
    let writing = stalled_write(&files.faults, "pages-");
    scans.answer_all(&["a.bmp"])?;
    until(|| writing.met());
    scans.answer_all(&["b.bmp"])?;
    until(|| {
        scans.rig.clock.advance(A_SECOND);
        detail(&engine, "scans").is_ok_and(|seen| seen.pages.told.held.pages_left == 1)
    });
    engine.call(&Call::Stop)?;
    Ok(StoppedBehind { scans, engine, writing })
}

#[test]
fn a_stop_waits_for_a_store_that_is_slow_to_take_what_was_read() -> Tested {
    let patient = Naps::default().patience;
    let StoppedBehind { scans, engine, writing } = stopped_with_a_page_read_behind_a_store_that_is_written(patient)?;
    let (closed, closing) = channel();
    let (while_it_writes, after_it) = scope(|scope| {
        let engine = &engine;
        scope.spawn(move || closed.send(engine.close()));
        let while_it_writes = closing.recv_timeout(SLOWER_THAN_THREADS_END);
        writing.end();
        (while_it_writes, closing.recv())
    });
    assert_eq!((while_it_writes, after_it?), (Err(RecvTimeoutError::Timeout), Ok(LeftUndone::Pages)));
    read_out(&scans);
    drop(engine);
    assert_eq!(detail(&scans.engine()?, "scans")?.pages.told.held.pages_left, 1);
    Ok(())
}

#[test]
fn a_stop_gives_up_a_sync_whose_store_takes_nothing_any_more() -> Tested {
    let StoppedBehind { scans, engine, writing } =
        stopped_with_a_page_read_behind_a_store_that_is_written(SOON_GIVEN_UP)?;
    assert_ne!(engine.close(), Ok(LeftUndone::Nothing));
    writing.end();
    read_out(&scans);
    Ok(())
}
