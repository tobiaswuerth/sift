use std::sync::Arc;
use std::time::Duration;

use sift_proto::asks::EngineAsk;
use sift_proto::calls::{AnswerWork, CallWork, CropAsked, OutlinedRegion};
use sift_proto::page::Picture;
use sift_proto::reading::PageText;

use crate::agents::{AgentAway, Agents, Joins, LinkTried, MOST_AGENTS, NO_AGENT, seat_names};
use crate::fault::WorkerFault;
use crate::link::{AgentLink, CallAsked, Receipt, UnableHeard};
use crate::linked::FIRST_SHAPE;
use crate::role::{
    CallShape, Decoder, Encoder, Forthcoming, ModelSeam, ModelStanding, ModelTold, Outliner, Ranker, Submitted,
    TextRole, Urgency, WorkOwed,
};
use crate::sharing::{LinkOffer, Uptake, bulk_taker, search_taker};
use crate::words::RowWords;

const UNVECTORED: &str =
    "the model answered something else than one vector for each row: use the same sift on both ends";
const UNSCORED: &str = "the model answered something else than one score for each pair: use the same sift on both ends";
const UNOUTLINED: &str =
    "the model answered something else than the regions of each page: use the same sift on both ends";
const CROP_UNWRITTEN: &str =
    "the model answered something else than the text of one crop: use the same sift on both ends";

#[derive(Clone)]
pub struct ModelAt {
    agents: Arc<Agents>,
    model: u32,
    told: ModelTold,
}

pub struct PageWork;

pub struct CropKind {
    pub describes: bool,
}

pub struct LinkedModel<Doing> {
    at: ModelAt,
    doing: Doing,
}

struct Outstanding<Answer> {
    receipt: Receipt,
    read: fn(AnswerWork, usize) -> Result<Answer, WorkerFault>,
    count: usize,
    at: ModelAt,
    again: Option<CallWork>,
}

impl<Answer: 'static> Forthcoming<Answer> for Outstanding<Answer> {
    fn arrived(&self, patience: Duration) -> bool {
        self.receipt.arrived(patience)
    }

    fn finish(self: Box<Self>) -> Result<Answer, WorkerFault> {
        let Self { receipt, read, count, at, again } = *self;
        let (mut asked, mut tried) = (receipt, Vec::new());
        loop {
            let link = asked.asked();
            let fault = match asked.answer() {
                Ok(work) => return read(work, count),
                Err(fault) => fault,
            };
            if !declined(&link, at.model, &fault) {
                return Err(fault);
            }
            tried.push(link);
            let links = at.agents.links(Joins::Aside);
            if let Some(given_up) = at.given_up(&links) {
                return Err(given_up);
            }
            let Some(work) = again.clone() else { return Err(WorkerFault::Crowded) };
            let asked_all = links.iter().flatten().all(|one| asked_before(&tried, one));
            if tried.len() > MOST_AGENTS || (asked_all && !at.agents.may_serve(at.model)) {
                return Err(at.reasons(&links).unwrap_or(fault));
            }
            let measure = CallShape { size: work.units(), rows: work.pieces() };
            asked = at.ask(work, Urgency::Search, measure, &tried)?;
        }
    }
}

fn asked_before(tried: &[Arc<AgentLink>], link: &Arc<AgentLink>) -> bool {
    tried.iter().any(|done| Arc::ptr_eq(done, link))
}

fn declined(link: &AgentLink, model: u32, fault: &WorkerFault) -> bool {
    let said = |mark: UnableHeard| !mark.stale && WorkerFault::Unreachable(mark.reason) == *fault;
    link.broken().is_none() && link.unable(model).is_some_and(said)
}

fn refused(what: &str) -> WorkerFault {
    WorkerFault::Refused(what.to_owned())
}

fn vectors(work: AnswerWork, count: usize) -> Result<Vec<Vec<f32>>, WorkerFault> {
    let AnswerWork::Vectors { width, values } = work else { return Err(refused(UNVECTORED)) };
    let width = usize::try_from(width).unwrap_or(0);
    let whole = width > 0 && count.checked_mul(width) == Some(values.len());
    whole.then(|| values.chunks(width).map(<[f32]>::to_vec).collect()).ok_or_else(|| refused(UNVECTORED))
}

fn scores(work: AnswerWork, count: usize) -> Result<Vec<f32>, WorkerFault> {
    match work {
        AnswerWork::Scores { values } if values.len() == count => Ok(values),
        AnswerWork::Scores { .. }
        | AnswerWork::Vectors { .. }
        | AnswerWork::Outlined { .. }
        | AnswerWork::Written { .. } => Err(refused(UNSCORED)),
    }
}

fn outlines(work: AnswerWork, count: usize) -> Result<Vec<Vec<OutlinedRegion>>, WorkerFault> {
    match work {
        AnswerWork::Outlined { pages } if pages.len() == count => Ok(pages),
        AnswerWork::Outlined { .. }
        | AnswerWork::Vectors { .. }
        | AnswerWork::Scores { .. }
        | AnswerWork::Written { .. } => Err(refused(UNOUTLINED)),
    }
}

fn written(work: AnswerWork, _count: usize) -> Result<PageText, WorkerFault> {
    let AnswerWork::Written { texts } = work else { return Err(refused(CROP_UNWRITTEN)) };
    let mut texts = texts.into_iter();
    texts.next().filter(|_| texts.len() == 0).ok_or_else(|| refused(CROP_UNWRITTEN))
}

fn none_joined(away: &[AgentAway]) -> WorkerFault {
    let said: Vec<String> = match away {
        [] => vec![NO_AGENT.to_owned()],
        [one] => vec![one.fault.to_string()],
        several => several.iter().map(AgentAway::told).collect(),
    };
    WorkerFault::Unreachable(said.join("; "))
}

impl ModelAt {
    #[must_use]
    pub const fn new(agents: Arc<Agents>, model: u32, told: ModelTold) -> Self {
        Self { agents, model, told }
    }

    #[must_use]
    pub const fn doing<Doing>(self, doing: Doing) -> LinkedModel<Doing> {
        LinkedModel { at: self, doing }
    }

    fn offers(&self, links: &[LinkTried], fitting: Option<CallShape>) -> Vec<LinkOffer> {
        let absent = LinkOffer { taking: Uptake::Unable, stands: false, outstanding: 0, each: None };
        let hope = self.agents.may_serve(self.model);
        let offered = |link: &Arc<AgentLink>| {
            let passed = link.unable(self.model).is_some_and(|unable| hope || !unable.stale);
            let offer = link.offer(self.model, fitting);
            if passed { LinkOffer { taking: Uptake::Unable, ..offer } } else { offer }
        };
        links.iter().map(|link| link.as_ref().map_or(absent, offered)).collect()
    }

    fn reasons(&self, links: &[LinkTried]) -> Option<WorkerFault> {
        let named = |name: &str, reason: String| if links.len() < 2 { reason } else { format!("{name}: {reason}") };
        let (mut said, mut away) = (Vec::new(), Vec::new());
        for (name, link) in seat_names(&self.agents).zip(links) {
            match link {
                Ok(link) => said.extend(link.unable(self.model).map(|unable| named(name, unable.reason))),
                Err(absent) => away.push(absent.told()),
            }
        }
        if said.is_empty() {
            return None;
        }
        said.extend(away);
        Some(WorkerFault::Unreachable(said.join("; ")))
    }

    fn given_up(&self, links: &[LinkTried]) -> Option<WorkerFault> {
        let stale = links.iter().flatten().filter_map(|link| link.unable(self.model)).any(|unable| unable.stale);
        if self.agents.may_serve(self.model) || stale {
            return None;
        }
        self.reasons(links)
    }

    fn untaken(links: Vec<LinkTried>) -> WorkerFault {
        let joined = links.iter().any(Result::is_ok);
        let away: Vec<AgentAway> = links.into_iter().filter_map(Result::err).collect();
        if joined { WorkerFault::Crowded } else { none_joined(&away) }
    }

    fn ask(
        &self,
        work: CallWork,
        urgency: Urgency,
        measure: CallShape,
        tried: &[Arc<AgentLink>],
    ) -> Result<Receipt, WorkerFault> {
        let found = self.agents.links(Joins::Aside);
        let unserved =
            urgency == Urgency::Search && self.offers(&found, None).iter().all(|one| one.taking == Uptake::Unable);
        let links = if unserved { self.agents.links(Joins::Awaited) } else { found };
        let taker = if urgency == Urgency::Search {
            let unasked = |link: &LinkTried| link.as_ref().is_ok_and(|link| !asked_before(tried, link));
            let joined: Vec<usize> = (0..links.len()).filter(|at| links.get(*at).is_some_and(unasked)).collect();
            let among: Vec<LinkOffer> = self.offers(&links, None);
            let among: Vec<LinkOffer> = joined.iter().filter_map(|at| among.get(*at).copied()).collect();
            search_taker(&among, measure.size).and_then(|picked| joined.get(picked).copied())
        } else {
            let offers = self.offers(&links, Some(measure));
            bulk_taker(&offers, measure.size, self.agents.owed.backlog(self.model))
        };
        let Some(link) = taker.and_then(|at| links.get(at)).and_then(|link| link.as_ref().ok()) else {
            let declined = unserved || !tried.is_empty();
            let told = if declined { self.reasons(&links) } else { self.given_up(&links) };
            return Err(told.unwrap_or_else(|| Self::untaken(links)));
        };
        link.ask(CallAsked { model: self.model, urgency, units: measure.size, work })
    }

    fn standing(&self) -> ModelStanding {
        let links = self.agents.links(Joins::Aside);
        let offers = self.offers(&links, None);
        let bulk = bulk_taker(&offers, 1, self.agents.owed.backlog(self.model));
        let taker = bulk.or_else(|| search_taker(&offers, 1));
        let link = taker.and_then(|at| links.get(at)).and_then(|link| link.as_ref().ok());
        let unjoined = links.iter().all(Result::is_err);
        ModelStanding {
            shape: link.map_or(FIRST_SHAPE, |link| link.shape(self.model)),
            roomy: bulk.is_some() || unjoined || self.given_up(&links).is_some(),
        }
    }

    fn submit<Answer: 'static>(
        &self,
        work: CallWork,
        urgency: Urgency,
        read: fn(AnswerWork, usize) -> Result<Answer, WorkerFault>,
    ) -> Result<Submitted<Answer>, WorkerFault> {
        let measure = CallShape { size: work.units(), rows: work.pieces() };
        let count = usize::try_from(measure.rows).unwrap_or(usize::MAX);
        let again = (urgency == Urgency::Search).then(|| work.clone());
        let receipt = self.ask(work, urgency, measure, &[])?;
        Ok(Submitted::forthcoming(Outstanding { receipt, read, count, at: self.clone(), again }))
    }
}

impl<Doing: Send + Sync> ModelSeam for LinkedModel<Doing> {
    fn told(&self) -> ModelTold {
        self.at.told
    }

    fn standing(&self) -> ModelStanding {
        self.at.standing()
    }

    fn owe(&self, owed: WorkOwed) {
        self.at.agents.owe(self.at.model, owed);
    }

    fn retire(&self) {
        self.at.agents.say(&EngineAsk::Renew { model: self.at.model });
    }
}

impl Encoder for LinkedModel<RowWords> {
    fn tokens(&self, text: &str, role: TextRole) -> Result<Vec<u32>, WorkerFault> {
        self.doing.tokens(text, role)
    }

    fn submit(&self, rows: Vec<Vec<u32>>, urgency: Urgency) -> Result<Submitted, WorkerFault> {
        self.at.submit(CallWork::Encode { rows }, urgency, vectors)
    }
}

impl Ranker for LinkedModel<RowWords> {
    fn pair(&self, query: &str, passage: &str) -> Result<Vec<u32>, WorkerFault> {
        self.doing.pair(query, passage)
    }

    fn rank(&self, pairs: Vec<Vec<u32>>, urgency: Urgency) -> Result<Submitted<Vec<f32>>, WorkerFault> {
        self.at.submit(CallWork::Rank { pairs }, urgency, scores)
    }
}

impl Outliner for LinkedModel<PageWork> {
    fn outline(&self, pages: Vec<Picture>) -> Result<Submitted<Vec<Vec<OutlinedRegion>>>, WorkerFault> {
        self.at.submit(CallWork::Outline { pages, lines: None }, Urgency::Bulk, outlines)
    }
}

impl Decoder for LinkedModel<CropKind> {
    fn write(&self, crop: CropAsked) -> Result<Submitted<PageText>, WorkerFault> {
        let work = if self.doing.describes {
            CallWork::Describe { crops: vec![crop.picture] }
        } else {
            CallWork::Read { crops: vec![crop] }
        };
        self.at.submit(work, Urgency::Bulk, written)
    }
}
