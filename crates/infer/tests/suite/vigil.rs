use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sift_core::held::locked;
use sift_core::time::Clock;
use sift_infer::loaded::Loaded;
use sift_infer::tether::{CutOff, RUNNING, Vigil, Watch, WayOut};
use sift_model::libraries::ModelRoute;
use sift_testkit::clock::{Still, Ticking};
use sift_testkit::latch::Latch;
use sift_testkit::stuck::stuck_on;
use sift_testkit::tiny::{TinyModel, id, packaged};

use crate::Tested;
use crate::rig::{model, packed_open};
use crate::session::runtime;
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
    let kept = kept_with(vigil.watch(), WayOut { leave: |_code| Ok(()), ..ENDING });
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
fn a_loaded_model_is_not_ended_however_long_nobody_asks_it_after_a_run() -> Tested {
    let (_folder, _package, loaded) = model(TinyModel::ModernBert)?;
    let watched = Arc::new(Watched::default());
    let clock: Arc<dyn Clock> = Arc::<Watched>::clone(&watched);
    let vigil = Vigil::begin(&clock);
    let watch = vigil.watch();
    let loaded = loaded.watched(vigil);
    let keeping = std::thread::spawn(move || kept(watch));
    assert_eq!(loaded.embed(&[vec![1, 2, 3]])?.len(), 16);
    assert!(watched.turned(RUNNING.saturating_add(A_MINUTE)));
    drop(loaded);
    let kept = keeping.join().map_err(|_broke| "the watch broke off")?;
    assert_eq!((kept.end, kept.log), (None, String::new()));
    Ok(())
}

#[test]
fn a_watch_whose_work_is_over_ends_even_where_a_run_ends_later() {
    let still: Arc<dyn Clock> = Arc::new(Still::default());
    let vigil = Vigil::begin(&still);
    let (running, watch, ended) = (vigil.running(), vigil.watch(), Arc::new(Latch::default()));
    drop(vigil);
    drop(running);
    let told = Arc::clone(&ended);
    std::thread::spawn(move || {
        let kept = kept(watch);
        assert_eq!((kept.end, kept.log), (None, String::new()));
        told.release();
    });
    assert!(!ended.closed_after(Duration::from_secs(5)));
}

#[test]
fn a_loaded_model_that_hangs_in_a_run_ends_the_program() -> Tested {
    let folder = tempfile::tempdir()?;
    let stuck = stuck_on(&packaged(folder.path(), TinyModel::ModernBert)?, "quartz")?;
    let vigil = Vigil::begin(&a_clock_that_ticks_minutes());
    let watch = vigil.watch();
    let loaded = Loaded::load(&packed_open(&stuck)?, runtime()?, ModelRoute::Cpu)?.watched(vigil);
    let word = id("quartz").ok_or("a word")?;
    std::thread::spawn(move || loaded.embed(&[vec![word]]).is_ok());
    let (ended, told) = (Arc::new(Latch::default()), Arc::new(Mutex::new(None)));
    let (ending, telling) = (Arc::clone(&ended), Arc::clone(&told));
    std::thread::spawn(move || {
        *locked(&telling) = Some(kept(watch));
        ending.release();
    });
    assert!(!ended.closed_after(Duration::from_secs(5)));
    assert_cut(locked(&told).as_ref().ok_or("an end")?, "a run of the model did not come to an end");
    Ok(())
}

#[test]
fn a_model_that_is_not_packed_within_thirty_five_minutes_ends_the_program_and_says_so() {
    let vigil = Vigil::packing(&a_clock_that_ticks_minutes());
    let kept = kept(vigil.watch());
    drop(vigil);
    let said = "sift-model: the model was not packed within 35 min: the program ends without it";
    assert_eq!((kept.end.as_deref(), kept.log), (Some(CUT), format!("{said}\n{REFUSED}")));
}
