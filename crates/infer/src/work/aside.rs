use std::io;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sift_core::held::locked;
use sift_core::time::{Clock, Moment};
use sift_proto::worker::{ModelForm, WorkerNews};

use crate::session::shapes_met::{AsideTold, StandsAside};
use crate::work::news_out::NewsOut;

#[derive(Default)]
struct TurnStood {
    model: Option<u32>,
    left: Option<Moment>,
    away: Duration,
    untold: Option<io::Error>,
}

pub struct TurnAside {
    out: Arc<NewsOut>,
    clock: Arc<dyn Clock>,
    stood: Mutex<TurnStood>,
}

impl TurnAside {
    #[must_use]
    pub fn new(out: Arc<NewsOut>, clock: Arc<dyn Clock>) -> Self {
        Self { out, clock, stood: Mutex::default() }
    }

    pub fn attend(self: &Arc<Self>, form: &ModelForm, told: &AsideTold) {
        let to: Arc<dyn StandsAside> = Arc::<Self>::clone(self);
        if matches!(form, ModelForm::Prepared { .. }) {
            told.attend(&to);
        }
    }

    pub fn begin(&self, model: u32) {
        locked(&self.stood).model = Some(model);
    }

    pub fn end(&self) -> io::Result<Duration> {
        let TurnStood { away, untold, .. } = std::mem::take(&mut *locked(&self.stood));
        untold.map_or(Ok(away), Err)
    }

    fn tell(&self, stood: &mut TurnStood, news: &WorkerNews) {
        if let Err(untold) = self.out.tell(news) {
            stood.untold.get_or_insert(untold);
        }
    }
}

impl StandsAside for TurnAside {
    fn aside(&self) {
        let mut stood = locked(&self.stood);
        let Some(model) = stood.model else { return };
        stood.left = Some(self.clock.now());
        self.tell(&mut stood, &WorkerNews::Aside { model });
    }

    fn back(&self) {
        let mut stood = locked(&self.stood);
        let Some(left) = stood.left.take() else { return };
        stood.away = stood.away.saturating_add(self.clock.now().since(left));
        self.tell(&mut stood, &WorkerNews::Back);
    }
}
