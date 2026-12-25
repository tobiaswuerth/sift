use std::collections::BTreeMap;

const BLOCK_SIDE: usize = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct CellRun {
    pub(super) row: usize,
    pub(super) from: usize,
    pub(super) until: usize,
}

impl CellRun {
    const fn block(&self) -> [usize; 2] {
        [self.row.div_euclid(BLOCK_SIDE), self.from.div_euclid(BLOCK_SIDE)]
    }
}

pub(super) struct SpotBounds {
    pub(super) left: usize,
    pub(super) top: usize,
    pub(super) right: usize,
    pub(super) bottom: usize,
}

impl SpotBounds {
    pub(super) fn of(spot: &[CellRun]) -> Self {
        let least = |side: fn(&CellRun) -> usize| spot.iter().map(side).min().unwrap_or(0);
        let most = |side: fn(&CellRun) -> usize| spot.iter().map(side).max().unwrap_or(0);
        Self {
            left: least(|run| run.from),
            top: least(|run| run.row),
            right: most(|run| run.until),
            bottom: most(|run| run.row.saturating_add(1)),
        }
    }

    pub(super) const fn width(&self) -> usize {
        self.right.saturating_sub(self.left)
    }

    pub(super) const fn height(&self) -> usize {
        self.bottom.saturating_sub(self.top)
    }
}

pub(super) fn runs(mask: &[bool], width: usize) -> Vec<CellRun> {
    let mut found = Vec::new();
    for (row, line) in mask.chunks(width.max(1)).enumerate() {
        let mut from = 0_usize;
        for alike in line.chunk_by(|one, other| one == other) {
            let until = from.saturating_add(alike.len());
            if alike.first() == Some(&true) {
                found.push(CellRun { row, from, until });
            }
            from = until;
        }
    }
    found
}

struct Kinship {
    parents: Vec<usize>,
}

impl Kinship {
    fn parent(&self, node: usize) -> usize {
        self.parents.get(node).copied().unwrap_or(node)
    }

    fn adopt(&mut self, node: usize, parent: usize) {
        let Some(held) = self.parents.get_mut(node) else { return };
        *held = parent;
    }

    fn root(&mut self, node: usize) -> usize {
        let mut at = node;
        while self.parent(at) != at {
            let above = self.parent(self.parent(at));
            self.adopt(at, above);
            at = above;
        }
        at
    }

    fn join(&mut self, one: usize, other: usize) {
        let (one, other) = (self.root(one), self.root(other));
        self.adopt(one, other);
    }
}

pub(super) fn spots(runs: &[CellRun]) -> Vec<Vec<CellRun>> {
    let mut kin = Kinship { parents: (0..runs.len()).collect() };
    let mut first_near = 0_usize;
    for (place, run) in runs.iter().enumerate() {
        let passed = |above: &&CellRun| {
            let next = above.row.saturating_add(1);
            next < run.row || (next == run.row && above.until < run.from)
        };
        first_near = first_near.saturating_add(runs.iter().skip(first_near).take_while(passed).count());
        let CellRun { row, until, .. } = *run;
        let near = runs.iter().skip(first_near).take_while(|above| above.row < row && above.from <= until);
        for (other, _) in (first_near..).zip(near) {
            kin.join(place, other);
        }
    }
    let mut groups: BTreeMap<usize, Vec<CellRun>> = BTreeMap::new();
    for (place, run) in runs.iter().enumerate() {
        groups.entry(kin.root(place)).or_default().push(*run);
    }
    let mut found: Vec<Vec<CellRun>> = groups.into_values().collect();
    found.sort_by_key(|spot| spot.iter().map(CellRun::block).min());
    found
}
