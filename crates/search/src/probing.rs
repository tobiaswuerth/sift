use std::collections::HashSet;
use std::ops::Range;
use std::sync::Arc;

use sift_core::num::{at, wide};
use sift_core::query::Query;
use sift_core::rows::RowSet;
use sift_index::best::Found;
use sift_index::collection::Collection;
use sift_index::probe::{
    ESTIMATED_LOT, Guess, Nearby, RANKED_LOT, RESCORED, RESCORED_LOT, Skimmed, chosen, compared, even, guessed,
    leading, least, likely, ranked, reach, skimmed,
};
use sift_index::scan::{Near, Sought, admitted, rescored, scanned};
use sift_index::snapshot::Part;
use sift_index::vectors::{Vectors, shortened};
use sift_index::words::Survey;
use sift_sched::pool::{Job, Lost};
use sift_store::failure::Failure;
use sift_store::files::Io;

use crate::asked::Asked;
use crate::gather::{Candidate, GATHER, Gathered, Site, best_first};
use crate::gleaning::gleaned;
use crate::phrases::Quotes;
use crate::side_by_side::HeldTogether;

const RESCUED: usize = 50;
const COMMON_WIDTH: i64 = 1 << 20;

#[derive(Clone)]
pub(crate) struct Shelf {
    pub(crate) site: Site,
    pub(crate) collection: Arc<Collection>,
    pub(crate) part: Part,
    pub(crate) vectors: Arc<Vectors>,
    pub(crate) excluded: Arc<RowSet>,
    pub(crate) query: Arc<Vec<f32>>,
    pub(crate) quoted: Arc<Query>,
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

enum Outset {
    Scanned(Vec<Found>),
    Ranked(Vec<Nearby>),
    Skimmed(Skimmed),
}

#[derive(Clone, Copy)]
struct Quota {
    entries: u64,
    likely: Option<u64>,
}

type Chore<T> = Job<Result<T, Failure>>;

struct Weighed {
    checked: Vec<Found>,
    blank: Vec<u32>,
}

struct Shelved<T> {
    shelf: usize,
    held: T,
}

fn work<T: Send + 'static>(
    shelf: &Shelf,
    task: impl FnOnce(&Shelf, Io<'_>) -> Result<T, Failure> + Send + 'static,
) -> Chore<T> {
    let shelf = shelf.clone();
    Box::new(move || task(&shelf, shelf.collection.working()))
}

fn scored(near: &[Near]) -> Vec<Found> {
    near.iter().map(|near| Found { row: near.row, score: f64::from(near.score) }).collect()
}

fn held(shelf: &Shelf, io: Io<'_>, scored: Vec<Found>, survey: &Survey) -> Result<Vec<Found>, Failure> {
    if shelf.quoted.required().is_empty() {
        return Ok(scored);
    }
    let quotes = Quotes { io, part: &shelf.part, query: &shelf.quoted, survey };
    let mut near = RowSet::empty(shelf.excluded.rows());
    for one in &scored {
        near.insert(one.row);
    }
    let words = HeldTogether::among(&quotes, near)?.words;
    gleaned(&quotes, &words, &scored, GATHER)
}

fn scan(shelf: &Shelf, survey: &Arc<Survey>) -> Chore<Outset> {
    let survey = Arc::clone(survey);
    work(shelf, move |shelf, io| {
        let sought = Sought { query: &shelf.query, keep: GATHER, barred: &shelf.excluded };
        let near = scanned(io, &shelf.vectors, &sought)?;
        held(shelf, io, scored(&near), &survey).map(Outset::Scanned)
    })
}

fn levelled(score: i32, width: u32) -> i32 {
    let level = i64::from(score).saturating_mul(COMMON_WIDTH).checked_div(i64::from(width)).unwrap_or(0);
    i32::try_from(level).unwrap_or(if level < 0 { i32::MIN } else { i32::MAX })
}

fn scaled(shelf: &Shelf, mut near: Vec<Nearby>) -> Vec<Nearby> {
    for cluster in &mut near {
        cluster.score = levelled(cluster.score, shelf.vectors.width());
    }
    near
}

fn rank(shelf: &Shelf, clusters: Range<usize>, quota: Quota, survey: &Arc<Survey>) -> Chore<Outset> {
    if quota.likely.is_some() {
        return work(shelf, move |shelf, io| skimmed(io, &shelf.vectors, &shelf.query, &clusters).map(Outset::Skimmed));
    }
    let survey = Arc::clone(survey);
    work(shelf, move |shelf, io| {
        survey.add_centres(wide(clusters.len()));
        let near = ranked(io, &shelf.vectors, &shelf.query, &clusters, quota.entries)?;
        Ok(Outset::Ranked(scaled(shelf, near)))
    })
}

fn compare(shelf: &Shelf, lot: Skimmed, least: u16, entries: u64, survey: &Arc<Survey>) -> Chore<Vec<Nearby>> {
    let survey = Arc::clone(survey);
    work(shelf, move |shelf, io| {
        let clusters = lot.likeliest(least);
        survey.add_centres(wide(clusters.len()));
        compared(io, &shelf.vectors, &shelf.query, &clusters, entries).map(|near| scaled(shelf, near))
    })
}

fn guess(shelf: &Shelf, clusters: Vec<u32>) -> Chore<Vec<Guess>> {
    work(shelf, move |shelf, io| {
        let query = shortened(&shelf.query, shelf.vectors.clustering().short);
        let sought = Sought { query: &query, keep: RESCORED, barred: &shelf.excluded };
        guessed(io, &shelf.vectors, &sought, &clusters)
    })
}

fn weigh(shelf: &Shelf, mut rows: Vec<u32>, survey: &Arc<Survey>) -> Chore<Weighed> {
    let survey = Arc::clone(survey);
    work(shelf, move |shelf, io| {
        let near = rescored(io, &shelf.vectors, &shelf.query, &rows)?;
        let sound: HashSet<u32> = near.iter().map(|near| near.row.saturating_sub(shelf.vectors.first())).collect();
        rows.retain(|row| !sound.contains(row));
        Ok(Weighed { checked: held(shelf, io, scored(&near), &survey)?, blank: rows })
    })
}

fn rescued<'a>(shelf: &'a Shelf, words: &'a [Gathered], turns: &[Range<usize>]) -> impl Iterator<Item = u32> + 'a {
    let phrasing = shelf.site.phrasing;
    let best = words.get(phrasing).map_or(&[][..], |gathered| gathered.candidates.as_slice());
    let turn = turns.get(phrasing).cloned().unwrap_or_default();
    best.iter().skip(turn.start).take(turn.len()).filter_map(|candidate| shelf.local(candidate))
}

fn following(
    shelves: &[Shelf],
    words: &[Gathered],
    turns: &[Range<usize>],
    blanks: &[Shelved<Vec<u32>>],
) -> Vec<Range<usize>> {
    let vacant = |phrasing: usize| {
        let own = blanks.iter().filter_map(|blank| {
            let shelf = shelves.get(blank.shelf).filter(|shelf| shelf.site.phrasing == phrasing)?;
            Some(rescued(shelf, words, turns).filter(|row| blank.held.contains(row)).count())
        });
        own.fold(0_usize, usize::saturating_add)
    };
    turns.iter().enumerate().map(|(phrasing, turn)| turn.end..turn.end.saturating_add(vacant(phrasing))).collect()
}

fn quotas(shelves: &[Shelf], phrasings: usize) -> Vec<Option<Quota>> {
    let budget = |phrasing: usize| {
        let own = shelves.iter().filter(|shelf| shelf.site.phrasing == phrasing && shelf.clustered());
        let (rows, passing) = own.fold((0_u64, 0_u64), |sum, shelf| {
            (sum.0.saturating_add(u64::from(shelf.vectors.rows())), sum.1.saturating_add(shelf.passing()))
        });
        let entries = reach(rows, passing);
        (passing > wide(RESCORED)).then(|| Quota { entries, likely: likely(rows, entries) })
    };
    (0..phrasings).map(budget).collect()
}

fn own<'a, T>(shelves: &[Shelf], phrasing: usize, shares: &'a [Shelved<Vec<T>>]) -> Vec<&'a [T]> {
    let ours = |share: &Shelved<Vec<T>>| shelves.get(share.shelf).is_some_and(|shelf| shelf.site.phrasing == phrasing);
    shares.iter().map(|share| if ours(share) { share.held.as_slice() } else { &[] }).collect()
}

fn join<T>(all: &mut [Vec<u32>], shares: &[Shelved<Vec<T>>], more: Vec<Vec<u32>>) {
    for (share, added) in shares.iter().zip(more) {
        let Some(held) = all.get_mut(share.shelf) else { continue };
        held.extend(added);
    }
}

fn lots<T>(shelf: usize, numbers: &[u32], most: usize, chore: impl Fn(Vec<u32>) -> Chore<T>) -> Vec<Shelved<Chore<T>>> {
    let cut = even(numbers.len(), most).into_iter().filter_map(|lot| numbers.get(lot));
    cut.map(|lot| Shelved { shelf, held: chore(lot.to_vec()) }).collect()
}

struct Sweep<'a, 'b> {
    asked: &'a Asked<'b>,
    shelves: &'a [Shelf],
    quotas: Vec<Option<Quota>>,
    found: Vec<Gathered>,
}

impl Sweep<'_, '_> {
    fn settled<T>(&self, site: Site, answered: Result<Result<T, Failure>, Lost>) -> Option<T> {
        match answered {
            Ok(Ok(value)) => return Some(value),
            Ok(Err(failure)) => self.asked.note_unread(site.scope, &failure),
            Err(Lost::Broke(_)) => self.asked.note_break(site.scope),
        }
        None
    }

    fn run<T: Send + 'static>(&self, errands: Vec<Shelved<Chore<T>>>) -> Vec<Shelved<T>> {
        let (places, chores): (Vec<usize>, _) = errands.into_iter().map(|errand| (errand.shelf, errand.held)).unzip();
        let replies = self.asked.pool.urgent(chores);
        let shelves = self.shelves;
        let answered = places.into_iter().zip(replies).filter_map(|(shelf, answered)| {
            let site = shelves.get(shelf)?.site;
            self.settled(site, answered).map(|held| Shelved { shelf, held })
        });
        answered.collect()
    }

    fn keep(&mut self, place: usize, checked: &[Found]) {
        let Some(Site { phrasing, scope, part }) = self.shelves.get(place).map(|shelf| shelf.site) else { return };
        let Some(gathered) = self.found.get_mut(phrasing) else { return };
        let rows = checked.iter();
        gathered.candidates.extend(rows.map(|row| Candidate { score: row.score, scope, part, row: row.row }));
    }

    fn quota(&self, site: Site) -> Option<Quota> {
        self.quotas.get(site.phrasing).copied().flatten()
    }

    fn open(&mut self) -> Vec<Shelved<Vec<Nearby>>> {
        let mut queued = Vec::new();
        for (place, shelf) in self.shelves.iter().enumerate() {
            match (shelf.clustered(), self.quota(shelf.site)) {
                (false, _) => queued.push(Shelved { shelf: place, held: scan(shelf, &self.asked.survey) }),
                (true, Some(quota)) => {
                    let cut = even(at(shelf.vectors.clustering().clusters), RANKED_LOT).into_iter();
                    let chore = |lot| rank(shelf, lot, quota, &self.asked.survey);
                    queued.extend(cut.map(|lot| Shelved { shelf: place, held: chore(lot) }));
                }
                (true, None) => {}
            }
        }
        let (mut rankings, mut lots) = (Vec::new(), Vec::new());
        for Shelved { shelf, held } in self.run(queued) {
            match held {
                Outset::Ranked(ranking) => rankings.push(Shelved { shelf, held: ranking }),
                Outset::Skimmed(lot) => lots.push(Shelved { shelf, held: lot }),
                Outset::Scanned(checked) => self.keep(shelf, &checked),
            }
        }
        rankings.extend(self.likeliest(lots));
        rankings
    }

    fn bars(&self, lots: &[Shelved<Skimmed>]) -> Vec<u16> {
        let shelves = self.shelves;
        let bar = |phrasing: usize, quota: Option<Quota>| {
            let ours = |shelf: &Shelf| shelf.site.phrasing == phrasing;
            let own = lots.iter().filter(|lot| shelves.get(lot.shelf).is_some_and(ours));
            least(own.map(|lot| &lot.held), quota.and_then(|quota| quota.likely).unwrap_or(0))
        };
        self.quotas.iter().enumerate().map(|(phrasing, quota)| bar(phrasing, *quota)).collect()
    }

    fn likeliest(&self, lots: Vec<Shelved<Skimmed>>) -> Vec<Shelved<Vec<Nearby>>> {
        let bars = self.bars(&lots);
        let queued = lots.into_iter().filter_map(|Shelved { shelf: place, held }| {
            let own = self.shelves.get(place)?;
            let (quota, bar) = (self.quota(own.site)?, *bars.get(own.site.phrasing)?);
            Some(Shelved { shelf: place, held: compare(own, held, bar, quota.entries, &self.asked.survey) })
        });
        self.run(queued.collect())
    }

    fn estimate(&self, rankings: &[Shelved<Vec<Nearby>>]) -> Vec<Shelved<Vec<Guess>>> {
        let shelves = self.shelves;
        let mut picked: Vec<Vec<u32>> = shelves.iter().map(|_| Vec::new()).collect();
        for (phrasing, quota) in self.quotas.iter().enumerate() {
            let entries = quota.map_or(0, |quota| quota.entries);
            join(&mut picked, rankings, chosen(&own(shelves, phrasing, rankings), entries));
        }
        let mut queued = Vec::new();
        for (place, (shelf, clusters)) in shelves.iter().zip(&mut picked).enumerate() {
            clusters.sort_unstable();
            queued.extend(lots(place, clusters, ESTIMATED_LOT, |lot| guess(shelf, lot)));
        }
        let mut guesses: Vec<Shelved<Vec<Guess>>> =
            (0..shelves.len()).map(|shelf| Shelved { shelf, held: Vec::new() }).collect();
        for Shelved { shelf, held } in self.run(queued) {
            let Some(own) = guesses.get_mut(shelf) else { continue };
            own.held.extend(held);
        }
        guesses
    }

    fn close(&mut self, guesses: &[Shelved<Vec<Guess>>], words: &[Gathered]) {
        let shelves = self.shelves;
        let direct = shelves.iter().map(|shelf| {
            let few = shelf.clustered() && self.quota(shelf.site).is_none();
            if few { admitted(&shelf.vectors, &shelf.excluded) } else { Vec::new() }
        });
        let mut rows: Vec<Vec<u32>> = direct.collect();
        for phrasing in 0..self.quotas.len() {
            join(&mut rows, guesses, leading(&own(shelves, phrasing, guesses), RESCORED));
        }
        let mut turns: Vec<Range<usize>> = words.iter().map(|_| 0..RESCUED).collect();
        while turns.iter().any(|turn| !turn.is_empty()) {
            for (shelf, held) in shelves.iter().zip(&mut rows) {
                held.extend(rescued(shelf, words, &turns));
            }
            let blanks = self.rescore(&mut rows);
            turns = following(shelves, words, &turns, &blanks);
        }
    }

    fn rescore(&mut self, rows: &mut [Vec<u32>]) -> Vec<Shelved<Vec<u32>>> {
        let mut queued = Vec::new();
        for (place, (shelf, held)) in self.shelves.iter().zip(rows).enumerate() {
            let mut own = std::mem::take(held);
            own.sort_unstable();
            own.dedup();
            let most = if shelf.quoted.required().is_empty() { RESCORED_LOT } else { own.len() };
            queued.extend(lots(place, &own, most, |lot| weigh(shelf, lot, &self.asked.survey)));
        }
        let mut blanks = Vec::new();
        for Shelved { shelf, held: Weighed { checked, blank } } in self.run(queued) {
            self.keep(shelf, &checked);
            blanks.push(Shelved { shelf, held: blank });
        }
        blanks
    }
}

pub(crate) fn swept(asked: &Asked<'_>, shelves: &[Shelf], words: &[Gathered]) -> Vec<Gathered> {
    let found: Vec<Gathered> = words.iter().map(|_| Gathered::EMPTY).collect();
    let quotas = quotas(shelves, found.len());
    let mut sweep = Sweep { asked, shelves, quotas, found };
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
    sweep.found
}
