use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sift_core::held::locked;
use sift_proto::calls::{AnswerWork, CallHead, CallWork, ModelCall};
use sift_proto::worker::WorkerNews;

use crate::loaded::RowsWork;
use crate::work::answering::{CallDesk, CallOver};
use crate::work::held::{SearchesHeld, WorkFault};
use crate::work::pictures::MODEL_NOT_HELD;

const SEARCHES_AHEAD: usize = 64;
const LANE_ENDED: &str = "the thread that answers searches ended or has more before it than it takes";

pub(crate) struct ModelLeaves {
    pub(crate) model: u32,
    pub(crate) told: bool,
}

pub(crate) enum LaneOrder {
    Hold { model: u32, searches: Box<SearchesHeld> },
    Call { head: CallHead, work: RowsWork },
    Leave(ModelLeaves),
}

pub(crate) struct LaneBroke {
    pub(crate) head: CallHead,
    pub(crate) reason: String,
}

pub(crate) enum LaneNews {
    Broke(LaneBroke),
    Untold(io::Error),
}

#[derive(Clone)]
pub(crate) struct SearchLane {
    orders: Arc<Mutex<Option<SyncSender<LaneOrder>>>>,
    held: Arc<Mutex<BTreeSet<u32>>>,
}

pub(crate) struct LaneOpened {
    pub(crate) lane: SearchLane,
    pub(crate) waiting: Receiver<LaneOrder>,
}

impl SearchLane {
    pub(crate) fn opened() -> LaneOpened {
        let (orders, waiting) = sync_channel(SEARCHES_AHEAD);
        let lane = Self { orders: Arc::new(Mutex::new(Some(orders))), held: Arc::default() };
        LaneOpened { lane, waiting }
    }

    pub(crate) fn close(&self) {
        locked(&self.orders).take();
    }

    fn order(&self, order: LaneOrder) -> io::Result<()> {
        let ended = || io::Error::other(LANE_ENDED);
        let orders = locked(&self.orders).clone().ok_or_else(ended)?;
        orders.try_send(order).map_err(|_untaken| ended())
    }

    pub(crate) fn hold(&self, model: u32, searches: Box<SearchesHeld>) -> io::Result<()> {
        locked(&self.held).insert(model);
        self.order(LaneOrder::Hold { model, searches })
    }

    pub(crate) fn offer(&self, call: ModelCall) -> io::Result<Option<ModelCall>> {
        let ModelCall { head, work } = call;
        let held = locked(&self.held).contains(&head.model);
        let work = match work {
            CallWork::Encode { rows } if held && head.search => RowsWork::Encode(rows),
            CallWork::Rank { pairs } if held => RowsWork::Rank(pairs),
            work @ (CallWork::Encode { .. }
            | CallWork::Rank { .. }
            | CallWork::Outline { .. }
            | CallWork::Read { .. }
            | CallWork::Describe { .. }) => return Ok(Some(ModelCall { head, work })),
        };
        self.order(LaneOrder::Call { head, work }).map(|()| None)
    }

    pub(crate) fn leave(&self, leaves: ModelLeaves) -> io::Result<bool> {
        let held = locked(&self.held).remove(&leaves.model);
        if held {
            self.order(LaneOrder::Leave(leaves))?;
        }
        Ok(held)
    }
}

fn answered(held: Option<&mut Box<SearchesHeld>>, work: &RowsWork) -> Result<AnswerWork, WorkFault> {
    let searches = held.ok_or_else(|| WorkFault::Odd(MODEL_NOT_HELD.to_owned()))?;
    Ok(searches.loaded.answer(work)?)
}

fn obeyed(
    models: &mut BTreeMap<u32, Box<SearchesHeld>>,
    order: LaneOrder,
    desk: &CallDesk,
) -> io::Result<Option<LaneBroke>> {
    match order {
        LaneOrder::Hold { model, searches } => {
            models.insert(model, searches);
        }
        LaneOrder::Leave(ModelLeaves { model, told }) => {
            let closed = models.remove(&model).map(drop);
            let news = closed.filter(|()| told).map(|()| WorkerNews::Unloaded { model });
            news.iter().try_for_each(|news| desk.out.tell(news))?;
        }
        LaneOrder::Call { head, work } => {
            let held = models.get_mut(&head.model);
            let over = desk.answer(head, || Ok(Duration::ZERO), || answered(held, &work))?;
            if let CallOver::Broke(reason) = over {
                models.remove(&head.model);
                return Ok(Some(LaneBroke { head, reason }));
            }
        }
    }
    Ok(None)
}

pub(crate) fn serve_searches(orders: &Receiver<LaneOrder>, desk: &CallDesk, heard: &dyn Fn(LaneNews) -> bool) {
    let mut models = BTreeMap::new();
    while let Ok(order) = orders.recv() {
        let news = match obeyed(&mut models, order, desk) {
            Ok(None) => continue,
            Ok(Some(broke)) => LaneNews::Broke(broke),
            Err(error) => LaneNews::Untold(error),
        };
        let over = matches!(news, LaneNews::Untold(_));
        if !heard(news) || over {
            return;
        }
    }
}
