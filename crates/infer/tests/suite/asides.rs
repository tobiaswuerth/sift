use std::io::{self, Write};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sift_core::held::locked;
use sift_core::time::Clock;
use sift_infer::session::padding::RowsShape;
use sift_infer::session::shapes_met::{AsideTold, MOST_SHAPES_MET, ShapesMet, StandsAside};
use sift_infer::work::aside::TurnAside;
use sift_infer::work::serving::NewsOut;
use sift_proto::stream::receive;
use sift_proto::worker::{ModelForm, WorkerNews};
use sift_testkit::clock::Still;
use sift_testkit::runtime::shared;
use sift_testkit::tiny::TinyModel;

use crate::Tested;
use crate::rig::model;

#[derive(Default)]
pub(crate) struct Counted {
    aside: AtomicU32,
    back: AtomicU32,
}

impl StandsAside for Counted {
    fn aside(&self) {
        self.aside.fetch_add(1, Ordering::SeqCst);
    }

    fn back(&self) {
        self.back.fetch_add(1, Ordering::SeqCst);
    }
}

impl Counted {
    pub(crate) fn attend(self: &Arc<Self>, told: &AsideTold) {
        let to: Arc<dyn StandsAside> = Arc::<Self>::clone(self);
        told.attend(&to);
    }

    pub(crate) fn told(&self) -> [u32; 2] {
        [self.aside.load(Ordering::SeqCst), self.back.load(Ordering::SeqCst)]
    }
}

struct Watched {
    met: ShapesMet,
    told: AsideTold,
    counted: Arc<Counted>,
}

impl Watched {
    fn new() -> Self {
        let told = AsideTold::default();
        Self { met: ShapesMet::new(told.clone()), told, counted: Arc::default() }
    }

    fn attended() -> Self {
        let watched = Self::new();
        watched.attend();
        watched
    }

    fn attend(&self) {
        self.counted.attend(&self.told);
    }

    fn run(&mut self, side: i64) -> Result<[u32; 2], String> {
        let counted = Arc::clone(&self.counted);
        self.met.run(vec![4, side], || Ok(counted.told()))
    }
}

#[test]
fn a_call_stands_aside_while_it_runs_at_a_shape_it_has_not_met_and_at_no_other() -> Result<(), String> {
    let mut watched = Watched::attended();
    assert_eq!(watched.run(128)?, [1, 0]);
    assert_eq!(watched.run(128)?, [1, 1]);
    assert_eq!(watched.run(256)?, [2, 1]);
    assert_eq!(watched.run(128)?, [2, 2]);
    Ok(())
}

#[test]
fn what_is_met_before_anyone_is_told_is_known_and_is_not_told_later() -> Result<(), String> {
    let mut watched = Watched::new();
    watched.run(128)?;
    watched.attend();
    assert_eq!(watched.run(128)?, [0, 0]);
    assert_eq!(watched.run(256)?, [1, 0]);
    Ok(())
}

#[test]
fn a_call_that_fails_comes_back_and_its_shape_is_not_taken_as_met() -> Result<(), String> {
    let mut watched = Watched::attended();
    let failed: Result<(), &str> = watched.met.run(vec![4, 128], || Err("no room"));
    assert_eq!((failed, watched.counted.told()), (Err("no room"), [1, 1]));
    assert_eq!(watched.run(128)?, [2, 1]);
    Ok(())
}

#[test]
fn the_shapes_met_are_forgotten_all_at_once_when_they_are_too_many() -> Result<(), String> {
    let mut watched = Watched::attended();
    for side in 0..4_096 {
        watched.run(side)?;
    }
    assert_eq!((MOST_SHAPES_MET, watched.run(0)?), (4_096, [4_096, 4_096]));
    watched.run(5_000)?;
    assert_eq!(watched.run(5_000)?, [4_097, 4_097]);
    assert_eq!(watched.run(0)?, [4_098, 4_097]);
    Ok(())
}

#[test]
fn a_session_that_met_a_length_ahead_stands_aside_at_no_row_of_that_length() -> Tested {
    let ((_folder, package, _), watched) = (model(TinyModel::Qwen3)?, Watched::new());
    let mut session = shared()?.telling(&watched.told).processor(&package)?;
    watched.attend();
    for tokens in [17, 23] {
        session.meet(RowsShape { rows: 1, tokens })?;
    }
    for tokens in [17, 23, 17] {
        session.embed(&[vec![1; tokens]])?;
    }
    assert_eq!(watched.counted.told(), [2, 2]);
    session.embed(&[vec![1; 19]])?;
    session.embed(&[vec![1; 17], vec![1; 17]])?;
    assert_eq!(watched.counted.told(), [4, 4]);
    Ok(())
}

#[derive(Clone, Default)]
struct Written(Arc<Mutex<Vec<u8>>>);

impl Written {
    fn told(&self) -> io::Result<Vec<WorkerNews>> {
        let bytes = locked(&self.0).clone();
        let mut from = bytes.as_slice();
        std::iter::from_fn(|| receive(&mut from).transpose()).collect()
    }
}

impl Write for Written {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        locked(&self.0).write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

struct Gone;

impl Write for Gone {
    fn write(&mut self, _buf: &[u8]) -> io::Result<usize> {
        Err(io::ErrorKind::BrokenPipe.into())
    }

    fn flush(&mut self) -> io::Result<()> {
        Err(io::ErrorKind::BrokenPipe.into())
    }
}

fn standing(to: Box<dyn Write + Send>, clock: &Arc<Still>) -> TurnAside {
    let clock: Arc<dyn Clock> = Arc::<Still>::clone(clock);
    TurnAside::new(Arc::new(NewsOut::new(to)), clock)
}

#[test]
fn a_turn_tells_when_it_stands_aside_and_when_it_is_back_and_counts_the_time_between() -> Tested {
    let (written, clock) = (Written::default(), Arc::new(Still::default()));
    let turn = standing(Box::new(written.clone()), &clock);
    turn.aside();
    turn.back();
    assert_eq!(locked(&written.0).len(), 0);
    let once = [WorkerNews::Aside { model: 7 }, WorkerNews::Back];
    turn.begin(6);
    turn.begin(7);
    for seconds in [2, 3] {
        clock.advance(Duration::from_secs(10));
        turn.aside();
        clock.advance(Duration::from_secs(seconds));
        turn.back();
    }
    assert_eq!(turn.end()?, Duration::from_secs(5));
    turn.begin(8);
    assert_eq!(turn.end()?, Duration::ZERO);
    assert_eq!(written.told()?, [once.clone(), once].concat());
    Ok(())
}

#[test]
fn only_a_model_that_a_provider_prepared_stands_aside() -> Tested {
    let folder = String::from("engines");
    let prepared = ModelForm::Prepared { folder: folder.clone(), device: String::from("one card") };
    let told = [WorkerNews::Aside { model: 7 }, WorkerNews::Back];
    let forms = [(ModelForm::Engine { folder }, &[][..]), (ModelForm::Graph { threads: 4 }, &[]), (prepared, &told)];
    for (form, wanted) in forms {
        let (written, mut watched) = (Written::default(), Watched::new());
        let turn = Arc::new(standing(Box::new(written.clone()), &Arc::new(Still::default())));
        turn.attend(&form, &watched.told);
        turn.begin(7);
        watched.run(128)?;
        turn.end()?;
        assert_eq!(written.told()?, wanted, "{form:?}");
    }
    Ok(())
}

#[test]
fn an_agent_that_is_gone_while_a_turn_stands_aside_is_found_at_the_end_of_the_turn() {
    let turn = standing(Box::new(Gone), &Arc::new(Still::default()));
    turn.begin(7);
    turn.aside();
    turn.back();
    assert_eq!(turn.end().map_err(|error| error.kind()), Err(io::ErrorKind::BrokenPipe));
    assert_eq!(turn.end().map_err(|error| error.kind()), Ok(Duration::ZERO));
}
