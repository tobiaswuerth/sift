use std::collections::HashSet;
use std::ops::Range;
use std::sync::Arc;

use sift_core::num::{at, wide};
use sift_core::rows::RowSet;
use sift_core::time::Deadline;
use sift_index::best::Found;
use sift_index::collection::Collection;
use sift_index::probe::{
    ESTIMATED_LOT, Guess, Guessed, Nearby, RANKED_LOT, RESCORED, RESCORED_LOT, chosen, even, guessed, leading, ranked,
    reach,
};
use sift_index::scan::{Near, Sought, admitted, rescored, scanned};
use sift_index::snapshot::Part;
use sift_index::vectors::{Vectors, shortened};
use sift_sched::pool::{Job, Lost};
use sift_store::failure::Failure;
use sift_store::files::Io;

use crate::asked::{Asked, end_of_leg, halfway};
use crate::gather::{Candidate, GATHER, Gathered, Site, best_first};
use crate::phrases::{Checked, Quotes, checked};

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

enum Outset {
    Scanned(Checked),
    Ranked(Vec<Nearby>),
}

type Chore<T> = Job<Result<T, Failure>>;

struct Weighed {
    checked: Checked,
    blank: Vec<u32>,
}

struct Shelved<T> {
    shelf: usize,
    held: T,
}

fn work<T: Send + 'static>(
    until: Deadline,
    shelf: &Shelf,
    task: impl FnOnce(&Shelf, Io<'_>) -> Result<T, Failure> + Send + 'static,
) -> Chore<T> {
    let shelf = shelf.clone();
    Box::new(move || task(&shelf, shelf.collection.io(until)))
}

fn scored(near: &[Near]) -> Vec<Found> {
    near.iter().map(|near| Found { row: near.row, score: f64::from(near.score) }).collect()
}

fn held(shelf: &Shelf, io: Io<'_>, scored: Checked) -> Result<Checked, Failure> {
    if shelf.phrases.is_empty() {
        return Ok(scored);
    }
    let quotes = Quotes { io, part: &shelf.part, phrases: &shelf.phrases, most: GATHER };
    let checked = checked(&quotes, scored.found, &mut || io.deadline.passed(shelf.collection.clock()))?;
    Ok(Checked { whole: checked.whole && scored.whole, ..checked })
}

fn scan(until: Deadline, shelf: &Shelf) -> Chore<Outset> {
    work(until, shelf, move |shelf, io| {
        let clock = shelf.collection.clock();
        let scanning = halfway(clock, until);
        let sought = Sought { query: &shelf.query, keep: GATHER, barred: &shelf.excluded };
        let near = scanned(io, &shelf.vectors, &sought, &mut || scanning.passed(clock))?;
        held(shelf, io, Checked { found: scored(&near.found), whole: near.whole }).map(Outset::Scanned)
    })
}

fn levelled(score: i32, width: u32) -> i32 {
    let level = i64::from(score).saturating_mul(COMMON_WIDTH).checked_div(i64::from(width)).unwrap_or(0);
    i32::try_from(level).unwrap_or(if level < 0 { i32::MIN } else { i32::MAX })
}

fn rank(until: Deadline, shelf: &Shelf, clusters: Range<usize>, reach: u64) -> Chore<Outset> {
    work(until, shelf, move |shelf, io| {
        let mut near = ranked(io, &shelf.vectors, &shelf.query, &clusters, reach)?;
        for cluster in &mut near {
            cluster.score = levelled(cluster.score, shelf.vectors.width());
        }
        Ok(Outset::Ranked(near))
    })
}

fn guess(until: Deadline, estimating: Deadline, shelf: &Shelf, clusters: Vec<u32>) -> Chore<Guessed> {
    work(until, shelf, move |shelf, io| {
        let mut late = || estimating.passed(shelf.collection.clock());
        let query = shortened(&shelf.query, shelf.vectors.clustering().short);
        let sought = Sought { query: &query, keep: RESCORED, barred: &shelf.excluded };
        guessed(io, &shelf.vectors, &sought, &clusters, &mut late)
    })
}

fn weigh(until: Deadline, shelf: &Shelf, mut rows: Vec<u32>) -> Chore<Weighed> {
    work(until, shelf, move |shelf, io| {
        let near = rescored(io, &shelf.vectors, &shelf.query, &rows)?;
        let sound: HashSet<u32> = near.iter().map(|near| near.row.saturating_sub(shelf.vectors.first())).collect();
        rows.retain(|row| !sound.contains(row));
        let checked = held(shelf, io, Checked { found: scored(&near), whole: true })?;
        Ok(Weighed { checked, blank: rows })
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
    until: Deadline,
    shelves: &'a [Shelf],
    reaches: Vec<Option<u64>>,
    found: Vec<Gathered>,
}

impl Sweep<'_, '_> {
    fn settled<T>(&mut self, site: Site, answered: Result<Result<T, Failure>, Lost>) -> Option<T> {
        match answered {
            Ok(Ok(value)) => return Some(value),
            Ok(Err(Failure::Late(_))) | Err(Lost::Late) => self.cut(site.phrasing),
            Ok(Err(failure)) => self.asked.note_unread(site.scope, &failure),
            Err(Lost::Broke(_)) => self.asked.note_break(site.scope),
        }
        None
    }

    fn cut(&mut self, phrasing: usize) {
        let Some(gathered) = self.found.get_mut(phrasing) else { return };
        gathered.whole = false;
    }

    fn run<T: Send + 'static>(&mut self, errands: Vec<Shelved<Chore<T>>>) -> Vec<Shelved<T>> {
        let (places, chores): (Vec<usize>, _) = errands.into_iter().map(|errand| (errand.shelf, errand.held)).unzip();
        let replies = self.asked.pool.urgent(self.asked.deadline, chores);
        let shelves = self.shelves;
        let answered = places.into_iter().zip(replies).filter_map(|(shelf, answered)| {
            let site = shelves.get(shelf)?.site;
            self.settled(site, answered).map(|held| Shelved { shelf, held })
        });
        answered.collect()
    }

    fn keep(&mut self, place: usize, checked: &Checked) {
        let Some(Site { phrasing, scope, part }) = self.shelves.get(place).map(|shelf| shelf.site) else { return };
        let Some(gathered) = self.found.get_mut(phrasing) else { return };
        gathered.whole &= checked.whole;
        let rows = checked.found.iter();
        gathered.candidates.extend(rows.map(|row| Candidate { score: row.score, scope, part, row: row.row }));
    }

    fn reach(&self, site: Site) -> Option<u64> {
        self.reaches.get(site.phrasing).copied().flatten()
    }

    fn open(&mut self) -> Vec<Shelved<Vec<Nearby>>> {
        let mut queued = Vec::new();
        for (place, shelf) in self.shelves.iter().enumerate() {
            match (shelf.clustered(), self.reach(shelf.site)) {
                (false, _) => queued.push(Shelved { shelf: place, held: scan(self.until, shelf) }),
                (true, Some(reach)) => {
                    let cut = even(at(shelf.vectors.clustering().clusters), RANKED_LOT).into_iter();
                    queued.extend(cut.map(|lot| Shelved { shelf: place, held: rank(self.until, shelf, lot, reach) }));
                }
                (true, None) => {}
            }
        }
        let mut rankings = Vec::new();
        for Shelved { shelf, held } in self.run(queued) {
            match held {
                Outset::Ranked(ranking) => rankings.push(Shelved { shelf, held: ranking }),
                Outset::Scanned(checked) => self.keep(shelf, &checked),
            }
        }
        rankings
    }

    fn estimate(&mut self, rankings: &[Shelved<Vec<Nearby>>]) -> Vec<Shelved<Vec<Guess>>> {
        let shelves = self.shelves;
        let mut picked: Vec<Vec<u32>> = shelves.iter().map(|_| Vec::new()).collect();
        for (phrasing, reach) in self.reaches.iter().enumerate() {
            join(&mut picked, rankings, chosen(&own(shelves, phrasing, rankings), reach.unwrap_or(0)));
        }
        let (estimating, mut queued) = (halfway(self.asked.clock, self.until), Vec::new());
        for (place, (shelf, clusters)) in shelves.iter().zip(&mut picked).enumerate() {
            clusters.sort_unstable();
            queued.extend(lots(place, clusters, ESTIMATED_LOT, |lot| guess(self.until, estimating, shelf, lot)));
        }
        let mut guesses: Vec<Shelved<Vec<Guess>>> =
            (0..shelves.len()).map(|shelf| Shelved { shelf, held: Vec::new() }).collect();
        for Shelved { shelf, held } in self.run(queued) {
            self.keep(shelf, &Checked { found: Vec::new(), whole: held.whole });
            let Some(own) = guesses.get_mut(shelf) else { continue };
            own.held.extend(held.found);
        }
        guesses
    }

    fn close(&mut self, guesses: &[Shelved<Vec<Guess>>], words: &[Gathered]) {
        let shelves = self.shelves;
        let direct = shelves.iter().map(|shelf| {
            let few = shelf.clustered() && self.reach(shelf.site).is_none();
            if few { admitted(&shelf.vectors, &shelf.excluded) } else { Vec::new() }
        });
        let mut rows: Vec<Vec<u32>> = direct.collect();
        for phrasing in 0..self.reaches.len() {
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
            let most = if shelf.phrases.is_empty() { RESCORED_LOT } else { own.len() };
            queued.extend(lots(place, &own, most, |lot| weigh(self.until, shelf, lot)));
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
    let reaches = reaches(shelves, found.len());
    let mut sweep = Sweep { asked, until: end_of_leg(asked), shelves, reaches, found };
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
