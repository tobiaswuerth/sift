use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use sift_core::held::Asker;
use sift_core::num::wide;
use sift_core::time::Deadline;
use sift_index::scan::covered;
use sift_index::snapshot::{Part, Snapshot, vectorless};
use sift_sched::pool::{Alongside, alongside};
use sift_search::answer::{Answer, Form, LACKING, Learned, Lines, PHRASE_CHECKS, Reasons, Request, Scope};
use sift_search::fields::fields;
use sift_search::read::{Excerpt, read};
use sift_search::refusal::shown_pointer;
use sift_search::{search, search_beside, vet};
use sift_store::clock::Calendar;
use sift_store::failure::Failure;
use sift_sync::report::MOST_NAMED;

use crate::access::{Granted, NO_SYNC};
use crate::call::{AnswerTime, Call, MOST_POINTERS, Reading, Searched, Syncing};
use crate::certificate::door_certificate;
use crate::config::Config;
use crate::door;
use crate::far::{self, CALLER, CallWait, Distant, Far, merged};
use crate::fault::Fault;
use crate::halt::Halt;
use crate::handover::further;
use crate::home::{CONFIG, Home};
use crate::job::Started;
use crate::jobs::{Jobs, losses_now};
use crate::models::{ModelsShown, agent_away, pages_hindered};
use crate::orders::Orders;
use crate::page_reply::PagesReading;
use crate::page_status::{NAMING_SPAN, Naming, PagesFound, PagesShown, pages_found, pages_known};
use crate::reply::{
    Described, Detail, Documents, MOST_FIELDS_LISTED, Missed, ModelStatus, Models, SettingsShown, Status, SyncPhase,
    Synced,
};
use crate::settings::table::changed;
use crate::setup::{Scoped, Setup};
use crate::tokens;
use crate::vectorless::without_vector;
use crate::veil::{said, unopened};

const FAR_SLACK: Duration = Duration::from_secs(2);
const HALT_LOOK: Duration = Duration::from_millis(50);
const STOPPED_LOAD: &str =
    "the engine was stopped while it started the models: run `sift setup` again to see that they run";

pub(crate) struct Handling<'a> {
    pub(crate) home: &'a Home,
    pub(crate) orders: &'a Orders,
    pub(crate) jobs: &'a Arc<Jobs>,
    pub(crate) halt: &'a Halt,
    pub(crate) far: &'a dyn Far,
    pub(crate) calendar: &'a Calendar,
    pub(crate) setup: Arc<Setup>,
}

fn requested(searched: &Searched, reach: &Granted) -> Request {
    Request {
        queries: searched.queries.clone(),
        size: searched.size,
        filter: searched.filter.clone(),
        compact: searched.compact,
        fields: searched.fields.clone(),
        phrase_checks: PHRASE_CHECKS,
        reasons: if matches!(reach, Granted::Everything) { Reasons::Told } else { Reasons::Withheld },
    }
}

impl Handling<'_> {
    pub(crate) fn search(&self, searched: &Searched, reach: &Granted, asker: &Asker) -> Result<Answer, Fault> {
        self.setup.sound()?;
        let Scoped { scopes, distant, broken, .. } = self.setup.scoped(&searched.collections, reach)?.filled()?;
        let learned = Learned { asker: asker.clone(), ..self.setup.learned(&scopes, reach) };
        let request = requested(searched, reach);
        if scopes.is_empty() {
            vet(&request)?;
        }
        let far = self.far;
        let calls: Vec<_> = distant
            .iter()
            .map(|distant| {
                let call = Call::Search(Searched {
                    collections: vec![distant.remote.collection.clone()],
                    timed: false,
                    ..searched.clone()
                });
                move || far.call(&distant.remote, &call, CallWait::WhileAlive, asker)
            })
            .collect();
        let asking = if distant.is_empty() && broken.is_empty() { search } else { search_beside };
        let Alongside { jobs: called, main: local } = alongside(CALLER, calls, |_refused| {
            (!scopes.is_empty()).then(|| asking(&self.orders.pool, &scopes, &request, &learned))
        });
        let mut answers = Vec::new();
        if let Some(local) = local {
            answers.push(local?);
        }
        let told = searched.timed && matches!(reach, Granted::Everything);
        let steps = answers.first().filter(|_| told).map_or_default(|own| own.steps.clone());
        answers.extend(distant.iter().zip(called).map(|(distant, called)| distant.answered(called, reach)));
        let mut merged = merged(answers, searched.size, if searched.compact { Form::Bare } else { Form::Whole });
        let broken_notes =
            broken.iter().map(|broken| format!("{} was left out: {}", broken.name, said(reach, &unopened())));
        let notes: Vec<String> = broken_notes.chain(merged.partial.take()).collect();
        if !broken.is_empty() {
            merged.absent.clear();
        }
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
                Ok(lines) if !documents.read.is_empty() && (lines.note.is_some() || lines.cost() > budget) => {
                    documents.left_out.push(pointer.clone());
                }
                Ok(lines) => {
                    budget = budget.saturating_sub(lines.cost());
                    documents.read.push(lines);
                }
                Err(fault) => {
                    documents.failed.push(Missed { pointer: shown_pointer(pointer), reason: said(reach, &fault) });
                }
            }
        }
        Ok(documents)
    }

    fn lines(&self, scoped: &Scoped, pointer: &str, wanted: Excerpt<'_>) -> Result<Lines, Fault> {
        let within = |name: &str| pointer.strip_prefix(name).is_some_and(|rest| rest.starts_with('/'));
        if scoped.broken.iter().any(|broken| within(&broken.name)) {
            return Err(unopened());
        }
        if let Some((distant, rest)) =
            scoped.distant.iter().find_map(|distant| Some((distant, distant.within(pointer)?)))
        {
            return distant.read(self.far, rest, wanted);
        }
        Ok(read(&scoped.scopes, pointer, wanted)?)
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
        let Scoped { scopes, held, distant, broken } = self.setup.scoped(&syncing.collections, reach)?;
        let answer = syncing.answer.unwrap_or(AnswerTime::Within(self.setup.config.tuning.door_answer));
        let until = answer.until(self.home.clock.as_ref());
        let asked = |name: &str, local| self.orders.order(&self.setup, name, local);
        let ordered = scopes.iter().zip(&held).map(|(scope, local)| asked(&scope.name, local));
        let started: Vec<Result<_, Fault>> = ordered.map(|order| self.jobs.start(order)).collect();
        if let Some(agents) = self.setup.models.agents.as_ref().filter(|_| started.iter().any(Result::is_ok)) {
            agents.begin();
        }
        let started = started.into_iter().collect::<Result<Vec<_>, Fault>>()?;
        let far = self.far;
        let calls: Vec<_> = distant
            .iter()
            .map(|distant| {
                let collections = vec![distant.remote.collection.clone()];
                let call = Call::Sync(Syncing { collections, answer: Some(answer) });
                move || far.call(&distant.remote, &call, CallWait::WhileAlive, &Asker::default())
            })
            .collect();
        let Alongside { jobs: called, main: mut synced } =
            alongside(CALLER, calls, |_refused| self.synced(&started, until));
        synced.extend(broken.iter().map(|broken| Synced::failed(&broken.name, &broken.fault)));
        synced.extend(distant.iter().zip(called).map(|(distant, called)| distant.synced(called, &syncing.collections)));
        Ok(synced)
    }

    fn synced(&self, started: &[Started], until: Option<Deadline>) -> Vec<Synced> {
        let models = &self.setup.models;
        let mut synced = self.jobs.synced(started, until, &|| pages_hindered(models));
        for one in &mut synced {
            let [encoder, _] = models.agents_awaited();
            let meant = encoder.filter(|_| one.phase == SyncPhase::Meaning);
            let paged =
                if let PagesReading::Waiting(why) = &one.pages.reading { agent_away(models, why) } else { None };
            let paged = paged.filter(|why| meant.as_ref() != Some(why));
            if let PagesReading::Ended(why) = &one.pages.reading {
                one.fault = Some(further(one.fault.take(), format!("pages: {why}")));
            }
            if one.fault.is_none() {
                let losses = losses_now(self.jobs, &one.name);
                one.note = noted(one.note.take(), meant.into_iter().chain(paged).chain(losses.told()));
            }
        }
        synced
    }

    pub(crate) fn load(&self, patience: Duration) -> Result<Models, Fault> {
        self.setup.sound()?;
        self.setup.models.name_again();
        self.setup.models.seek();
        let clock = self.home.clock.as_ref();
        let until = Deadline::within(clock, patience);
        loop {
            let [model, ranker, _] = self.setup.models.statuses();
            let waits = |status: &ModelStatus| {
                matches!(status, ModelStatus::Loading | ModelStatus::Unloaded | ModelStatus::Waiting(_))
            };
            let loading = [&model, &ranker].into_iter().any(|status| *status == ModelStatus::Loading);
            if !(waits(&model) || waits(&ranker)) || (until.passed(clock) && !loading) {
                return Ok(Models { model, ranker });
            }
            let left = until.left(clock);
            let look = if left.is_zero() { HALT_LOOK } else { left.min(HALT_LOOK) };
            if self.halt.asked(look) {
                return Err(Fault::Failed(STOPPED_LOAD.to_owned()));
            }
        }
    }

    pub(crate) fn status(&self) -> Result<Status, Fault> {
        let held = self.setup.held(self.home)?;
        let Scoped { scopes, held: _kept_open, distant, broken } = self.setup.scoped(&[], &Granted::Everything)?;
        let clock = self.home.clock.as_ref();
        let until = Deadline::within(clock, NAMING_SPAN);
        let ModelsShown { models: [model, ranker, reader], agents } = self.setup.models.shown();
        let (hindrance, drawing) = (pages_hindered(&self.setup.models), self.setup.converter().drawing());
        let mut collections = Vec::new();
        for scope in &scopes {
            let snapshot = scope.collection.snapshot();
            let manifest = snapshot.manifest();
            let progress = self.jobs.progress(&scope.name, hindrance.clone());
            let io = scope.collection.working();
            let naming = Naming { io, clock, until };
            let PagesFound { textless, unread } = pages_found(&snapshot, &naming);
            let readers = self.setup.models.readers.as_ref();
            let shown = PagesShown { scope, readers, progress: &progress, drawing, hindrance: hindrance.as_ref() };
            let pages = pages_known(&snapshot, &shown, &naming);
            let described = self.described(scope);
            let note = noted(described.note, progress.losses.told());
            collections.push(Detail {
                described: Described { note, ..described },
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
            settings: settings_shown(self.home, &self.setup.config),
            model,
            ranker,
            reader,
            agents,
            door: door::found(self.home).map(|door| door.address),
            certificate: door_certificate(self.home, &self.setup.config, (self.calendar)()),
            config: self.setup.fault.clone(),
            tokens: tokens::fault(self.home),
            collections,
            remote: self.far_described(&distant),
            broken: broken.iter().map(|broken| self.setup.faulty(broken)).collect(),
            held,
        })
    }

    fn far_described(&self, distant: &[Distant]) -> Vec<Described> {
        far::described(self.far, distant, CallWait::Within(FAR_SLACK))
    }

    fn described(&self, scope: &Scope) -> Described {
        let snapshot = scope.collection.snapshot();
        let parts = snapshot.parts();
        let io = scope.collection.working();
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

fn settings_shown(home: &Home, config: &Config) -> SettingsShown {
    SettingsShown { file: home.folder.join(CONFIG).to_string_lossy().into_owned(), changed: changed(config) }
}

fn noted(note: Option<String>, more: impl Iterator<Item = String>) -> Option<String> {
    more.fold(note, |note, why| Some(further(note, why)))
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
