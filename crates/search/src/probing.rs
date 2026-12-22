use std::fmt;
use std::sync::Arc;

use sift_core::num::{at, wide};
use sift_core::rows::RowSet;
use sift_index::best::Found;
use sift_index::collection::Collection;
use sift_index::probe::{Guess, Guessed, Nearby, RESCORED, chosen, guessed, leading, ranked, reach};
use sift_index::scan::{Near, Sought, admitted, rescored, scanned};
use sift_index::snapshot::Part;
use sift_index::vectors::Vectors;
use sift_sched::pool::{Job, Lost};
use sift_store::failure::Failure;
use sift_store::files::Io;

use crate::gather::{Asked, Candidate, GATHER, Gathered, Site, best_first};
use crate::phrases::{Checked, checked};

const RESCUED: usize = 50;

#[derive(Clone)]
pub(crate) struct Shelf {
    pub(crate) site: Site,
    pub(crate) collection: Arc<Collection>,
    pub(crate) part: Part,
    pub(crate) vectors: Arc<Vectors>,
    pub(crate) excluded: Arc<RowSet>,
    pub(crate) query: Arc<Vec<f32>>,
    pub(crate) phrases: Arc<Vec<Vec<String>>>,
}

impl Shelf {
    fn clustered(&self) -> bool {
        self.vectors.clustering().clusters > 0
    }

    fn end(&self) -> u32 {
        self.vectors.first().saturating_add(self.vectors.rows())
    }

    fn passing(&self) -> u64 {
        let (first, end) = (self.vectors.first(), self.end());
        let barred = self.excluded.below(end).saturating_sub(self.excluded.below(first));
        u64::from(self.vectors.rows().saturating_sub(barred))
    }

    fn local(&self, candidate: &Candidate) -> Option<u32> {
        let here = candidate.scope == self.site.scope && candidate.part == self.site.part;
        let within = (self.vectors.first()..self.end()).contains(&candidate.row);
        (here && within).then(|| candidate.row.saturating_sub(self.vectors.first()))
    }
}

pub(crate) struct Scanning {
    pub(crate) found: Vec<Gathered>,
    pub(crate) faults: Vec<String>,
}

enum Outset {
    Scanned(Checked),
    Ranked(Vec<Nearby>),
}

type Chore<T> = Job<Result<T, Failure>>;
type Late<'a> = dyn FnMut() -> bool + 'a;

fn work<T: Send + 'static>(
    asked: &Asked<'_>,
    shelf: &Shelf,
    task: impl FnOnce(&Shelf, Io<'_>, &mut Late<'_>) -> Result<T, Failure> + Send + 'static,
) -> Chore<T> {
    let deadline = asked.deadline;
    let shelf = shelf.clone();
    Box::new(move || {
        let mut late = || deadline.passed(shelf.collection.clock());
        task(&shelf, shelf.collection.io(deadline), &mut late)
    })
}

fn scored(near: &[Near]) -> Vec<Found> {
    near.iter().map(|near| Found { row: near.row, score: f64::from(near.score) }).collect()
}

fn held(shelf: &Shelf, io: Io<'_>, scored: Checked) -> Result<Checked, Failure> {
    if shelf.phrases.is_empty() {
        return Ok(scored);
    }
    let checked = checked(io, &shelf.part, &shelf.phrases, scored.found, GATHER)?;
    Ok(Checked { whole: checked.whole && scored.whole, ..checked })
}

fn scan(asked: &Asked<'_>, shelf: &Shelf) -> Chore<Outset> {
    work(asked, shelf, |shelf, io, late| {
        let sought = Sought { query: &shelf.query, keep: GATHER, barred: &shelf.excluded };
        let near = scanned(io, &shelf.vectors, &sought, late)?;
        held(shelf, io, Checked { found: scored(&near.found), whole: near.whole }).map(Outset::Scanned)
    })
}

fn rank(asked: &Asked<'_>, shelf: &Shelf, reach: u64) -> Chore<Outset> {
    work(asked, shelf, move |shelf, io, _| ranked(io, &shelf.vectors, &shelf.query, reach).map(Outset::Ranked))
}

fn guess(asked: &Asked<'_>, shelf: &Shelf, clusters: Vec<u32>) -> Chore<Guessed> {
    work(asked, shelf, move |shelf, io, late| {
        let sought = Sought { query: &shelf.query, keep: RESCORED, barred: &shelf.excluded };
        guessed(io, &shelf.vectors, &sought, &clusters, late)
    })
}

fn rescore(asked: &Asked<'_>, shelf: &Shelf, rows: Vec<u32>) -> Chore<Checked> {
    work(asked, shelf, move |shelf, io, _| {
        let near = rescored(io, &shelf.vectors, &shelf.query, &rows)?;
        held(shelf, io, Checked { found: scored(&near), whole: true })
    })
}

fn unread(asked: &Asked<'_>, site: Site, why: &dyn fmt::Display) -> String {
    let name = asked.held.get(at(site.scope)).map_or("a collection", |held| held.name.as_str());
    format!("the meaning of {name} is left out where it reads {why}")
}

fn reaches(shelves: &[Shelf], phrasings: usize) -> Vec<Option<u64>> {
    let budget = |phrasing: usize| {
        let own = shelves.iter().filter(|shelf| shelf.site.phrasing == phrasing && shelf.clustered());
        let (rows, passing) = own.fold((0_u64, 0_u64), |sum, shelf| {
            (sum.0.saturating_add(u64::from(shelf.vectors.rows())), sum.1.saturating_add(shelf.passing()))
        });
        (passing > wide(RESCORED)).then(|| reach(rows, passing))
    };
    (0..phrasings).map(budget).collect()
}

fn own<'a, T>(shelves: &[Shelf], phrasing: usize, held: &'a [Vec<T>]) -> Vec<&'a [T]> {
    let masked = shelves.iter().zip(held).map(
        |(shelf, each)| {
            if shelf.site.phrasing == phrasing { each.as_slice() } else { &[] }
        },
    );
    masked.collect()
}

fn join(all: &mut [Vec<u32>], more: Vec<Vec<u32>>) {
    for (held, added) in all.iter_mut().zip(more) {
        held.extend(added);
    }
}

struct Sweep<'a, 'b> {
    asked: &'a Asked<'b>,
    shelves: &'a [Shelf],
    reaches: Vec<Option<u64>>,
    found: Vec<Gathered>,
    faults: Vec<String>,
}

impl Sweep<'_, '_> {
    fn settled<T>(&mut self, site: Site, answered: Result<Result<T, Failure>, Lost>) -> Option<T> {
        match answered {
            Ok(Ok(value)) => return Some(value),
            Ok(Err(Failure::Late(_))) | Err(Lost::Late) => self.cut(site.phrasing),
            Ok(Err(failure)) => {
                self.asked.wound(Some(&failure));
                self.faults.push(unread(self.asked, site, &failure));
            }
            Err(broke) => self.faults.push(unread(self.asked, site, &broke)),
        }
        None
    }

    fn cut(&mut self, phrasing: usize) {
        let Some(gathered) = self.found.get_mut(phrasing) else { return };
        gathered.whole = false;
    }

    fn run<T: Send + 'static>(&mut self, queued: Vec<Option<Chore<T>>>) -> Vec<Option<T>> {
        let wanted: Vec<bool> = queued.iter().map(Option::is_some).collect();
        let replies = self.asked.pool.urgent(self.asked.deadline, queued.into_iter().flatten().collect());
        let mut replies = replies.into_iter();
        let shelves = self.shelves;
        let each = wanted.iter().zip(shelves).map(|(wanted, shelf)| {
            let reply = wanted.then(|| replies.next()).flatten();
            reply.and_then(|answered| self.settled(shelf.site, answered))
        });
        each.collect()
    }

    fn keep(&mut self, site: Site, checked: &Checked) {
        let Some(gathered) = self.found.get_mut(site.phrasing) else { return };
        gathered.whole &= checked.whole;
        let Site { scope, part, .. } = site;
        let rows = checked.found.iter();
        gathered.candidates.extend(rows.map(|row| Candidate { score: row.score, scope, part, row: row.row }));
    }

    fn reach(&self, site: Site) -> Option<u64> {
        self.reaches.get(site.phrasing).copied().flatten()
    }

    fn open(&mut self) -> Vec<Vec<Nearby>> {
        let queued = self.shelves.iter().map(|shelf| match (shelf.clustered(), self.reach(shelf.site)) {
            (false, _) => Some(scan(self.asked, shelf)),
            (true, Some(reach)) => Some(rank(self.asked, shelf, reach)),
            (true, None) => None,
        });
        let opened = self.run(queued.collect());
        let shelves = self.shelves;
        let rankings = shelves.iter().zip(opened).map(|(shelf, opening)| match opening {
            Some(Outset::Ranked(ranking)) => ranking,
            Some(Outset::Scanned(checked)) => {
                self.keep(shelf.site, &checked);
                Vec::new()
            }
            None => Vec::new(),
        });
        rankings.collect()
    }

    fn estimate(&mut self, rankings: &[Vec<Nearby>]) -> Vec<Vec<Guess>> {
        let shelves = self.shelves;
        let mut picked: Vec<Vec<u32>> = shelves.iter().map(|_| Vec::new()).collect();
        for (phrasing, reach) in self.reaches.iter().enumerate() {
            join(&mut picked, chosen(&own(shelves, phrasing, rankings), reach.unwrap_or(0)));
        }
        let queued = shelves
            .iter()
            .zip(picked)
            .map(|(shelf, clusters)| (!clusters.is_empty()).then(|| guess(self.asked, shelf, clusters)));
        let estimated = self.run(queued.collect());
        let found = shelves.iter().zip(estimated).map(|(shelf, read)| {
            let Guessed { found, whole } = read.unwrap_or(Guessed { found: Vec::new(), whole: true });
            self.keep(shelf.site, &Checked { found: Vec::new(), whole });
            found
        });
        found.collect()
    }

    fn close(&mut self, guesses: &[Vec<Guess>], words: &[Gathered]) {
        let shelves = self.shelves;
        let direct = shelves.iter().map(|shelf| {
            let few = shelf.clustered() && self.reach(shelf.site).is_none();
            if few { admitted(&shelf.vectors, &shelf.excluded) } else { Vec::new() }
        });
        let mut rows: Vec<Vec<u32>> = direct.collect();
        for phrasing in 0..self.reaches.len() {
            join(&mut rows, leading(&own(shelves, phrasing, guesses), RESCORED));
        }
        for (shelf, held) in shelves.iter().zip(&mut rows) {
            let best = words.get(shelf.site.phrasing).map_or(&[][..], |gathered| gathered.candidates.as_slice());
            held.extend(best.iter().take(RESCUED).filter_map(|candidate| shelf.local(candidate)));
            held.sort_unstable();
            held.dedup();
        }
        let queued =
            shelves.iter().zip(rows).map(|(shelf, held)| (!held.is_empty()).then(|| rescore(self.asked, shelf, held)));
        let scored = self.run(queued.collect());
        for (shelf, checked) in shelves.iter().zip(scored) {
            let Some(checked) = checked else { continue };
            self.keep(shelf.site, &checked);
        }
    }
}

pub(crate) fn swept(asked: &Asked<'_>, shelves: &[Shelf], words: &[Gathered]) -> Scanning {
    let found: Vec<Gathered> = words.iter().map(|_| Gathered::EMPTY).collect();
    let reaches = reaches(shelves, found.len());
    let mut sweep = Sweep { asked, shelves, reaches, found, faults: Vec::new() };
    let rankings = sweep.open();
    let guesses = sweep.estimate(&rankings);
    sweep.close(&guesses, words);
    for gathered in &mut sweep.found {
        let candidates = &mut gathered.candidates;
        candidates.sort_by_key(Candidate::at);
        candidates.dedup_by_key(|candidate| candidate.at());
        best_first(candidates);
        candidates.truncate(GATHER);
    }
    sweep.faults.sort_unstable();
    sweep.faults.dedup();
    Scanning { found: sweep.found, faults: sweep.faults }
}
