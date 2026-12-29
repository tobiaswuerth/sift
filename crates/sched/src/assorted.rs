use std::collections::BTreeMap;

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

pub struct Assorted<W, T> {
    turns: BTreeMap<i64, W>,
    held: BTreeMap<Weighting<W>, T>,
}

impl<W, T> Default for Assorted<W, T> {
    fn default() -> Self {
        Self { turns: BTreeMap::new(), held: BTreeMap::new() }
    }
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
