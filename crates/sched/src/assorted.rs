use std::collections::BTreeMap;
use std::time::Duration;

use sift_core::time::Moment;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Weighting<W> {
    weight: W,
    turn: i64,
}

impl<W> Weighting<W> {
    const fn first(weight: W) -> Self {
        Self { weight, turn: i64::MIN }
    }
}

#[derive(Clone, Copy)]
pub struct AlikeRuns<'a> {
    pub alike: &'a dyn Fn(u64) -> u64,
    pub span: Duration,
}

#[derive(Clone, Copy)]
struct RunGoing<W> {
    weight: W,
    since: Moment,
}

pub struct Assorted<W, T> {
    turns: BTreeMap<i64, W>,
    held: BTreeMap<Weighting<W>, T>,
    run: Option<RunGoing<W>>,
}

impl<W, T> Default for Assorted<W, T> {
    fn default() -> Self {
        Self { turns: BTreeMap::new(), held: BTreeMap::new(), run: None }
    }
}

fn alike<W: Copy + Ord + Into<u64>, T>(
    held: &BTreeMap<Weighting<W>, T>,
    weight: W,
    runs: &AlikeRuns<'_>,
) -> Vec<Weighting<W>> {
    let class = (runs.alike)(weight.into());
    let same = |weighting: &&Weighting<W>| (runs.alike)(weighting.weight.into()) == class;
    let lighter = held.range(..Weighting::first(weight)).map(|(weighting, _)| weighting).rev();
    let heavier = held.range(Weighting::first(weight)..).map(|(weighting, _)| weighting);
    let mut found: Vec<Weighting<W>> = lighter.take_while(same).chain(heavier.take_while(same)).copied().collect();
    found.sort_unstable_by_key(|weighting| weighting.turn);
    found
}

impl<W: Copy + Ord + Into<u64>, T> Assorted<W, T> {
    pub fn add(&mut self, weight: W, unit: T) {
        let turn = self.turns.last_key_value().map_or(0, |(last, _)| last.wrapping_add(1));
        self.hold(Weighting { weight, turn }, unit);
    }

    pub fn put_back(&mut self, weight: W, unit: T) {
        let turn = self.turns.first_key_value().map_or(0, |(first, _)| first.wrapping_sub(1));
        self.hold(Weighting { weight, turn }, unit);
    }

    fn hold(&mut self, weighting: Weighting<W>, unit: T) {
        self.turns.insert(weighting.turn, weighting.weight);
        self.held.insert(weighting, unit);
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.held.is_empty()
    }

    pub fn clear(&mut self) {
        self.turns.clear();
        self.held.clear();
        self.run = None;
    }

    pub fn take_in_runs(&mut self, fits: impl Fn(&[T], &T) -> bool, runs: &AlikeRuns<'_>, now: Moment) -> Vec<T> {
        let going = self.run.filter(|run| now.since(run.since) < runs.span);
        if let Some(full) = going.and_then(|run| self.take_full(run.weight, &fits, runs)) {
            return full;
        }
        self.run = self.turns.first_key_value().map(|(_, weight)| RunGoing { weight: *weight, since: now });
        let full = self.run.and_then(|run| self.take_full(run.weight, &fits, runs));
        full.unwrap_or_else(|| self.take(fits))
    }

    fn take_full(&mut self, weight: W, fits: &impl Fn(&[T], &T) -> bool, runs: &AlikeRuns<'_>) -> Option<Vec<T>> {
        let (mut taken, mut places) = (Vec::new(), Vec::new());
        for weighting in alike(&self.held, weight, runs) {
            if !self.held.get(&weighting).is_some_and(|next| taken.is_empty() || fits(&taken, next)) {
                break;
            }
            taken.extend(self.held.remove(&weighting));
            places.push(weighting);
        }
        if taken.last().is_some_and(|last| !fits(&taken, last)) {
            for weighting in places {
                self.turns.remove(&weighting.turn);
            }
            return Some(taken);
        }
        self.held.extend(places.into_iter().zip(taken));
        None
    }

    pub fn take(&mut self, fits: impl Fn(&[T], &T) -> bool) -> Vec<T> {
        let mut taken = Vec::new();
        let Some(anchor) = self.turns.first_key_value().map(|(_, weight)| *weight) else { return taken };
        while let Some(weighting) = self.nearest(anchor) {
            if !self.held.get(&weighting).is_some_and(|next| taken.is_empty() || fits(&taken, next)) {
                break;
            }
            self.turns.remove(&weighting.turn);
            taken.extend(self.held.remove(&weighting));
        }
        taken
    }

    fn nearest(&self, anchor: W) -> Option<Weighting<W>> {
        let lighter = self.held.range(..Weighting::first(anchor)).next_back();
        let below = lighter.and_then(|(weighting, _)| self.first_from(weighting.weight));
        let distance = |weighting: &Weighting<W>| weighting.weight.into().abs_diff(anchor.into());
        self.first_from(anchor).into_iter().chain(below).min_by_key(|weighting| (distance(weighting), weighting.turn))
    }

    fn first_from(&self, weight: W) -> Option<Weighting<W>> {
        self.held.range(Weighting::first(weight)..).next().map(|(weighting, _)| *weighting)
    }
}
