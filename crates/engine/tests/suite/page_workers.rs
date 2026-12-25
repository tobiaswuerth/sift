use std::error::Error;
use std::net::TcpListener;
use std::sync::atomic::Ordering;

use sift_core::hash::ContentHash;
use sift_engine::call::Wait;
use sift_engine::config::{Config, WorkerAt};
use sift_engine::engine::Engine;
use sift_engine::reply::{ModelStatus, PagesReading, PagesWaiting};
use sift_model::reading_folder::ReadingFolder;
use sift_testkit::far_reader::{WRONG_TOKEN, listening};
use sift_testkit::listen::Acceptor;
use sift_testkit::reader::{PageLot, become_folder, page_name, whole};
use sift_testkit::vouched::{hang_up_on, papers_in};
use sift_testkit::worker::Serving;

use crate::page_places::found;
use crate::rig::{Tested, status};
use crate::scans::{Scans, detail, folder_of, only, text_of};

const TOKEN: &str = "tok";

struct Elsewhere {
    scans: Scans,
    served: Acceptor,
    model: ReadingFolder,
}

fn at(address: &str) -> Result<WorkerAt, Box<dyn Error>> {
    Ok(WorkerAt::parse(&format!("{TOKEN}@{address}"))?)
}

fn elsewhere(files: &[&str]) -> Result<Elsewhere, Box<dyn Error>> {
    let scans = Scans::new()?;
    scans.collection("scans", files)?;
    let (model, served) = (folder_of(&scans, "one")?, listening(&scans.fake, TOKEN)?);
    become_folder(&scans.fake, &model);
    let (worker, certificate) = (at(&served.address)?, papers_in(scans.rig.dir.path())?.certificate);
    scans.rig.configure(|config| {
        (config.reader_worker, config.reader_certificate) = (Some(worker), Some(certificate));
    })?;
    Ok(Elsewhere { scans, served, model })
}

#[test]
fn a_scan_is_read_by_the_reading_model_of_another_machine_and_none_is_started_here() -> Tested {
    let Elsewhere { scans, served, .. } = elsewhere(&["a.bmp", "b.bmp"])?;
    let engine = scans.engine()?;
    let synced = only(&engine, "scans", Wait::Pages)?;
    assert_eq!((synced.fault, synced.pages), (None, PagesWaiting::default()));
    assert_eq!(status(&engine)?.reader, ModelStatus::Ready { device: "cpu".to_owned(), note: None });
    assert_eq!(scans.started.load(Ordering::SeqCst), 0);
    assert_eq!(found(&engine, "text")?.len(), 2);
    drop(served);
    Ok(())
}

fn left(engine: &Engine) -> Result<String, Box<dyn Error>> {
    only(engine, "scans", Wait::Pages)?;
    let pages = detail(engine, "scans")?.pages;
    assert_eq!((pages.waiting.pages, pages.refused), (1, 0));
    let PagesReading::Ended(why) = pages.waiting.reading else { return Err("a reason".into()) };
    Ok(why)
}

#[test]
fn pages_wait_with_the_reason_while_the_worker_elsewhere_does_not_serve_them_and_are_read_once_it_does() -> Tested {
    let Elsewhere { scans, served, model } = elsewhere(&["a.bmp"])?;
    let good = scans.rig.home.read()?;
    let engine = scans.engine()?;
    let absent = TcpListener::bind("127.0.0.1:0")?;
    let nobody = at(&absent.local_addr()?.to_string())?;
    hang_up_on(absent, 8);
    let encoding = Serving::start(model.name(), TOKEN, "key")?;
    let stranger = WorkerAt::parse(&format!("other@{}", served.address))?;
    let cases: [(Config, &str); 4] = [
        (Config { reader_certificate: None, ..good.clone() }, "is not vouched for by a trusted one (UnknownIssuer)"),
        (Config { reader_worker: Some(stranger), ..good.clone() }, WRONG_TOKEN),
        (Config { reader_worker: Some(nobody), ..good.clone() }, "was not greeted over TLS"),
        (
            Config { reader_worker: Some(at(&encoding.address)?), ..good.clone() },
            "the worker's model reads no pages: start it with the package of a reading model",
        ),
    ];
    for (config, reason) in cases {
        scans.rig.configure(|held| *held = config)?;
        let why = left(&engine)?;
        assert!(why.contains(reason), "{why}");
    }
    scans.fake.become_model(ContentHash::of(b"another reading model"));
    scans.rig.configure(|held| *held = good)?;
    let why = left(&engine)?;
    assert!(why.contains("another model"), "{why}");
    become_folder(&scans.fake, &model);
    assert_eq!(only(&engine, "scans", Wait::Pages)?.pages, PagesWaiting::default());
    assert_eq!(scans.started.load(Ordering::SeqCst), 0);
    Ok(())
}

#[test]
fn a_worker_elsewhere_that_runs_other_packages_beside_the_same_reading_model_is_refused_and_told() -> Tested {
    let Elsewhere { scans, served, model } = elsewhere(&["a.bmp"])?;
    scans.fake.become_model(model.name());
    let engine = scans.engine()?;
    let why = left(&engine)?;
    let told = "the worker runs other packages beside the reading model than the folder here holds (there: cpu; here: \
                reading, layout): give both machines the same folder, and name every package of it when the worker is \
                started";
    assert!(why.contains(told), "{why}");
    let ModelStatus::Failed(shown) = status(&engine)?.reader else { return Err("a reader that failed".into()) };
    assert!(shown.contains(told), "{shown}");
    assert_eq!(scans.fake.asked(0), Vec::<String>::new());
    become_folder(&scans.fake, &model);
    assert_eq!(only(&engine, "scans", Wait::Pages)?.pages, PagesWaiting::default());
    drop(served);
    Ok(())
}

#[test]
fn a_page_whose_worker_elsewhere_ended_is_read_again_by_the_one_that_answers_next() -> Tested {
    let Elsewhere { scans, served, .. } = elsewhere(&["a.bmp"])?;
    scans.lot("a.bmp", PageLot::EndsOnce(whole(&text_of("a.bmp"))))?;
    let engine = scans.engine()?;
    assert_eq!(only(&engine, "scans", Wait::Pages)?.pages, PagesWaiting::default());
    let page = page_name("a.bmp", 1);
    assert_eq!((scans.fake.asked(2), detail(&engine, "scans")?.pages.refused), (vec![page.clone(), page], 0));
    drop(served);
    Ok(())
}
