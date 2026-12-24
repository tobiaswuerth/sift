use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sift_core::held::locked;
use sift_core::num::wide;
use sift_core::time::Deadline;
use sift_encode::{Encoder, Running};
use sift_index::scan::covered;
use sift_index::snapshot::{Part, Snapshot, vectorless};
use sift_sched::pool::{Alongside, Pool, alongside};
use sift_search::answer::{Answer, Form, LACKING, Lines, PHRASE_CHECKS, Request, Scope};
use sift_search::fields::fields;
use sift_search::read::{Excerpt, read};
use sift_search::{search, search_beside};
use sift_store::failure::Failure;
use sift_store::totals::PageTotals;
use sift_sync::report::MOST_NAMED;

use crate::access::Granted;
use crate::calendar::Calendar;
use crate::call::{Call, MOST_DEADLINE, MOST_POINTERS, Reading, Searched, Syncing};
use crate::certificate::door_certificate;
use crate::door;
use crate::far::{self, Distant, Far, merged};
use crate::fault::Fault;
use crate::halt::Halt;
use crate::home::Home;
use crate::jobs::{Jobs, Order};
use crate::lending::Lender;
use crate::model::{Anew, ModelSlot, proven};
use crate::pages::{NAMING_SPAN, Naming, PagesFound, ReaderChosen, pages_by_model, pages_found};
use crate::reading::Readings;
use crate::reply::{
    Described, Detail, Documents, MOST_FIELDS_LISTED, Missed, ModelStatus, Models, PagesKnown, Status, Synced,
};
use crate::setup::{Scoped, Setup};
use crate::slots::Tending;
use crate::tokens;
use crate::vectorless::without_vector;
use crate::veil::said;
use crate::waiting::SyncWait;

const FAR_SLACK: Duration = Duration::from_secs(2);
const TRANSIT: Duration = Duration::from_millis(50);
const REMOTE_SHARE: f64 = 0.8;
const HALT_LOOK: Duration = Duration::from_millis(50);
const STOPPED_LOAD: &str =
    "the engine was stopped while it started the models: run `sift setup` again to see that they run";
const NO_SYNC: &str = "this token may search and read its collections but may not sync";

pub(crate) struct Handling<'a> {
    pub(crate) home: &'a Home,
    pub(crate) deadline: Duration,
    pub(crate) pool: &'a Arc<Pool>,
    pub(crate) jobs: &'a Arc<Jobs>,
    pub(crate) readings: &'a Arc<Readings>,
    pub(crate) halt: &'a Halt,
    pub(crate) far: &'a dyn Far,
    pub(crate) calendar: &'a Calendar,
    pub(crate) setup: Arc<Setup>,
    pub(crate) live: &'a Arc<Mutex<Arc<Setup>>>,
}

impl Handling<'_> {
    pub(crate) fn search(&self, searched: &Searched, reach: &Granted) -> Result<Answer, Fault> {
        self.setup.sound()?;
        let Scoped { scopes, distant, broken, .. } = self.setup.scoped(&searched.collections, reach)?.filled()?;
        let span = searched.deadline.unwrap_or(self.deadline);
        let learned = self.setup.learned(&scopes, reach);
        let deadline = Deadline::within(self.home.clock.as_ref(), span);
        let request = Request {
            queries: searched.queries.clone(),
            size: searched.size,
            filter: searched.filter.clone(),
            compact: searched.compact,
            fields: searched.fields.clone(),
            phrase_checks: PHRASE_CHECKS,
        };
        let far = self.far;
        let calls: Vec<_> = distant
            .iter()
            .map(|distant| {
                let call = Call::Search(Searched {
                    collections: vec![distant.remote.collection.clone()],
                    deadline: Some(span.mul_f64(REMOTE_SHARE).min(MOST_DEADLINE)),
                    timed: false,
                    ..searched.clone()
                });
                move || far.call(&distant.remote, &call, span.saturating_add(TRANSIT))
            })
            .collect();
        let asking = if distant.is_empty() { search } else { search_beside };
        let Alongside { jobs: called, main: local } =
            alongside(calls, || (!scopes.is_empty()).then(|| asking(self.pool, &scopes, &request, deadline, &learned)));
        let mut answers = Vec::new();
        if let Some(local) = local {
            answers.push(local?);
        }
        let told = searched.timed && matches!(reach, Granted::Everything);
        let steps = answers.first().filter(|_| told).map_or_default(|own| own.steps.clone());
        answers.extend(distant.iter().zip(called).map(|(distant, called)| distant.answered(called, reach)));
        let mut merged = merged(answers, searched.size, if searched.compact { Form::Bare } else { Form::Whole });
        let broken_notes =
            broken.iter().map(|broken| format!("{} was left out: {}", broken.name, said(reach, &broken.fault)));
        let empty_notes = scopes
            .iter()
            .filter(|scope| scope.collection.snapshot().manifest().number == 0)
            .map(|scope| format!("{} holds nothing yet: sync fills it", scope.name));
        let news = self.setup.models.news(reach);
        let notes: Vec<String> = broken_notes.chain(empty_notes).chain(news).chain(merged.partial.take()).collect();
        merged.partial = (!notes.is_empty()).then(|| notes.join("; "));
        merged.fit(searched.size);
        merged.steps = steps;
        Ok(merged)
    }

    pub(crate) fn read(&self, reading: &Reading, reach: &Granted) -> Result<Documents, Fault> {
        self.setup.sound()?;
        if reading.pointers.is_empty() || reading.pointers.len() > MOST_POINTERS {
            let given = reading.pointers.len();
            return Err(Fault::Misasked(format!("give between 1 and {MOST_POINTERS} pointers, not {given}")));
        }
        let scoped = self.setup.scoped(&[], reach)?;
        let mut documents = Documents::default();
        let mut budget = reading.size;
        for pointer in &reading.pointers {
            if budget == 0 {
                documents.left_out.push(pointer.clone());
                continue;
            }
            let wanted = Excerpt { shape: &reading.shape, size: budget, fields: &reading.fields };
            match self.lines(&scoped, pointer, wanted) {
                Ok(lines) => {
                    budget = budget.saturating_sub(lines.at.len().saturating_add(lines.text.len()));
                    documents.read.push(lines);
                }
                Err(fault) => documents.failed.push(Missed { pointer: pointer.clone(), reason: said(reach, &fault) }),
            }
        }
        Ok(documents)
    }

    fn lines(&self, scoped: &Scoped, pointer: &str, wanted: Excerpt<'_>) -> Result<Lines, Fault> {
        let within = |name: &str| pointer.strip_prefix(name).is_some_and(|rest| rest.starts_with('/'));
        if let Some(broken) = scoped.broken.iter().find(|broken| within(&broken.name)) {
            return Err(broken.fault.clone());
        }
        let span = self.deadline;
        if let Some((distant, rest)) =
            scoped.distant.iter().find_map(|distant| Some((distant, distant.within(pointer)?)))
        {
            return distant.read(self.far, rest, wanted, span.saturating_add(FAR_SLACK));
        }
        let deadline = Deadline::within(self.home.clock.as_ref(), span);
        Ok(read(&scoped.scopes, pointer, wanted, deadline)?)
    }

    pub(crate) fn collections(&self, reach: &Granted) -> Result<Vec<Described>, Fault> {
        self.setup.sound()?;
        let Scoped { scopes, distant, broken, .. } = self.setup.scoped(&[], reach)?;
        let mut listed: Vec<Described> = scopes.iter().map(|scope| self.described(scope)).collect();
        listed.extend(self.far_described(&distant));
        listed.extend(broken.iter().map(|broken| self.setup.faulty(broken)));
        listed.sort_by(|one, other| one.name.cmp(&other.name));
        Ok(listed)
    }

    pub(crate) fn sync(&self, syncing: &Syncing, reach: &Granted) -> Result<Vec<Synced>, Fault> {
        self.setup.sound()?;
        if !reach.may_sync() {
            return Err(Fault::Misasked(NO_SYNC.to_owned()));
        }
        let Scoped { scopes, distant, broken, .. } = self.setup.scoped(&syncing.collections, reach)?;
        let converter = self.setup.converter();
        self.setup.models.tend(Tending::Renewing(Anew::Failed));
        let lender = |name: &str| {
            let (live, name) = (Arc::clone(self.live), name.to_owned());
            let lender: Lender<dyn Encoder> = Arc::new(move || locked(&live).lending(&name));
            lender
        };
        let order = |scope: &Scope| Order {
            name: scope.name.clone(),
            collection: Arc::clone(&scope.collection),
            folder: self.setup.folder(&scope.name),
            dimensions: self.setup.config.dimensions.get(&scope.name).copied(),
            pool: Arc::clone(self.pool),
            encoders: self.setup.models.encoders.as_ref().map(|_| lender(&scope.name)),
            converter: Arc::clone(&converter),
        };
        let started = scopes.iter().map(|scope| self.jobs.start(order(scope))).collect::<Result<Vec<_>, Fault>>()?;
        let far = self.far;
        let calls: Vec<_> = distant
            .iter()
            .map(|distant| {
                let collections = vec![distant.remote.collection.clone()];
                let call = Call::Sync(Syncing { collections, ..syncing.clone() });
                move || far.call(&distant.remote, &call, syncing.patience.saturating_add(FAR_SLACK))
            })
            .collect();
        let waiting = waiting(self);
        if waiting.reader == ReaderChosen::One {
            self.readings.begin(scopes.iter().map(|scope| scope.name.clone()));
        }
        let Alongside { jobs: called, main: mut synced } =
            alongside(calls, || waiting.synced(&scopes, &started, syncing));
        synced.extend(broken.iter().map(|broken| Synced::failed(&broken.name, &broken.fault)));
        synced.extend(distant.iter().zip(called).map(|(distant, called)| distant.synced(called)));
        Ok(synced)
    }

    pub(crate) fn load(&self, patience: Duration) -> Result<Models, Fault> {
        self.setup.sound()?;
        self.setup.models.tend(Tending::Renewing(Anew::Stepped));
        let mut left = patience;
        let rankers = self.setup.models.rankers.as_ref();
        let begun = proven(rankers, Duration::ZERO);
        let model = self.started(self.setup.models.encoders.as_ref(), &mut left)?;
        let ranker = if begun == ModelStatus::Loading { self.started(rankers, &mut left)? } else { begun };
        Ok(Models { model, ranker })
    }

    fn started<M: Running + ?Sized + 'static>(
        &self,
        slot: Option<&Arc<ModelSlot<M>>>,
        left: &mut Duration,
    ) -> Result<ModelStatus, Fault> {
        loop {
            let status = proven(slot, (*left).min(HALT_LOOK));
            if status != ModelStatus::Loading || left.is_zero() {
                return Ok(status);
            }
            if self.halt.asked(Duration::ZERO) {
                return Err(Fault::Failed(STOPPED_LOAD.to_owned()));
            }
            *left = left.saturating_sub(HALT_LOOK);
        }
    }

    pub(crate) fn status(&self) -> Result<Status, Fault> {
        let Scoped { scopes, held: _kept_open, distant, broken } = self.setup.scoped(&[], &Granted::Everything)?;
        let clock = self.home.clock.as_ref();
        let (reading, until) = (Deadline::within(clock, self.deadline), Deadline::within(clock, NAMING_SPAN));
        let mut collections = Vec::new();
        for scope in &scopes {
            let snapshot = scope.collection.snapshot();
            let manifest = snapshot.manifest();
            let progress = self.jobs.progress(&scope.name);
            let io = scope.collection.io(reading);
            let naming = Naming { io, clock, until };
            let PagesFound { textless, unread } = pages_found(&snapshot, &naming);
            let PageTotals { read, cut, refused, .. } = manifest.totals;
            let (waiting, by_model) = (waiting(self).pages(scope, Duration::ZERO), pages_by_model(&snapshot, &naming));
            let pages = PagesKnown { waiting, read, cut, refused, by_model };
            collections.push(Detail {
                described: self.described(scope),
                manifest: manifest.number,
                segments: u64::try_from(snapshot.parts().len()).unwrap_or(u64::MAX),
                dead: snapshot.parts().iter().map(|part| u64::from(part.dead.count())).sum(),
                encoder: manifest.encoder.map(|key| key.to_string()),
                stages: progress.stages,
                last: progress.last,
                textless,
                unread,
                pages,
                without_vector: without_vector(&snapshot, io),
            });
        }
        Ok(Status {
            home: self.home.folder.to_string_lossy().into_owned(),
            model: self.setup.models.encoders.as_ref().map_or(ModelStatus::Unset, |slot| slot.status()),
            ranker: self.setup.models.rankers.as_ref().map_or(ModelStatus::Unset, |slot| slot.status()),
            reader: self.setup.models.readers.as_ref().map_or(ModelStatus::Unset, |slot| slot.status()),
            door: door::found(self.home).map(|door| door.address),
            certificate: door_certificate(self.home, &self.setup.config, (self.calendar)()),
            config: self.setup.fault.clone(),
            tokens: tokens::fault(self.home),
            collections,
            remote: self.far_described(&distant),
            broken: broken.iter().map(|broken| self.setup.faulty(broken)).collect(),
            held: self.setup.held(self.home)?,
        })
    }

    fn far_described(&self, distant: &[Distant]) -> Vec<Described> {
        far::described(self.far, distant, self.deadline.saturating_add(FAR_SLACK))
    }

    fn described(&self, scope: &Scope) -> Described {
        let snapshot = scope.collection.snapshot();
        let parts = snapshot.parts();
        let io = scope.collection.io(Deadline::within(self.home.clock.as_ref(), self.deadline));
        let listing = fields(&snapshot, io, MOST_FIELDS_LISTED);
        let unlisted = listing.as_ref().err().map(ToString::to_string);
        let listing = listing.unwrap_or_default();
        Described {
            name: scope.name.clone(),
            source: self.setup.source(&scope.name),
            documents: snapshot.manifest().documents,
            passages: parts.iter().map(|part| u64::from(part.dead.rows().saturating_sub(part.dead.count()))).sum(),
            encoded: parts.iter().map(|part| u64::from(alive(part))).sum(),
            numberless: parts.iter().map(|part| wide(vectorless(part).count())).sum(),
            fields: listing.fields,
            more_fields: listing.more,
            note: listing.note,
            syncing: self.jobs.phase(&scope.name),
            fault: lacking(&snapshot).or(unlisted),
        }
    }
}

fn waiting<'a>(handling: &'a Handling<'_>) -> SyncWait<'a> {
    let Handling { jobs, readings, home, setup, .. } = handling;
    let reader = if setup.models.readers.is_some() { ReaderChosen::One } else { ReaderChosen::None };
    SyncWait { jobs, readings, clock: home.clock.as_ref(), reader }
}

fn alive(part: &Part) -> u32 {
    let encoded = covered(&part.vectors);
    encoded.saturating_sub(part.dead.below(encoded))
}

fn lacking(snapshot: &Snapshot) -> Option<String> {
    let lost: Vec<&Path> = snapshot.damaged().iter().filter_map(Failure::unusable).collect();
    if lost.is_empty() {
        return snapshot.manifest().lacking.then(|| LACKING.to_owned());
    }
    let named: Vec<String> = lost.iter().take(MOST_NAMED).map(|path| path.display().to_string()).collect();
    let rest = lost.len().saturating_sub(named.len());
    let more = if rest > 0 { format!(" and {rest} more") } else { String::new() };
    Some(format!("{LACKING}: {}{more}", named.join(", ")))
}
