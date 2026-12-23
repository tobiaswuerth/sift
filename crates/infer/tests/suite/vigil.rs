use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

use sift_core::time::Clock;
use sift_infer::tether::{CutOff, RUNNING, Vigil, Watch};
use sift_testkit::clock::Counting;
use sift_testkit::tiny::{Pooled, TinyModel};

use crate::Tested;
use crate::rig::model;
use crate::tether::{CUT, ENDING, LEAST, REFUSED, Watched};

struct Kept {
    end: Option<String>,
    log: String,
}

fn kept(watch: Watch) -> Kept {
    let mut log = Vec::new();
    let cutting = CutOff { log: &mut log, ending: ENDING };
    let end = catch_unwind(AssertUnwindSafe(|| watch.keep(cutting)))
        .err()
        .map(|how| how.downcast_ref::<&str>().copied().unwrap_or("another end").to_owned());
    Kept { end, log: String::from_utf8_lossy(&log).into_owned() }
}

#[test]
fn a_run_that_does_not_end_within_ten_minutes_ends_the_program_and_says_so() {
    let watched = Arc::new(Watched::default());
    let clock: Arc<dyn Clock> = Arc::<Watched>::clone(&watched);
    let vigil = Vigil::begin(&clock);
    let running = vigil.running();
    watched.still.advance(RUNNING);
    let kept = kept(vigil.watch());
    drop(running);
    assert_eq!(kept.end.as_deref(), Some(CUT));
    let said = "sift-model: a run of the model did not come to an end within 10 min: the program ends without it";
    assert_eq!(kept.log, format!("{said}\n{REFUSED}"));
}

#[test]
fn neither_a_run_just_within_its_time_nor_a_model_nobody_asks_is_ended() -> Tested {
    let watched = Arc::new(Watched::default());
    let clock: Arc<dyn Clock> = Arc::<Watched>::clone(&watched);
    let vigil = Vigil::begin(&clock);
    let first = vigil.running();
    let watch = vigil.watch();
    let keeping = std::thread::spawn(move || kept(watch));
    assert!(watched.turned(RUNNING.saturating_sub(LEAST)));
    drop(first);
    watched.still.advance(RUNNING.saturating_mul(100));
    drop(vigil.running());
    drop(vigil);
    let kept = keeping.join().map_err(|_broke| "the watch broke off")?;
    assert_eq!((kept.end, kept.log), (None, String::new()));
    Ok(())
}

#[test]
fn a_loaded_model_tells_its_watch_when_each_run_begins_and_ends() -> Tested {
    let (_folder, _package, loaded) = model(TinyModel::Bert, Pooled::Mean)?;
    let counting = Arc::new(Counting::default());
    let clock: Arc<dyn Clock> = Arc::<Counting>::clone(&counting);
    let watched = loaded.watched(Vigil::begin(&clock));
    let mut reads = vec![counting.reads()];
    for _ in 0..2 {
        assert_eq!(watched.embed(&[vec![1, 2, 3]])?.len(), 16);
        reads.push(counting.reads());
    }
    assert_eq!(reads, [1, 3, 5]);
    Ok(())
}
