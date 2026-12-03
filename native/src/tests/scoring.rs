use std::collections::BTreeSet;

use crate::postings::TOP;
use crate::scoring::{Expression, Node, Present, may_reach, unquantized, unreached_alone};
use crate::tests::support::{Draws, refused};

const WIDTHS: [usize; 7] = [63, 64, 65, 127, 128, 129, 300];
const SPANS: [usize; 6] = [1, 63, 64, 65, 129, 1000];
const EDGE: usize = 64;
const MIXED: usize = 4;
const QUERIES: usize = 200;

type Sets = (BTreeSet<usize>, Vec<(usize, BTreeSet<usize>)>);

enum Tree {
    Leaf(usize),
    Not(Box<Tree>, Box<Tree>),
    Or(Vec<Tree>),
    And(Vec<Tree>),
}

fn leaves(count: usize) -> Vec<Node> {
    (0..count).map(Node::Leaf).collect()
}

fn expression(mut nodes: Vec<Node>, root: Node, count: usize) -> Result<Expression, String> {
    nodes.push(root);
    Expression::new(nodes, count)
}

#[test]
fn a_query_whose_parts_are_not_each_under_one_other_or_leaves_it_holds_is_refused() {
    let told = "not each under one other";
    assert!(refused(Expression::new(Vec::new(), 1), told));
    assert!(refused(Expression::new(vec![Node::Leaf(1)], 1), told));
    assert!(refused(Expression::new(vec![Node::Or(Vec::new())], 1), told));
    assert!(refused(
        Expression::new(vec![Node::Leaf(0), Node::Or(vec![1])], 1),
        told
    ));
    assert!(refused(
        Expression::new(vec![Node::Leaf(0), Node::Not([0, 0])], 1),
        told
    ));
    assert!(refused(Expression::new(vec![Node::Leaf(0), Node::Leaf(0)], 1), told));
    assert!(refused(
        Expression::new(vec![Node::Leaf(0), Node::And(vec![0]), Node::Or(vec![0, 1])], 1),
        told
    ));
}

#[test]
fn a_query_of_leaves_alone_is_flat_or_a_conjunction_and_one_nested_is_neither() -> Result<(), String> {
    let flat = expression(leaves(2), Node::Or(vec![0, 1]), 2)?;
    let conjunction = expression(leaves(2), Node::And(vec![0, 1]), 2)?;
    let alone = Expression::new(leaves(1), 1)?;
    let nested = expression(
        vec![Node::Leaf(0), Node::Leaf(1), Node::Not([0, 1]), Node::Leaf(0)],
        Node::Or(vec![2, 3]),
        2,
    )?;
    let found: Vec<(bool, bool)> = [&flat, &conjunction, &alone, &nested]
        .iter()
        .map(|each| (each.flat(), each.conjunction()))
        .collect();
    assert_eq!(found, [(true, false), (false, true), (false, false), (false, false)]);
    Ok(())
}

#[test]
fn a_query_may_hold_where_its_kept_parts_may_and_counts_only_the_leaves_that_hold() -> Result<(), String> {
    let masks = [
        vec![true, true, false, false],
        vec![true, false, true, false],
        vec![true, true, true, true],
    ];
    let present = [vec![0, 1], vec![0, 2], vec![0, 1, 2, 3]];
    let nodes = vec![
        Node::Leaf(0),
        Node::Leaf(1),
        Node::And(vec![0, 1]),
        Node::Leaf(2),
        Node::Leaf(1),
        Node::Not([3, 4]),
    ];
    let told = expression(nodes, Node::Or(vec![2, 5]), 3)?;
    assert_eq!(*told.may_hold(&masks), [true, true, true, true]);
    let (holds, counting) = told.counted(&present);
    assert_eq!(*holds, [0, 1, 3]);
    let want = [(0, [0].as_slice()), (1, &[0]), (2, &[1, 3])];
    assert!(counting.iter().map(|(leaf, held)| (*leaf, &**held)).eq(want));
    let all = expression(leaves(3), Node::And(vec![0, 1, 2]), 3)?;
    assert_eq!(*all.may_hold(&masks), [true, false, false, false]);
    assert!(Expression::new(leaves(1), 1)?.may_hold(&[]).is_empty());
    Ok(())
}

#[test]
fn a_bound_at_the_threshold_or_below_it_by_the_order_of_a_sum_alone_may_reach_it() {
    let threshold = (0.1 + 0.2) + 0.3;
    let summed = 0.1 + (0.2 + 0.3);
    assert!(summed < threshold);
    assert!(may_reach(threshold, threshold) && may_reach(summed, threshold));
    assert!(!may_reach(threshold * (1.0 - 1e-6), threshold));
    assert_eq!((unquantized(0), unquantized(255)), (0.0, TOP));
}

#[test]
fn lazy_leaves_are_the_smallest_whose_sum_stays_below_the_threshold() {
    let told: [(&[f64], f64, usize); 5] = [
        (&[], 5.0, 0),
        (&[1.0, 2.0], 0.0, 0),
        (&[1.0, 2.0, 4.0], 3.5, 2),
        (&[1.0, 2.0], 10.0, 2),
        (&[3.0], 3.0, 0),
    ];
    for (maxima, threshold, lazy) in told {
        assert_eq!(unreached_alone(maxima, threshold), lazy);
    }
    let mut draws = Draws(7);
    for _ in 0..2000 {
        let count = usize::try_from(draws.fraction().to_bits() % 9).unwrap_or(0);
        let mut ascending: Vec<f64> = (0..count).map(|_| 100.0 * draws.fraction()).collect();
        ascending.sort_by(f64::total_cmp);
        let threshold = 300.0 * draws.fraction();
        let lazy = unreached_alone(&ascending, threshold);
        let sum = |upto: usize| ascending[..upto].iter().fold(0.0, |total, most| total + most);
        assert!(lazy == 0 || !may_reach(sum(lazy), threshold));
        assert!(lazy == ascending.len() || may_reach(sum(lazy + 1), threshold));
    }
}

#[test]
fn an_or_holds_each_place_of_any_part_once_and_in_order_across_words_of_its_marks() -> Result<(), String> {
    let thirds: Vec<usize> = (0..300).step_by(3).collect();
    let sixths: Vec<usize> = (0..300).step_by(6).collect();
    let fifths: Vec<usize> = (0..200).step_by(5).chain([1000]).collect();
    let nodes = vec![Node::Leaf(0), Node::Leaf(1), Node::Not([0, 1]), Node::Leaf(2)];
    let told = expression(nodes, Node::Or(vec![2, 3]), 3)?;
    let present = [thirds.clone(), sixths.clone(), fifths.clone()];
    let (holds, counting) = told.counted(&present);
    let apart: Vec<usize> = thirds.into_iter().filter(|each| !sixths.contains(each)).collect();
    let mut either: Vec<usize> = apart.iter().chain(&fifths).copied().collect();
    either.sort_unstable();
    either.dedup();
    assert_eq!(*holds, either);
    assert!(
        counting
            .iter()
            .map(|(leaf, held)| (*leaf, &**held))
            .eq([(0, apart.as_slice()), (2, &fifths)])
    );
    Ok(())
}

fn grown(draws: &mut Draws, depth: usize, leaves: &mut usize) -> Tree {
    if depth == 0 || draws.below(3) == 0 {
        *leaves += 1;
        return Tree::Leaf(*leaves - 1);
    }
    let width = 1 + draws.below(3);
    match draws.below(3) {
        0 => Tree::Not(
            Box::new(grown(draws, depth - 1, leaves)),
            Box::new(grown(draws, depth - 1, leaves)),
        ),
        1 => Tree::Or((0..width).map(|_| grown(draws, depth - 1, leaves)).collect()),
        _ => Tree::And((0..width).map(|_| grown(draws, depth - 1, leaves)).collect()),
    }
}

fn wide(draws: &mut Draws, leaves: &mut usize) -> Tree {
    let width = WIDTHS[draws.below(WIDTHS.len())];
    let any = Tree::Or((0..width).map(|_| grown(draws, 2, leaves)).collect());
    let other = grown(draws, 2, leaves);
    match draws.below(4) {
        0 => any,
        1 => Tree::Not(Box::new(any), Box::new(other)),
        2 => Tree::And(vec![other, any]),
        _ => Tree::Or(vec![other, any]),
    }
}

fn nodes_of(tree: &Tree, nodes: &mut Vec<Node>) -> usize {
    let node = match tree {
        Tree::Leaf(leaf) => Node::Leaf(*leaf),
        Tree::Not(kept, dropped) => Node::Not([nodes_of(kept, nodes), nodes_of(dropped, nodes)]),
        Tree::Or(parts) => Node::Or(parts.iter().map(|part| nodes_of(part, nodes)).collect()),
        Tree::And(parts) => Node::And(parts.iter().map(|part| nodes_of(part, nodes)).collect()),
    };
    nodes.push(node);
    nodes.len() - 1
}

fn placed(draws: &mut Draws, span: usize, density: usize) -> Present {
    let density = if density == MIXED { draws.below(MIXED) } else { density };
    let edge = |at: usize| at + 1 == EDGE || at == EDGE || at + 1 == span;
    let mut kept = |at: usize| match density {
        0 => draws.below(span) == 0 || edge(at),
        1 => draws.below(20) == 0 || edge(at),
        2 => draws.below(2) == 0,
        _ => true,
    };
    (0..span).filter(|&at| kept(at)).collect()
}

fn narrowed_to(counting: Vec<(usize, BTreeSet<usize>)>, held: &BTreeSet<usize>) -> Vec<(usize, BTreeSet<usize>)> {
    counting.into_iter().map(|(leaf, here)| (leaf, &here & held)).collect()
}

fn meant(tree: &Tree, present: &[Present]) -> Sets {
    match tree {
        Tree::Leaf(leaf) => {
            let here: BTreeSet<usize> = present[*leaf].iter().copied().collect();
            (here.clone(), vec![(*leaf, here)])
        }
        Tree::Not(kept, dropped) => {
            let (here, counting) = meant(kept, present);
            let held = &here - &meant(dropped, present).0;
            let counting = narrowed_to(counting, &held);
            (held, counting)
        }
        Tree::Or(parts) | Tree::And(parts) => {
            let (sets, countings): (Vec<BTreeSet<usize>>, Vec<_>) =
                parts.iter().map(|part| meant(part, present)).unzip();
            let counting: Vec<(usize, BTreeSet<usize>)> = countings.into_iter().flatten().collect();
            let mut sets = sets.into_iter();
            let first = sets.next().unwrap_or_default();
            if matches!(tree, Tree::Or(_)) {
                return (sets.fold(first, |held, part| &held | &part), counting);
            }
            let held = sets.fold(first, |held, part| &held & &part);
            let counting = narrowed_to(counting, &held);
            (held, counting)
        }
    }
}

#[test]
fn counting_a_query_agrees_with_sets_for_ors_of_up_to_hundreds_of_parts() -> Result<(), String> {
    let mut draws = Draws(11);
    for _ in 0..QUERIES {
        let mut leaves = 0;
        let tree = wide(&mut draws, &mut leaves);
        let mut nodes = Vec::new();
        nodes_of(&tree, &mut nodes);
        let told = Expression::new(nodes, leaves)?;
        let span = SPANS[draws.below(SPANS.len())];
        let density = draws.below(MIXED + 1);
        let present: Vec<Present> = (0..leaves).map(|_| placed(&mut draws, span, density)).collect();
        let (holds, counting) = told.counted(&present);
        let (held, wanted) = meant(&tree, &present);
        assert!(holds.iter().eq(&held));
        let wanted = wanted
            .into_iter()
            .map(|(leaf, here)| (leaf, here.into_iter().collect::<Vec<_>>()));
        assert!(counting.iter().map(|(leaf, here)| (*leaf, here.to_vec())).eq(wanted));
    }
    Ok(())
}
