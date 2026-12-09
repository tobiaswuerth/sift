use std::env;
use std::path::PathBuf;
use std::process::Command;
use std::thread;

use dhat::{Alloc, HeapStats, Profiler};
use rayon::{ThreadPool, ThreadPoolBuilder};

use crate::lists::{Lists, Sought, list, occurring};
use crate::phrases::{Word, phrased};
use crate::postings::Shape;
use crate::reading::Reached;
use crate::scoring::{Expression, Node, Present};
use crate::tests::searching::{Built, Fake, GivenLeaf, Posted, every, said, segments, shaped, started_at};

#[global_allocator]
static ALLOC: Alloc = Alloc;

const ALONE: &str = "SIFT_HEAP_ALONE";
const ONE_PASSED: &str = "test result: ok. 1 passed";
const PROFILE: &str = "heap.json";
const NARROW_SHIFT: u32 = 2;
const WIDE_SHIFT: u32 = 5;
const BLOCK: usize = 4096;
const LENGTHS_SHIFT: u32 = 11;
const PLACES: i64 = 1 << 14;
const BATCH: usize = 1 << 12;
const K: usize = 10;
const EAGER: usize = 64;
const LAZY: usize = 256;
const COMMON: usize = 100;
const RARE: usize = 32;
const STRONG: f64 = 1.0;
const WEAK: f64 = 0.001;
const REACHED: f64 = 0.8;
const UNREACHED: f64 = f64::MAX;
const MASK_BYTES: usize = 2;
const RANGE_BYTES: usize = 48;
const POSTING_BYTES: usize = 64;
const WORD_BYTES: usize = 512;
const PASSAGES: usize = 1 << 14;
const NODE_BYTES: usize = 256;
const SAID: usize = 1 << 14;
const SHORT: usize = 2;
const LONG: usize = 100;
const SAYING_BYTES: usize = 64;
const LISTED: i64 = 512;
const IN_A_LIST: i64 = 1024;
const TIMES: i64 = 4;
const PLACED: [i64; 4] = [0, 3, 7, 12];
const DECODING_BYTES: usize = 1 << 20;
const WINDOWS_PAST_OTHER_THREADS: usize = 16;

type WordLists = Vec<(f64, Vec<Posted>)>;

fn apart(words: usize, bounding: f64) -> WordLists {
    let each = |word: usize| (bounding, every(i64::try_from(word).unwrap_or(0), PLACES, words));
    (0..words).map(each).collect()
}

fn eager_and_lazy() -> WordLists {
    apart(EAGER, STRONG).into_iter().chain(apart(LAZY, WEAK)).collect()
}

fn common(bounding: f64) -> impl Iterator<Item = (f64, Vec<Posted>)> {
    apart(1, bounding).into_iter().cycle().take(COMMON)
}

fn rare_and_common(bounding: f64) -> WordLists {
    [(STRONG, every(0, PLACES, RARE))]
        .into_iter()
        .chain(common(bounding))
        .collect()
}

fn nested(words: usize) -> Vec<Node> {
    let mut nodes: Vec<Node> = (0..words).map(Node::Leaf).collect();
    nodes.push(Node::Not([0, 1]));
    nodes.push(Node::Or([words].into_iter().chain(2..words).collect()));
    nodes
}

fn any_of(words: usize) -> Vec<Node> {
    (0..words)
        .map(Node::Leaf)
        .chain([Node::Or((0..words).collect())])
        .collect()
}

fn all_of(words: usize) -> Vec<Node> {
    (0..words)
        .map(Node::Leaf)
        .chain([Node::And((0..words).collect())])
        .collect()
}

fn made(words: &WordLists, nodes: Vec<Node>, range_shift: u32) -> Result<Built, String> {
    let given: Vec<GivenLeaf> = words
        .iter()
        .map(|(bounding, postings)| GivenLeaf {
            whole: Vec::new(),
            ranged: vec![(0, postings.as_slice())],
            bounding: *bounding,
        })
        .collect();
    let shape = Shape::new(range_shift, BLOCK, BLOCK, LENGTHS_SHIFT)?;
    let mut made = shaped(shape, segments(&[(0, PLACES - 1, &[])]), &given, nodes, K)?;
    made.plan.batches = (BATCH, BATCH);
    Ok(made)
}

fn needed(words: usize, range_shift: u32, postings: usize) -> usize {
    let ranges = usize::try_from(PLACES >> range_shift).unwrap_or(0);
    words * (ranges * MASK_BYTES + WORD_BYTES) + ranges * RANGE_BYTES + postings * POSTING_BYTES
}

fn postings(words: &WordLists) -> usize {
    words.iter().map(|each| each.1.len()).sum()
}

fn where_rare(words: &WordLists) -> usize {
    words.len() * words[0].1.len()
}

fn profile() -> Result<PathBuf, String> {
    let exe = env::current_exe().map_err(|error| error.to_string())?;
    Ok(exe.with_file_name(PROFILE))
}

fn run_from(made: Built, threshold: f64) -> Result<Fake, String> {
    let held = made.fake.k;
    let (found, fake) = started_at(made, Reached { threshold, held });
    found.map_err(|failure| said(&failure))?;
    Ok(fake)
}

fn within(made: Built, threshold: f64, most: usize) -> Result<(), String> {
    let profiler = Profiler::builder().testing().file_name(profile()?).build();
    run_from(made, threshold)?;
    let peak = HeapStats::get().max_bytes;
    dhat::assert!(peak <= most, "{peak} bytes at the peak of a search, more than {most}");
    drop(profiler);
    Ok(())
}

fn one_thread() -> Result<ThreadPool, String> {
    let pool = ThreadPoolBuilder::new().num_threads(1).build();
    pool.map_err(|error| error.to_string())
}

fn phrase_within(candidates: &[i64], words: &[Word], order: &[usize], most: usize) -> Result<usize, String> {
    let profiler = Profiler::builder().testing().file_name(profile()?).build();
    phrased(candidates, words, order)?;
    let peak = HeapStats::get().max_bytes;
    dhat::assert!(
        peak <= most,
        "{peak} bytes at the peak of a phrase of {} words, more than {most}",
        order.len()
    );
    drop(profiler);
    Ok(peak)
}

fn spoken(length: usize) -> Vec<usize> {
    (0..length).map(|at| at % 2).collect()
}

fn phrase_measured() -> Result<(), String> {
    let candidates: Vec<i64> = (0..i64::try_from(SAID).unwrap_or(0)).collect();
    let (ones, starts, follows) = (vec![1i64; SAID], vec![0i64; SAID], vec![1i64; SAID]);
    let words = [
        Word {
            ids: &candidates,
            counts: &ones,
            positions: &starts,
        },
        Word {
            ids: &candidates,
            counts: &ones,
            positions: &follows,
        },
    ];
    one_thread()?.install(|| {
        phrased(&candidates, &words, &spoken(SHORT))?;
        let short = phrase_within(&candidates, &words, &spoken(SHORT), usize::MAX)?;
        phrase_within(&candidates, &words, &spoken(LONG), short + LONG * SAYING_BYTES)?;
        Ok(())
    })
}

fn occurring_measured() -> Result<(), String> {
    let (mut rows, mut ids, mut bounds) = (Vec::new(), Vec::new(), vec![0usize]);
    for listed in 0..LISTED {
        let held: Vec<i64> = (0..IN_A_LIST).map(|at| (listed * IN_A_LIST + at) * 2).collect();
        let positions: Vec<i64> = held.iter().flat_map(|_| PLACED).collect();
        let offsets: Vec<usize> = (0..=held.len()).map(|at| at * PLACED.len()).collect();
        let counts = vec![TIMES; held.len()];
        let lists = Lists {
            ids: &held,
            counts: &counts,
            positions: &positions,
            offsets: &offsets,
        };
        rows.push(list(&lists, 0, held.len())?.1);
        ids.extend_from_slice(&held);
        bounds.push(ids.len());
    }
    let counts = vec![TIMES; ids.len()];
    let sought = Sought {
        bounds: &bounds,
        ids: &ids,
        counts: &counts,
        wanted: &ids,
    };
    let told = size_of_val(ids.as_slice()) * (2 + PLACED.len());
    let pool = one_thread()?;
    let profiler = Profiler::builder().testing().file_name(profile()?).build();
    let found = pool.install(|| occurring(&rows, &sought))?;
    let (peak, most) = (HeapStats::get().max_bytes, told + DECODING_BYTES);
    dhat::assert!(
        peak <= most,
        "{peak} bytes at the peak of reading {told} bytes of occurrences, more than {most}"
    );
    drop((found, profiler));
    Ok(())
}

fn measured() -> Result<(), String> {
    let (many, common): (WordLists, WordLists) = (eager_and_lazy(), common(STRONG).collect());
    let most = needed(many.len(), NARROW_SHIFT, postings(&many));
    within(made(&many, any_of(many.len()), NARROW_SHIFT)?, REACHED, most)?;
    within(made(&many, nested(many.len()), NARROW_SHIFT)?, 0.0, most)?;
    let most = needed(COMMON, NARROW_SHIFT, 0);
    within(made(&common, any_of(COMMON), NARROW_SHIFT)?, UNREACHED, most)?;
    let (all, late) = (rare_and_common(STRONG), rare_and_common(WEAK));
    let most = needed(all.len(), WIDE_SHIFT, where_rare(&all));
    within(made(&all, all_of(all.len()), WIDE_SHIFT)?, 0.0, most)?;
    within(made(&late, any_of(late.len()), WIDE_SHIFT)?, REACHED, most)
}

fn dropped_or_absent() -> Vec<Node> {
    vec![
        Node::Leaf(0),
        Node::Leaf(1),
        Node::Not([0, 1]),
        Node::Leaf(2),
        Node::Leaf(3),
        Node::And(vec![3, 4]),
        Node::Or(vec![2, 5]),
    ]
}

fn own_bytes_of<T>(run: impl Fn() -> T) -> (T, u64) {
    let window = || {
        let before = HeapStats::get().total_bytes;
        let ran = run();
        (ran, HeapStats::get().total_bytes - before)
    };
    let (mut found, mut least) = window();
    for _ in 1..WINDOWS_PAST_OTHER_THREADS {
        let (ran, spent) = window();
        (found, least) = (ran, least.min(spent));
    }
    (found, least)
}

fn copied_by_leaves() -> Result<(), String> {
    let every: Present = (0..PASSAGES).collect();
    let present = [every.clone(), every.clone(), every, Vec::new()];
    let masks = [
        vec![true; PASSAGES],
        vec![true; PASSAGES],
        vec![true; PASSAGES],
        vec![false; PASSAGES],
    ];
    let nodes = dropped_or_absent();
    let (count, joining) = (
        nodes.len(),
        nodes
            .iter()
            .filter(|node| matches!(node, Node::Or(_) | Node::And(_)))
            .count(),
    );
    let told = Expression::new(nodes, present.len())?;
    let profiler = Profiler::builder().testing().file_name(profile()?).build();
    let ((holds, counting), spent) = own_bytes_of(|| told.counted(&present));
    dhat::assert!(holds.is_empty() && counting.iter().all(|each| each.1.is_empty()));
    let most = u64::try_from(NODE_BYTES * count).unwrap_or(u64::MAX);
    dhat::assert!(
        spent <= most,
        "{spent} bytes to count a query of {count} nodes, more than {most}"
    );
    let (may, spent) = own_bytes_of(|| told.may_hold(&masks));
    dhat::assert!(may.iter().all(|&each| each));
    let most = u64::try_from(NODE_BYTES * count + PASSAGES * joining).unwrap_or(u64::MAX);
    dhat::assert!(
        spent <= most,
        "{spent} bytes to mask a query of {count} nodes, more than {most}"
    );
    drop(profiler);
    Ok(())
}

fn alone() -> Result<(), String> {
    let test = thread::current().name().map(str::to_owned);
    let test = test.ok_or_else(|| "a test runs on a thread named after it".to_owned())?;
    let exe = env::current_exe().map_err(|error| error.to_string())?;
    let ran = Command::new(exe)
        .args(["--exact", &test])
        .env(ALONE, "1")
        .output()
        .map_err(|error| error.to_string())?;
    let told = String::from_utf8_lossy(&ran.stdout);
    assert!(ran.status.success() && told.contains(ONE_PASSED), "{told}");
    Ok(())
}

#[test]
fn a_search_holds_bytes_for_its_postings_and_for_each_word_and_range_not_for_each_word_and_passage()
-> Result<(), String> {
    if env::var_os(ALONE).is_some() {
        return measured();
    }
    alone()
}

#[test]
fn a_leaf_of_a_nested_query_copies_none_of_its_passages() -> Result<(), String> {
    if env::var_os(ALONE).is_some() {
        return copied_by_leaves();
    }
    alone()
}

#[test]
fn a_phrase_holds_tables_for_each_word_it_names_not_for_each_time_it_names_one() -> Result<(), String> {
    if env::var_os(ALONE).is_some() {
        return phrase_measured();
    }
    alone()
}

#[test]
fn occurrences_are_held_once_as_their_lists_are_read_not_copied_into_one_whole() -> Result<(), String> {
    if env::var_os(ALONE).is_some() {
        return occurring_measured();
    }
    alone()
}
