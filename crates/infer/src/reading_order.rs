use std::cmp::Ordering;

pub(crate) struct OrderScores<'a> {
    pub(crate) count: usize,
    pub(crate) relative: &'a [f32],
    pub(crate) successor: &'a [f32],
}

impl OrderScores<'_> {
    fn follows(&self, from: usize, to: usize) -> f32 {
        self.successor.get(from.saturating_mul(self.count).saturating_add(to)).copied().unwrap_or(0.0)
    }

    fn before(&self, one: usize, other: usize) -> f32 {
        if one == other {
            return 0.0;
        }
        let logit = self.relative.get(one.saturating_mul(self.count).saturating_add(other)).copied().unwrap_or(0.0);
        1.0 / (1.0 + (-logit).exp())
    }

    fn votes(&self, node: usize) -> f32 {
        (0..self.count).map(|other| self.before(other, node)).sum()
    }
}

fn flag(flags: &[bool], node: usize) -> bool {
    flags.get(node).copied().unwrap_or(false)
}

fn mark(flags: &mut [bool], node: usize) {
    let Some(held) = flags.get_mut(node) else { return };
    *held = true;
}

fn unmark(flags: &mut [bool], node: usize) {
    let Some(held) = flags.get_mut(node) else { return };
    *held = false;
}

fn link(lists: &mut [Vec<usize>], at: usize, node: usize) {
    let Some(held) = lists.get_mut(at) else { return };
    held.push(node);
}

fn unlink(lists: &mut [Vec<usize>], at: usize, node: usize) {
    let Some(held) = lists.get_mut(at) else { return };
    held.retain(|other| *other != node);
}

fn raise(counts: &mut [usize], at: usize) {
    let Some(held) = counts.get_mut(at) else { return };
    *held = held.saturating_add(1);
}

fn lowered(counts: &mut [usize], at: usize) -> usize {
    let Some(held) = counts.get_mut(at) else { return 0 };
    *held = held.saturating_sub(1);
    *held
}

struct CycleWalk {
    seen: Vec<bool>,
    held: Vec<bool>,
    path: Vec<usize>,
    turns: Vec<usize>,
}

impl CycleWalk {
    fn enter(&mut self, node: usize) {
        mark(&mut self.seen, node);
        mark(&mut self.held, node);
        self.path.push(node);
        self.turns.push(0);
    }

    fn leave(&mut self) {
        let left = self.path.pop().unwrap_or(usize::MAX);
        unmark(&mut self.held, left);
        self.turns.pop();
    }

    fn next(&mut self, graph: &[Vec<usize>]) -> Option<usize> {
        let node = *self.path.last()?;
        let turn = self.turns.last_mut()?;
        let found = graph.get(node)?.get(*turn).copied();
        *turn = turn.saturating_add(1);
        found
    }

    fn cycle_under(&mut self, graph: &[Vec<usize>], root: usize) -> Option<Vec<usize>> {
        self.enter(root);
        while !self.path.is_empty() {
            let Some(neighbour) = self.next(graph) else {
                self.leave();
                continue;
            };
            if !flag(&self.seen, neighbour) {
                self.enter(neighbour);
            } else if flag(&self.held, neighbour) {
                let from = self.path.iter().position(|node| *node == neighbour).unwrap_or(0);
                return Some(self.path.iter().skip(from).copied().collect());
            }
        }
        None
    }
}

fn first_cycle(graph: &[Vec<usize>]) -> Option<Vec<usize>> {
    let count = graph.len();
    let mut walk =
        CycleWalk { seen: vec![false; count], held: vec![false; count], path: Vec::new(), turns: Vec::new() };
    (0..count).find_map(|root| if flag(&walk.seen, root) { None } else { walk.cycle_under(graph, root) })
}

fn acyclic(scores: &OrderScores<'_>) -> Vec<Vec<usize>> {
    let targets = |from: usize| (0..scores.count).filter(|to| *to != from && scores.follows(from, *to) > 0.0).collect();
    let mut graph: Vec<Vec<usize>> = (0..scores.count).map(targets).collect();
    let edges: usize = graph.iter().map(Vec::len).sum();
    for _ in 0..edges {
        let Some(cycle) = first_cycle(&graph) else { break };
        let steps = cycle.iter().zip(cycle.iter().cycle().skip(1));
        let weakest =
            steps.min_by(|one, other| scores.follows(*one.0, *one.1).total_cmp(&scores.follows(*other.0, *other.1)));
        let Some((from, to)) = weakest else { break };
        unlink(&mut graph, *from, *to);
    }
    graph
}

fn components(graph: &[Vec<usize>]) -> Vec<Vec<usize>> {
    let count = graph.len();
    let mut beside: Vec<Vec<usize>> = vec![Vec::new(); count];
    for (from, to) in graph.iter().enumerate().flat_map(|(from, targets)| targets.iter().map(move |to| (from, *to))) {
        link(&mut beside, from, to);
        link(&mut beside, to, from);
    }
    let mut placed = vec![false; count];
    let mut groups = Vec::new();
    for start in 0..count {
        if flag(&placed, start) {
            continue;
        }
        mark(&mut placed, start);
        let (mut waiting, mut members) = (vec![start], Vec::new());
        while let Some(node) = waiting.pop() {
            members.push(node);
            let fresh: Vec<usize> =
                beside.get(node).into_iter().flatten().copied().filter(|other| !flag(&placed, *other)).collect();
            for other in &fresh {
                mark(&mut placed, *other);
            }
            waiting.extend(fresh);
        }
        members.sort_unstable();
        groups.push(members);
    }
    groups
}

fn chosen(free: &[usize], scores: &OrderScores<'_>) -> Option<usize> {
    let mut best: Option<usize> = None;
    let mut most = -1.0_f32;
    for candidate in free {
        let others = free.iter().filter(|other| *other != candidate);
        let score: f32 = others.map(|other| scores.before(*candidate, *other)).sum();
        let better = match score.total_cmp(&most) {
            Ordering::Greater => true,
            Ordering::Equal => best.is_none_or(|held| *candidate < held),
            Ordering::Less => false,
        };
        if better {
            most = score;
            best = Some(*candidate);
        }
    }
    best
}

fn sorted(nodes: &[usize], graph: &[Vec<usize>], scores: &OrderScores<'_>) -> Vec<usize> {
    let mut owed = vec![0_usize; graph.len()];
    for to in nodes.iter().filter_map(|node| graph.get(*node)).flatten() {
        raise(&mut owed, *to);
    }
    let mut free: Vec<usize> = nodes.iter().copied().filter(|node| owed.get(*node) == Some(&0)).collect();
    let mut order = Vec::with_capacity(nodes.len());
    while let Some(best) = chosen(&free, scores) {
        free.retain(|node| *node != best);
        order.push(best);
        let freed = graph.get(best).into_iter().flatten().filter(|to| lowered(&mut owed, **to) == 0);
        free.extend(freed.copied());
    }
    let stranded: Vec<usize> = nodes.iter().copied().filter(|node| !order.contains(node)).collect();
    order.extend(stranded);
    order
}

pub(crate) fn ranks(scores: &OrderScores<'_>) -> Vec<usize> {
    let graph = acyclic(scores);
    let mut groups: Vec<Vec<usize>> = components(&graph).iter().map(|nodes| sorted(nodes, &graph, scores)).collect();
    let weight = |nodes: &Vec<usize>| {
        let total: f32 = nodes.iter().map(|node| scores.votes(*node)).sum();
        total / f32::from(u16::try_from(nodes.len().max(1)).unwrap_or(u16::MAX))
    };
    groups.sort_by(|one, other| weight(one).total_cmp(&weight(other)));
    let mut ranked = vec![0_usize; scores.count];
    for (rank, node) in groups.iter().flatten().enumerate() {
        let Some(held) = ranked.get_mut(*node) else { continue };
        *held = rank;
    }
    ranked
}
