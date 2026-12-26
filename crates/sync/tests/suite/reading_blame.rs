use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::scope;
use std::time::Duration;

use sift_core::held::locked;
use sift_core::time::Clock;
use sift_sync::PagesReport;
use sift_testkit::clock::{Still, until};
use sift_testkit::reader::PageLot;

use crate::nested::Tested;
use crate::reading_ends::{begun, ended, held_at};
use crate::reading_rig::{ReadingRig, pages_of, texts_of};

const TELLS: usize = 6;

pub(crate) struct Watched {
    pub(crate) rig: ReadingRig,
    still: Arc<Still>,
}

impl Watched {
    pub(crate) fn holding(pages: u32, holding: &[u32]) -> Tested<Self> {
        let still = Arc::new(Still::default());
        let clock: Arc<dyn Clock> = Arc::<Still>::clone(&still);
        Ok(Self { rig: held_at(2, clock, pages, holding)?, still })
    }

    fn assert_asked(&self, numbers: &[u32]) {
        assert_eq!(self.rig.line.fake().asked(numbers.len()), pages_of("a.aa", numbers.iter().copied()));
    }

    pub(crate) fn look_on(&self) {
        for _ in 0..TELLS {
            let told = locked(&self.rig.heard).len();
            self.still.advance(Duration::from_secs(1));
            until(|| locked(&self.rig.heard).len() > told);
        }
    }
}

#[test]
fn a_page_that_ended_the_model_twice_waits_until_no_other_page_is_at_the_model() -> Tested {
    let watched = Watched::holding(3, &[1, 2, 3])?;
    let rig = &watched.rig;
    let told = scope(|scope| {
        let reading = begun(scope, rig);
        watched.assert_asked(&[1, 2]);
        until(|| rig.drawer.given() == 3);
        rig.lot("a.aa", 1, PageLot::Ends).map_err(|failure| failure.to_string())?;
        rig.line.fake().end();
        watched.assert_asked(&[1, 2, 3, 1, 2, 3]);
        rig.line.fake().let_go("a.aa", 2);
        watched.look_on();
        rig.line.fake().let_go("a.aa", 3);
        ended(reading)
    })?;
    assert_eq!(told, PagesReport { read: 2, refused: 1, ..PagesReport::default() });
    watched.assert_asked(&[1, 2, 3, 1, 2, 3, 1]);
    Ok(())
}

#[test]
fn no_page_is_begun_beside_one_that_is_read_alone_so_that_none_is_blamed_for_another() -> Tested {
    let watched = Watched::holding(9, &[1])?;
    let (rig, drawn_on) = (&watched.rig, Arc::new(AtomicBool::new(false)));
    rig.lot("a.aa", 9, PageLot::Ends)?;
    let gate = Arc::clone(&drawn_on);
    rig.drawer.at_page("a.aa", 8, Box::new(move || until(|| gate.load(Ordering::SeqCst))));
    let told = scope(|scope| {
        let reading = begun(scope, rig);
        watched.assert_asked(&[1, 2, 3, 4, 5, 6, 7]);
        rig.line.fake().end();
        until(|| rig.line.started() == 2);
        watched.look_on();
        drawn_on.store(true, Ordering::SeqCst);
        watched.assert_asked(&[1, 2, 3, 4, 5, 6, 7, 8, 1, 9, 1]);
        until(|| rig.drawer.given() == 12);
        watched.look_on();
        rig.line.fake().let_go("a.aa", 1);
        ended(reading)
    })?;
    assert_eq!(told, PagesReport { read: 8, refused: 1, ..PagesReport::default() });
    assert_eq!(rig.texts("a.aa")?.first(), texts_of("a.aa", [1]).first());
    watched.assert_asked(&[1, 2, 3, 4, 5, 6, 7, 8, 1, 9, 1, 9, 9]);
    Ok(())
}
