use std::sync::Arc;
use std::time::Duration;

use sift_core::held::Asker;
use sift_proto::asks::EngineAsk;
use sift_proto::calls::{AnswerWork, CallWork, CropAsked, OutlinedRegion};
use sift_proto::page::Picture;
use sift_proto::reading::PageText;

use crate::agents::{Agents, Joins, LinkTried, MOST_AGENTS, may_come, seated};
use crate::fault::WorkerFault;
use crate::link::{AgentLink, CallAsked, Receipt, UnableHeard, lost_afar};
use crate::linked::{CallFault, FIRST_SHAPE};
use crate::reasons::{MarksRead, Prospect, named, outlook, untaken};
use crate::role::{
    ASKER_LEFT, Bell, CallShape, Decoder, Encoder, Forthcoming, LOAD_LOOK, ModelSeam, ModelStanding, ModelTold,
    Outliner, Ranker, Submitted, TextRole, Urgency, WorkOwed,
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum Dispatched {
    Sent,
    Unsent,
}

struct Outstanding<Answer> {
    receipt: Receipt,
    read: fn(AnswerWork, usize) -> Result<Answer, WorkerFault>,
    count: usize,
    at: ModelAt,
    again: Option<CallWork>,
}

impl<Answer: 'static> Forthcoming<Answer> for Outstanding<Answer> {
    fn ring(&self, bell: &Bell) {
        self.receipt.ring(bell);
    }

    fn arrived(&self, patience: Duration) -> bool {
        self.receipt.arrived(patience)
    }

    fn finish(self: Box<Self>) -> Result<Answer, WorkerFault> {
        self.waited_out(None)
    }

    fn timely(self: Box<Self>, asker: &Asker) -> Result<Answer, WorkerFault> {
        self.waited_out(Some(asker))
    }
}

impl<Answer: 'static> Outstanding<Answer> {
    fn waited_out(self, timely_for: Option<&Asker>) -> Result<Answer, WorkerFault> {
        let Self { receipt, read, count, at, again } = self;
        let (mut asked, mut tried, mut put_off) = (receipt, Vec::new(), None);
        loop {
            if let Some(asker) = timely_for {
                await_in_time(&asked, asker)?;
            }
            let link = asked.asked();
            let lost = match asked.answer() {
                Ok(work) => return read(work, count),
                Err(lost) => lost,
            };
            let Some(work) = again.clone() else { return Err(at.failed_bulk(&link, lost, Dispatched::Sent)) };
            let fault = lost.fault;
            if let (WorkerFault::NotNow(why), None) = (&fault, link.broken()) {
                put_off.get_or_insert_with(|| WorkerFault::NotNow(named(seated(&at.agents), &link.made.agent, why)));
            } else if !declined(&link, at.model, &fault) {
                return Err(put_off.unwrap_or(fault));
            }
            tried.push(link);
            let measure = CallShape { size: work.units(), rows: work.pieces() };
            let next = at.ask(work, Urgency::Search, measure, &tried);
            asked = next.map_err(|told| put_off.clone().unwrap_or(told))?;
        }
    }
}

fn await_in_time(receipt: &Receipt, asker: &Asker) -> Result<(), WorkerFault> {
    while !receipt.arrived(LOAD_LOOK) {
        receipt.in_time()?;
        if asker.left() {
            return Err(WorkerFault::NotNow(ASKER_LEFT.to_owned()));
        }
    }
    Ok(())
}

fn asked_before(tried: &[Arc<AgentLink>], link: &Arc<AgentLink>) -> bool {
    tried.iter().any(|done| Arc::ptr_eq(done, link))
}

fn declined(link: &AgentLink, model: u32, fault: &WorkerFault) -> bool {
    let said = |mark: UnableHeard| !mark.stale && WorkerFault::Unserved(mark.reason) == *fault;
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
        let unmarked = |link: &LinkTried| link.as_ref().is_ok_and(|link| link.unable(self.model).is_none());
        let hope = may_come(&self.agents) || links.iter().any(unmarked);
        let offered = |link: &Arc<AgentLink>| {
            let passed = link.unable(self.model).is_some_and(|unable| hope || !unable.stale);
            let offer = link.offer(self.model, fitting);
            if passed { LinkOffer { taking: Uptake::Unable, ..offer } } else { offer }
        };
        links.iter().map(|link| link.as_ref().map_or(absent, offered)).collect()
    }

    fn judged(&self, links: &[LinkTried], read: MarksRead<'_>) -> Prospect {
        outlook(&self.agents, links, self.model, read)
    }

    fn unserved(&self, links: &[LinkTried], tried: &[Arc<AgentLink>]) -> bool {
        let passed = |link: &LinkTried| link.as_ref().is_ok_and(|link| asked_before(tried, link));
        let mut offers = links.iter().zip(self.offers(links, None));
        offers.all(|(link, offer)| offer.taking == Uptake::Unable || passed(link))
    }

    fn failed_bulk(&self, link: &AgentLink, lost: CallFault, sending: Dispatched) -> WorkerFault {
        let afar = lost_afar(link, &lost);
        if let Some(with_its_link) = afar.clone().filter(|_| sending == Dispatched::Sent) {
            return WorkerFault::Lost(with_its_link);
        }
        if afar.is_none() && !declined(link, self.model, &lost.fault) {
            return lost.fault;
        }
        let links = self.agents.links(Joins::Aside);
        untaken(&links, self.judged(&links, MarksRead::Fresh))
    }

    fn ask(
        &self,
        work: CallWork,
        urgency: Urgency,
        measure: CallShape,
        tried: &[Arc<AgentLink>],
    ) -> Result<Receipt, WorkerFault> {
        let found = self.agents.links(Joins::Aside);
        let unserved = urgency == Urgency::Search && self.unserved(&found, tried);
        let links = if unserved { self.agents.links(Joins::AwaitedUnlessLost) } else { found };
        let taker = if urgency == Urgency::Search {
            let more = tried.len() < MOST_AGENTS;
            let unasked = |link: &LinkTried| more && link.as_ref().is_ok_and(|link| !asked_before(tried, link));
            let joined: Vec<usize> = (0..links.len()).filter(|at| links.get(*at).is_some_and(unasked)).collect();
            let among: Vec<LinkOffer> = self.offers(&links, None);
            let among: Vec<LinkOffer> = joined.iter().filter_map(|at| among.get(*at).copied()).collect();
            search_taker(&among, measure.size).and_then(|picked| joined.get(picked).copied())
        } else {
            let offers = self.offers(&links, Some(measure));
            bulk_taker(&offers, measure.size, self.agents.owed.backlog(self.model))
        };
        let Some(link) = taker.and_then(|at| links.get(at)).and_then(|link| link.as_ref().ok()) else {
            return Err(untaken(&links, self.judged(&links, MarksRead::FreshOrAsked(tried))));
        };
        let asked = link.ask(CallAsked { model: self.model, urgency, units: measure.size, work });
        asked.map_err(|lost| {
            if urgency == Urgency::Bulk { self.failed_bulk(link, lost, Dispatched::Unsent) } else { lost.fault }
        })
    }

    fn standing(&self) -> ModelStanding {
        let links = self.agents.links(Joins::Aside);
        let offers = self.offers(&links, None);
        let bulk = bulk_taker(&offers, 1, self.agents.owed.backlog(self.model));
        let taker = bulk.or_else(|| search_taker(&offers, 1));
        let link = taker.and_then(|at| links.get(at)).and_then(|link| link.as_ref().ok());
        ModelStanding {
            shape: link.map_or(FIRST_SHAPE, |link| link.shape(self.model)),
            roomy: bulk.is_some() || matches!(self.judged(&links, MarksRead::Fresh), Prospect::Never(_)),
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
