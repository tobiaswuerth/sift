use crate::ascending::{found_in, partition_from};
use crate::postings::TOP;
use crate::reading::{Failure, Picked, Reached, Reader, Scored, chosen};
use crate::scoring::{Expression, Mask, Present, may_reach, unreached_alone};

pub struct Leaf {
    pub places: Vec<i64>,
    pub scores: Vec<f64>,
    pub ranges: Vec<i64>,
    pub parts: Vec<usize>,
    pub bounding: f64,
    pub weight: f64,
    pub size: usize,
}

pub struct Grouping<'a> {
    pub reader: Reader<'a>,
    pub leaves: Vec<Leaf>,
    pub expression: Expression,
    pub reached: Reached,
}

type Runs = Vec<Option<Scored>>;

impl Leaf {
    fn most(&self) -> f64 {
        self.bounding * TOP
    }

    fn exact_within(&self, ranges: &[i64]) -> Scored {
        let (mut places, mut scores, mut low) = (Vec::new(), Vec::new(), 0usize);
        for &range in ranges {
            low = partition_from(&self.ranges, low, |&each| each < range);
            let high = partition_from(&self.ranges, low, |&each| each <= range);
            places.extend_from_slice(&self.places[low..high]);
            scores.extend_from_slice(&self.scores[low..high]);
        }
        (places, scores)
    }
}

fn distinct(places: &[i64], shift: u32) -> Vec<i64> {
    let mut found: Vec<i64> = Vec::new();
    for &place in places {
        if found.last() != Some(&(place >> shift)) {
            found.push(place >> shift);
        }
    }
    found
}

fn joined(parts: Vec<Scored>) -> Scored {
    let mut paired: Vec<(i64, f64)> = parts
        .into_iter()
        .flat_map(|(places, scores)| places.into_iter().zip(scores))
        .collect();
    paired.sort_by_key(|each| each.0);
    paired.into_iter().unzip()
}

fn located<'a, K: Ord>(keys: &'a [K], found: &'a [K], scores: &'a [f64]) -> impl Iterator<Item = (usize, f64)> + 'a {
    let mut at = found_in(keys);
    found
        .iter()
        .zip(scores)
        .filter_map(move |(key, &score)| at(key).map(|at| (at, score)))
}

fn run_at(places: &[i64], run: Scored) -> Scored {
    let mut at = found_in(places);
    run.0
        .into_iter()
        .zip(run.1)
        .filter(|each| at(&each.0).is_some())
        .unzip()
}

fn added(sums: &mut [f64], places: &[i64], run: &Scored, bounding: f64) {
    for (at, score) in located(places, &run.0, &run.1) {
        sums[at] += bounding * score;
    }
}

fn summed(leaves: &[Leaf], runs: &Runs, places: &[i64]) -> Vec<f64> {
    let mut total = vec![0.0; places.len()];
    for (leaf, run) in leaves.iter().zip(runs) {
        if let Some(run) = run {
            added(&mut total, places, run, leaf.bounding);
        }
    }
    total
}

fn scoring(places: &[i64], run: Option<&Scored>) -> (Present, Vec<f64>) {
    let found = run.map(|run| located(places, &run.0, &run.1).filter(|each| each.1 > 0.0));
    found.into_iter().flatten().unzip()
}

fn kept(keep: &[bool], values: &[f64]) -> Vec<f64> {
    keep.iter()
        .zip(values)
        .filter(|each| *each.0)
        .map(|each| *each.1)
        .collect()
}

fn kept_places(keep: &[bool], places: &[i64]) -> Vec<i64> {
    keep.iter()
        .zip(places)
        .filter(|each| *each.0)
        .map(|each| *each.1)
        .collect()
}

fn held_at(eager: &[usize], found: Vec<Scored>, leaves: usize) -> (Vec<i64>, Runs) {
    let mut places: Vec<i64> = found.iter().flat_map(|(here, _)| here.iter().copied()).collect();
    places.sort_unstable();
    places.dedup();
    let mut runs: Runs = vec![None; leaves];
    for (&leaf, here) in eager.iter().zip(found) {
        runs[leaf] = Some(here);
    }
    (places, runs)
}

impl Grouping<'_> {
    fn within(&mut self, wanted: &[(usize, &[i64])]) -> Result<Vec<Scored>, Failure> {
        let mut asked: Vec<(usize, Vec<usize>)> = Vec::new();
        let mut owners: Vec<usize> = Vec::new();
        for (at, (leaf, ranges)) in wanted.iter().enumerate() {
            for &part in &self.leaves[*leaf].parts {
                let picked = chosen(self.reader.store.parts[part].ranges.ids(), ranges);
                if !picked.is_empty() {
                    asked.push((part, picked));
                    owners.push(at);
                }
            }
        }
        let gathered: Vec<Picked> = self.reader.postings(&asked)?;
        let read = self.reader.scores(gathered)?;
        let mut each: Vec<Vec<Scored>> = wanted
            .iter()
            .map(|(leaf, ranges)| vec![self.leaves[*leaf].exact_within(ranges)])
            .collect();
        for (owner, scored) in owners.into_iter().zip(read) {
            each[owner].push(scored);
        }
        Ok(each.into_iter().map(joined).collect())
    }

    fn offer(&mut self, keep: &[bool], places: &[i64], scores: &[f64]) -> Result<(), Failure> {
        let places = kept_places(keep, places);
        if places.is_empty() {
            return Ok(());
        }
        self.reached = self.reader.reads.offered(&places, &kept(keep, scores))?;
        Ok(())
    }

    fn lazy(&self) -> Vec<usize> {
        if !self.expression.flat() {
            return Vec::new();
        }
        let mut ascending: Vec<usize> = (0..self.leaves.len()).collect();
        ascending.sort_by(|&one, &other| self.leaves[one].most().total_cmp(&self.leaves[other].most()));
        let mosts: Vec<f64> = ascending.iter().map(|&leaf| self.leaves[leaf].most()).collect();
        ascending.truncate(unreached_alone(&mosts, self.reached.threshold));
        ascending
    }

    fn with_lazy(
        &mut self,
        mut places: Vec<i64>,
        mut runs: Runs,
        mut lazy: Vec<usize>,
    ) -> Result<(Vec<i64>, Runs), Failure> {
        let shift = self.reader.store.shape.range_shift();
        lazy.sort_by(|&one, &other| self.leaves[other].most().total_cmp(&self.leaves[one].most()));
        let mut acc = summed(&self.leaves, &runs, &places);
        for (n, &leaf) in lazy.iter().enumerate() {
            let rest = lazy[n..]
                .iter()
                .fold(0.0, |total, &other| total + self.leaves[other].most());
            let near: Mask = acc
                .iter()
                .map(|&sum| may_reach(sum + rest, self.reached.threshold))
                .collect();
            places = kept_places(&near, &places);
            acc = kept(&near, &acc);
            let ranges = distinct(&places, shift);
            let here = run_at(&places, self.within(&[(leaf, &ranges)])?.pop().unwrap_or_default());
            added(&mut acc, &places, &here, self.leaves[leaf].bounding);
            runs[leaf] = Some(here);
        }
        Ok((places, runs))
    }

    fn all_of(&mut self, group: &[i64]) -> Result<(), Failure> {
        let shift = self.reader.store.shape.range_shift();
        let mut order: Vec<usize> = (0..self.leaves.len()).collect();
        order.sort_by_key(|&leaf| self.leaves[leaf].size);
        let (mut places, mut runs): (Vec<i64>, Runs) = (Vec::new(), vec![None; self.leaves.len()]);
        for (n, &leaf) in order.iter().enumerate() {
            let ranges = if n == 0 {
                group.to_vec()
            } else {
                distinct(&places, shift)
            };
            let mut here = self.within(&[(leaf, &ranges)])?.pop().unwrap_or_default();
            if n > 0 {
                here = run_at(&places, here);
            }
            places.clone_from(&here.0);
            runs[leaf] = Some(here);
        }
        let acc = summed(&self.leaves, &runs, &places);
        let keep: Mask = acc.iter().map(|&sum| sum >= self.reached.threshold).collect();
        self.offer(&keep, &places, &acc)
    }

    fn nested(&mut self, places: &[i64], runs: &Runs) -> Result<(), Failure> {
        let (present, scores): (Vec<Present>, Vec<Vec<f64>>) =
            runs.iter().map(|run| scoring(places, run.as_ref())).unzip();
        let (holds, counting) = self.expression.counted(&present);
        let mut acc = vec![0.0; places.len()];
        for (leaf, held) in counting {
            let weight = self.leaves[leaf].weight;
            for (at, score) in located(&held, &present[leaf], &scores[leaf]) {
                acc[held[at]] += weight * score;
            }
        }
        let mut keep = vec![false; places.len()];
        for &at in holds.iter() {
            keep[at] = acc[at] >= self.reached.threshold;
        }
        self.offer(&keep, places, &acc)
    }

    pub fn scored_group(&mut self, group: &[i64]) -> Result<(), Failure> {
        if self.expression.conjunction() {
            return self.all_of(group);
        }
        let lazy = self.lazy();
        let eager: Vec<usize> = (0..self.leaves.len()).filter(|leaf| !lazy.contains(leaf)).collect();
        let wanted: Vec<(usize, &[i64])> = eager.iter().map(|&leaf| (leaf, group)).collect();
        let found = self.within(&wanted)?;
        if found.iter().all(|(places, _)| places.is_empty()) {
            return Ok(());
        }
        let (places, runs) = held_at(&eager, found, self.leaves.len());
        if !self.expression.flat() {
            return self.nested(&places, &runs);
        }
        let (places, runs) = self.with_lazy(places, runs, lazy)?;
        let acc = summed(&self.leaves, &runs, &places);
        let keep: Mask = acc
            .iter()
            .map(|&sum| sum >= self.reached.threshold && sum > 0.0)
            .collect();
        self.offer(&keep, &places, &acc)
    }
}
