use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

use sift_core::time::Clock;
use sift_infer::tether::{CutOff, RUNNING, Vigil, Watch, WayOut};
use sift_testkit::clock::{Counting, Ticking};
use sift_testkit::tiny::TinyModel;

use crate::Tested;
use crate::rig::model;
use crate::tether::{A_MINUTE, A_NIGHT, CUT, ENDING, LEAST, REFUSED, Watched};

struct Kept {
    end: Option<String>,
    log: String,
}

fn kept(watch: Watch) -> Kept {
    kept_with(watch, ENDING)
}

fn kept_with(watch: Watch, ending: WayOut) -> Kept {
    let mut log = Vec::new();
    let cutting = CutOff { log: &mut log, ending };
    let end = catch_unwind(AssertUnwindSafe(|| watch.keep(cutting)))
        .err()
        .map(|how| how.downcast_ref::<&str>().copied().unwrap_or("another end").to_owned());
    Kept { end, log: String::from_utf8_lossy(&log).into_owned() }
}

fn a_clock_that_ticks_minutes() -> Arc<dyn Clock> {
    let ticking = Ticking::default();
    ticking.tick(A_MINUTE);
    Arc::new(ticking)
}

fn assert_cut(kept: &Kept, said: &str) {
    assert_eq!(kept.end.as_deref(), Some(CUT));
    assert_eq!(kept.log, format!("sift-model: {said} within 10 min: the program ends without it\n{REFUSED}"));
}

#[test]
fn a_run_that_does_not_end_within_ten_minutes_ends_the_program_and_says_so() {
    let vigil = Vigil::begin(&a_clock_that_ticks_minutes());
    let running = vigil.running();
    let kept = kept(vigil.watch());
    drop(running);
    assert_cut(&kept, "a run of the model did not come to an end");
}

#[test]
fn a_model_that_is_not_loaded_within_ten_minutes_ends_the_program_and_says_so() {
    let vigil = Vigil::begin(&a_clock_that_ticks_minutes());
    let kept = kept(vigil.watch());
    drop(vigil);
    assert_cut(&kept, "the model was not loaded");
}

#[test]
fn a_program_that_is_still_there_after_the_system_took_its_end_breaks_off_without_another_word() {
    let vigil = Vigil::begin(&a_clock_that_ticks_minutes());
    let kept = kept_with(vigil.watch(), WayOut { leave: || Ok(()), ..ENDING });
    drop(vigil);
    let said = "sift-model: the model was not loaded within 10 min: the program ends without it\n";
    assert_eq!((kept.end.as_deref(), kept.log.as_str()), (Some(CUT), said));
}

#[test]
fn a_machine_that_sleeps_through_a_run_does_not_end_the_program() -> Tested {
    let watched = Arc::new(Watched::default());
    let clock: Arc<dyn Clock> = Arc::<Watched>::clone(&watched);
    let vigil = Vigil::begin(&clock);
    let running = vigil.running();
    let watch = vigil.watch();
    let keeping = std::thread::spawn(move || kept(watch));
    assert!(watched.slept(A_NIGHT));
    drop(running);
    drop(vigil);
    let kept = keeping.join().map_err(|_broke| "the watch broke off")?;
    assert_eq!((kept.end, kept.log), (None, String::new()));
    Ok(())
}

#[test]
fn a_run_just_within_its_time_is_not_ended() -> Tested {
    let watched = Arc::new(Watched::default());
    let clock: Arc<dyn Clock> = Arc::<Watched>::clone(&watched);
    let vigil = Vigil::begin(&clock);
    let running = vigil.running();
    let watch = vigil.watch();
    let keeping = std::thread::spawn(move || kept(watch));
    assert!(watched.turned(RUNNING.saturating_sub(LEAST)));
    drop(running);
    drop(vigil);
    let kept = keeping.join().map_err(|_broke| "the watch broke off")?;
    assert_eq!((kept.end, kept.log), (None, String::new()));
    Ok(())
}

#[test]
fn a_model_nobody_asks_for_longer_than_a_run_may_take_is_not_ended_and_runs_again() -> Tested {
    let watched = Arc::new(Watched::default());
    let clock: Arc<dyn Clock> = Arc::<Watched>::clone(&watched);
    let vigil = Vigil::begin(&clock);
    let watch = vigil.watch();
    let keeping = std::thread::spawn(move || kept(watch));
    drop(vigil.running());
    assert!(watched.turned(RUNNING.saturating_add(A_MINUTE)));
    drop(vigil.running());
    drop(vigil);
    let kept = keeping.join().map_err(|_broke| "the watch broke off")?;
    assert_eq!((kept.end, kept.log), (None, String::new()));
    Ok(())
}

#[test]
fn a_loaded_model_tells_its_watch_when_each_run_begins_and_ends() -> Tested {
    let (_folder, _package, loaded) = model(TinyModel::ModernBert)?;
    let counting = Arc::new(Counting::default());
    let clock: Arc<dyn Clock> = Arc::<Counting>::clone(&counting);
    let watched = loaded.watched(Vigil::begin(&clock));
    let mut reads = vec![counting.reads()];
    for _ in 0..2 {
        assert_eq!(watched.embed(&[vec![1, 2, 3]])?.len(), 16);
        reads.push(counting.reads());
    }
    assert_eq!(reads, [2, 4, 6]);
    Ok(())
}
