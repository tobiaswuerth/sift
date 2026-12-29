use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sift_agent::rechecking::ChecksKept;
use sift_core::hash::ContentHash;
use sift_core::held::locked;
use sift_core::time::Clock;
use sift_model::checks::CheckRecords;
use sift_model::formula::RECIPE_FILE;
use sift_proto::agent::{AgentTold, HostingStands};
use sift_proto::asks::EngineAsk;
use sift_proto::worker::VERSION;
use sift_store::failure::Failure;
use sift_store::files::Files;
use sift_testkit::clock::{Still, until};
use sift_testkit::memory::{Memory, fail_a_read, refuse_a_removal};

use crate::piped::{Engine, Served, Setting, TOKEN, assert_hello_and_load, package_used, served_as, sought, usual};

const RECORDS: &str = "checks";
const DAYS: Duration = Duration::from_hours(48);
const MOST_ASKS: usize = 10_000;

struct Recorded {
    files: Arc<Memory>,
    record: PathBuf,
    told: Arc<Mutex<Vec<Failure>>>,
}

fn recorded(text: &str) -> Result<Recorded, Failure> {
    let folder = package_used().folder;
    let record = Path::new(RECORDS).join(format!("{}.check", ContentHash::of(folder.as_bytes())));
    let clock: Arc<dyn Clock> = Arc::new(Still::default());
    let files = Arc::new(Memory::from(clock));
    files.write(&record, text.as_bytes())?;
    files.write(&Path::new(&folder).join(RECIPE_FILE), b"other")?;
    Ok(Recorded { files, record, told: Arc::default() })
}

impl Recorded {
    fn served(&self) -> Served {
        let told = Arc::clone(&self.told);
        let records = CheckRecords {
            folder: PathBuf::from(RECORDS),
            calendar: Arc::new(|| DAYS),
            told: Box::new(move |_place, failure| locked(&told).push(failure.clone())),
        };
        let files: Arc<dyn Files> = Arc::<Memory>::clone(&self.files);
        served_as(Setting { checks: Some(ChecksKept { records: Arc::new(records), files }), ..usual() })
    }

    fn gone(&self) -> bool {
        self.files.length(&self.record).is_err()
    }
}

fn greeted(served: &Served) -> io::Result<Engine> {
    let mut engine = served.greeted(VERSION, TOKEN)?;
    assert!(matches!(engine.told(), Some(AgentTold::Joined { .. })));
    Ok(engine)
}

fn altered_told(engine: &mut Engine) -> bool {
    engine.ask(&EngineAsk::Status);
    while let Some(told) = engine.told() {
        let AgentTold::State(state) = told else { continue };
        let altered = |why: &str| why.starts_with("the package folder is named ") && why.contains("was changed");
        return state.hostings.iter().any(|one| one.stands == HostingStands::Awaited && altered(&one.why));
    }
    false
}

#[test]
fn a_package_altered_since_its_check_is_found_beside_the_work_and_told_and_no_longer_trusted()
-> Result<(), Box<dyn std::error::Error>> {
    let folder = package_used().folder;
    let whole = ContentHash::of(b"what it held");
    let kept = recorded(&format!("{folder}\n{whole}\n5 0 {RECIPE_FILE}\n"))?;
    let served = kept.served();
    let mut engine = greeted(&served)?;
    engine.ask(&EngineAsk::Uses { model: 7, package: package_used(), beside: None });
    until(|| kept.gone());
    assert!((0..MOST_ASKS).any(|_| altered_told(&mut engine)), "no status told that the package was altered");
    assert_eq!(*locked(&kept.told), []);
    served.close(engine, None);
    Ok(())
}

#[test]
fn a_worker_that_ends_amid_a_load_takes_the_record_of_that_packages_check_with_it()
-> Result<(), Box<dyn std::error::Error>> {
    let denied = Failure::Denied(PathBuf::from("the record"));
    for refusal in [None, Some(denied)] {
        let kept = recorded("no record")?;
        let name = kept.record.file_name().unwrap_or_default().to_string_lossy().into_owned();
        if let Some(why) = refusal.clone() {
            refuse_a_removal(&kept.files.faults, &name, why);
        }
        let served = kept.served();
        let mut engine = greeted(&served)?;
        sought(&mut engine);
        let mut worker = served.peers.recv()?;
        assert_hello_and_load(&mut worker);
        assert!(!kept.gone());
        drop(worker);
        until(|| kept.gone() || !locked(&kept.told).is_empty());
        assert_eq!(*locked(&kept.told), Vec::from_iter(refusal));
        served.close(engine, None);
    }
    Ok(())
}

#[test]
fn records_that_cannot_be_read_are_told_and_a_check_that_was_cut_off_is_not() -> Result<(), Box<dyn std::error::Error>>
{
    let place = PathBuf::from("the record");
    for (met, said) in [(Failure::Denied(place.clone()), 1), (Failure::Late(place), 0)] {
        let kept = recorded("no record")?;
        let name = kept.record.file_name().unwrap_or_default().to_string_lossy().into_owned();
        fail_a_read(&kept.files.faults, &name, met);
        let served = kept.served();
        let engine = greeted(&served)?;
        served.join_first("sift-agent-recheck");
        assert_eq!(locked(&kept.told).len(), said);
        served.close(engine, None);
    }
    Ok(())
}
