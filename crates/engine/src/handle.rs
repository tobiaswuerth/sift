use std::sync::Arc;
use std::time::Duration;

use sift_core::time::Deadline;
use sift_index::scan::covered;
use sift_sched::pool::{Alongside, alongside};
use sift_search::answer::{Answer, Request, Scope};
use sift_search::fields::fields;
use sift_search::read::{Excerpt, read};
use sift_search::search;

use crate::call::{Call, MOST_POINTERS, Reading, Searched, Syncing};
use crate::config::Origin;
use crate::door;
use crate::engine::Engine;
use crate::far::{self, Distant, merged};
use crate::fault::Fault;
use crate::jobs::Order;
use crate::reply::{Described, Detail, Documents, Missed, Status, Synced};
use crate::setup::{Scoped, Setup};

const FAR_SLACK: Duration = Duration::from_secs(2);
const TRANSIT: Duration = Duration::from_millis(50);

pub(crate) struct Handling<'a> {
    pub(crate) engine: &'a Engine,
    pub(crate) setup: Arc<Setup>,
}

impl Handling<'_> {
    pub(crate) fn search(&self, searched: &Searched) -> Result<Answer, Fault> {
        let Scoped { scopes, distant, broken } = self.setup.scoped(&searched.collections)?.filled()?;
        let span = searched.deadline.unwrap_or(self.engine.options.deadline);
        let learned = self.setup.learned(&scopes);
        let deadline = Deadline::within(self.engine.home.clock.as_ref(), span);
        let request = Request {
            queries: searched.queries.clone(),
            size: searched.size,
            filter: searched.filter.clone(),
            compact: searched.compact,
            fields: searched.fields.clone(),
        };
        let far = self.engine.far.as_ref();
        let calls: Vec<_> = distant
            .iter()
            .map(|distant| {
                let call = Call::Search(Searched {
                    collections: vec![distant.remote.collection.clone()],
                    deadline: Some(span.saturating_sub(span / 5)),
                    ..searched.clone()
                });
                move || far.call(&distant.remote, &call, span + TRANSIT)
            })
            .collect();
        let Alongside { jobs: called, main: local } = alongside(calls, || {
            (!scopes.is_empty()).then(|| search(&self.engine.pool, &scopes, &request, deadline, &learned))
        });
        let mut answers = Vec::new();
        if let Some(local) = local {
            answers.push(local?);
        }
        answers.extend(distant.iter().zip(called).map(|(distant, called)| distant.answered(called)));
        let mut merged = merged(answers, searched.size, searched.compact);
        let notes = broken.iter().map(|broken| format!("{} was left out: {}", broken.name, broken.fault));
        let notes: Vec<String> = notes.chain(merged.partial.take()).collect();
        merged.partial = (!notes.is_empty()).then(|| notes.join("; "));
        Ok(merged)
    }

    pub(crate) fn read(&self, reading: &Reading) -> Result<Documents, Fault> {
        if reading.pointers.is_empty() || reading.pointers.len() > MOST_POINTERS {
            let given = reading.pointers.len();
            return Err(Fault::Refused(format!("give between 1 and {MOST_POINTERS} pointers, not {given}")));
        }
        let scoped = self.setup.scoped(&[])?;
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
                    budget = budget.saturating_sub(lines.at.len() + lines.text.len());
                    documents.read.push(lines);
                }
                Err(fault) => documents.failed.push(Missed { pointer: pointer.clone(), reason: fault.to_string() }),
            }
        }
        Ok(documents)
    }

    fn lines(&self, scoped: &Scoped, pointer: &str, wanted: Excerpt<'_>) -> Result<sift_search::answer::Lines, Fault> {
        let within = |name: &str| pointer.strip_prefix(name).is_some_and(|rest| rest.starts_with('/'));
        if let Some(broken) = scoped.broken.iter().find(|broken| within(&broken.name)) {
            return Err(broken.fault.clone());
        }
        let span = self.engine.options.deadline;
        if let Some((distant, rest)) =
            scoped.distant.iter().find_map(|distant| Some((distant, distant.within(pointer)?)))
        {
            return distant.read(self.engine.far.as_ref(), rest, wanted, span + FAR_SLACK);
        }
        let deadline = Deadline::within(self.engine.home.clock.as_ref(), span);
        Ok(read(&scoped.scopes, pointer, wanted, deadline)?)
    }

    pub(crate) fn collections(&self) -> Result<Vec<Described>, Fault> {
        let Scoped { scopes, distant, broken } = self.setup.scoped(&[])?;
        let mut listed: Vec<Described> = scopes.iter().map(|scope| self.described(scope)).collect();
        listed.extend(self.far_described(&distant));
        listed.extend(broken.iter().map(|broken| self.setup.faulty(broken)));
        listed.sort_by(|one, other| one.name.cmp(&other.name));
        Ok(listed)
    }

    pub(crate) fn sync(&self, syncing: &Syncing) -> Result<Vec<Synced>, Fault> {
        let Scoped { scopes, distant, broken } = self.setup.scoped(&syncing.collections)?;
        let mut started = Vec::new();
        for scope in &scopes {
            let Some(folder) = self.setup.config.collections.get(&scope.name).and_then(Origin::folder) else {
                continue;
            };
            started.push(self.engine.jobs.start(Order {
                name: scope.name.clone(),
                collection: Arc::clone(&scope.collection),
                folder: folder.to_owned(),
                pool: Arc::clone(&self.engine.pool),
                encoders: Arc::clone(&self.setup.encoders),
            })?);
        }
        let far = self.engine.far.as_ref();
        let calls: Vec<_> = distant
            .iter()
            .map(|distant| {
                let collections = vec![distant.remote.collection.clone()];
                let call = Call::Sync(Syncing { collections, ..syncing.clone() });
                move || far.call(&distant.remote, &call, syncing.patience + FAR_SLACK)
            })
            .collect();
        let Alongside { jobs: called, main: mut synced } =
            alongside(calls, || self.engine.jobs.wait(&started, syncing.wait, syncing.patience));
        synced.extend(broken.iter().map(|broken| Synced::failed(&broken.name, &broken.fault)));
        synced.extend(distant.iter().zip(called).map(|(distant, called)| distant.synced(called)));
        Ok(synced)
    }

    pub(crate) fn status(&self) -> Result<Status, Fault> {
        let Scoped { scopes, distant, broken } = self.setup.scoped(&[])?;
        let mut collections = Vec::new();
        for scope in &scopes {
            let snapshot = scope.collection.snapshot();
            let manifest = snapshot.manifest();
            let progress = self.engine.jobs.progress(&scope.name);
            collections.push(Detail {
                described: self.described(scope),
                manifest: manifest.number,
                segments: u64::try_from(snapshot.parts().len()).unwrap_or(u64::MAX),
                dead: snapshot.parts().iter().map(|part| u64::from(part.dead.count())).sum(),
                encoder: manifest.encoder.map(|key| key.to_string()),
                stages: progress.stages,
                last: progress.last,
            });
        }
        Ok(Status {
            home: self.engine.home.folder.to_string_lossy().into_owned(),
            model: self.setup.encoders.status(),
            ranker: self.setup.rankers.status(),
            door: door::found(&self.engine.home).map(|door| door.address),
            collections,
            remote: self.far_described(&distant),
            broken: broken.iter().map(|broken| self.setup.faulty(broken)).collect(),
        })
    }

    fn far_described(&self, distant: &[Distant]) -> Vec<Described> {
        far::described(self.engine.far.as_ref(), distant, self.engine.options.deadline + FAR_SLACK)
    }

    fn described(&self, scope: &Scope) -> Described {
        let snapshot = scope.collection.snapshot();
        let parts = snapshot.parts();
        let (fields, fault) = match fields(scope.collection.patient(), &snapshot) {
            Ok(fields) => (fields, None),
            Err(failure) => (Vec::new(), Some(failure.to_string())),
        };
        Described {
            name: scope.name.clone(),
            source: self.setup.source(&scope.name),
            documents: snapshot.manifest().documents,
            passages: parts.iter().map(|part| u64::from(part.dead.rows() - part.dead.count())).sum(),
            encoded: parts.iter().map(|part| u64::from(covered(&part.vectors))).sum(),
            fields,
            syncing: self.engine.jobs.phase(&scope.name),
            fault,
        }
    }
}
