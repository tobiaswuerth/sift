use std::path::PathBuf;
use std::time::Duration;

use sift_core::time::Deadline;
use sift_encode::WorkerFault;
use sift_engine::fault::Fault;
use sift_model::package::{Package, Trust};
use sift_search::refusal::Refusal;
use sift_store::disk::Disk;
use sift_store::failure::Failure;

use crate::rig::{Rig, Tested};

fn path() -> PathBuf {
    PathBuf::from("some/where")
}

#[test]
fn a_store_failure_that_refuses_is_refused_and_any_other_failed() {
    let refusing = Failure::Refused { path: path(), reason: "it is no store".to_owned() };
    assert_eq!(Fault::from(refusing), Fault::Refused(format!("{}: it is no store", path().display())));
    for failure in [
        Failure::Missing(path()),
        Failure::Exists(path()),
        Failure::Owned(path()),
        Failure::Late(path()),
        Failure::Damaged(path()),
    ] {
        let said = failure.to_string();
        assert_eq!(Fault::from(failure), Fault::Failed(said));
    }
}

#[test]
fn a_worker_fault_is_a_failure_with_its_words() {
    let ended = Fault::from(WorkerFault::Ended("the model worker ended".to_owned()));
    assert_eq!(ended, Fault::Failed("the model worker ended".to_owned()));
    let unreached = Fault::from(WorkerFault::Unreachable("no agent listens".to_owned()));
    assert_eq!(unreached, Fault::Unreachable("no agent listens".to_owned()));
    assert_eq!(Fault::from(WorkerFault::Crowded), Fault::Failed(sift_encode::CROWDED.to_owned()));
}

#[test]
fn a_search_refusal_is_the_callers_except_a_store_failure_which_keeps_its_kind() {
    let pointer = Fault::from(Refusal::Pointer("x".to_owned()));
    assert_eq!(
        pointer,
        Fault::Misasked(
            "`x` is not an address: write it as collection/path or collection/path#key, adding :first-last for lines"
                .to_owned()
        )
    );
    let owned = Fault::from(Refusal::Store(Failure::Owned(path())));
    assert!(matches!(owned, Fault::Failed(_)), "{owned:?}");
    let refusing = Fault::from(Refusal::Store(Failure::Refused { path: path(), reason: "no".to_owned() }));
    assert!(matches!(refusing, Fault::Refused(_)), "{refusing:?}");
}

#[test]
fn an_unfit_model_folder_is_refused() -> Tested {
    let rig = Rig::new()?;
    let clock: std::sync::Arc<dyn sift_core::time::Clock> =
        std::sync::Arc::<sift_testkit::clock::Still>::clone(&rig.clock);
    let deadline = Deadline::within(clock.as_ref(), Duration::from_secs(5));
    let unfit = Package::open(&Disk::from(clock), &rig.dir.path().join("no-model"), Trust::Contents, deadline)
        .err()
        .ok_or("unfit")?;
    let fault = Fault::from(unfit);
    assert!(matches!(&fault, Fault::Refused(reason) if reason.contains("no-model")), "{fault:?}");
    Ok(())
}

#[test]
fn a_fault_shows_its_reason_and_names_the_place_it_happened_at() {
    let kinds = [
        Fault::Misasked("no query".to_owned()),
        Fault::refused("too long"),
        Fault::failed("disk full"),
        Fault::Unreachable("no route".to_owned()),
    ];
    let shown: Vec<String> = kinds.iter().map(ToString::to_string).collect();
    assert_eq!(shown, ["no query", "too long", "disk full", "no route"]);
    let placed: Vec<Fault> = kinds.into_iter().map(|fault| fault.at("home")).collect();
    assert_eq!(
        placed,
        [
            Fault::Misasked("home: no query".to_owned()),
            Fault::Refused("home: too long".to_owned()),
            Fault::Failed("home: disk full".to_owned()),
            Fault::Unreachable("home: no route".to_owned()),
        ]
    );
}
