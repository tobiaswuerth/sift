use sift_core::markup::markdown;
use sift_core::passages::{Passage, Policy, Reaching, cut};
use sift_core::place::Place;
use sift_core::text::{Block, Converted, Kind};
use sift_testkit::seeded::Seeded;

const ROUNDS: usize = 200;
const LINES: u32 = 60;

const fn block(first_line: u32, last_line: u32) -> Block {
    Block { kind: Kind::Paragraph, first_line, last_line, place: None, marked: false }
}

fn generated(seeded: &mut Seeded) -> Vec<Block> {
    let mut blocks = Vec::new();
    let mut line = 1;
    while line <= LINES {
        let first_line = line;
        let last_line = LINES.min(first_line.saturating_add(u32::try_from(seeded.below(6)).unwrap_or(0)));
        let place = (seeded.below(3) == 0).then(|| Place::Page(u32::try_from(seeded.below(9)).unwrap_or(0)));
        blocks.push(Block { place, marked: seeded.below(5) == 0, ..block(first_line, last_line) });
        line = first_line.saturating_add(u32::try_from(seeded.below(4)).unwrap_or(0));
        line = line.max(first_line.saturating_add(u32::from(seeded.below(4) > 0)));
    }
    blocks
}

fn modelled(blocks: &[Block], passage: &Passage) -> Passage {
    let crossing =
        || blocks.iter().filter(|block| block.first_line <= passage.last_line && block.last_line >= passage.first_line);
    let placed = || crossing().filter_map(|block| block.place.clone());
    Passage {
        first_place: placed().next(),
        last_place: placed().next_back(),
        marked: crossing().any(|block| block.marked),
        ..passage.clone()
    }
}

#[test]
fn every_passage_names_the_places_and_the_mark_of_the_blocks_that_cross_its_lines() {
    let mut seeded = Seeded::new(0x420);
    let text = "one two three\n".repeat(usize::try_from(LINES).unwrap_or(0));
    let policy = Policy::new(4, 9).unwrap_or(Policy::STANDARD);
    for round in 0..ROUNDS {
        let blocks = generated(&mut seeded);
        let converted = Converted::laid(&text).blocked(blocks);
        let passages = cut(&converted, policy);
        let expected: Vec<Passage> = passages.iter().map(|passage| modelled(converted.blocks(), passage)).collect();
        assert_eq!(passages, expected, "round {round}");
    }
}

#[test]
fn a_block_past_the_last_line_is_dropped_and_one_that_reaches_past_it_ends_there() {
    let lines = |text: &str| -> Vec<[u32; 2]> {
        let given = vec![block(1, 1), block(2, 3), block(3, 4), block(4, 4)];
        let converted = Converted::laid(text).blocked(given);
        converted.blocks().iter().map(|block| [block.first_line, block.last_line]).collect()
    };
    assert_eq!(lines("a\nb\nc\nd"), [[1, 1], [2, 3], [3, 4], [4, 4]]);
    assert_eq!(lines("a\nb\nc\n"), [[1, 1], [2, 3], [3, 3]]);
    assert_eq!(lines("a\nb"), [[1, 1], [2, 2]]);
    assert_eq!(lines("\u{feff}"), [[0; 2]; 0]);
    assert_eq!(cut(&Converted::laid("\u{feff}").blocked(vec![block(1, 1)]), Policy::STANDARD), []);
}

#[test]
fn blocks_given_out_of_line_order_are_held_in_line_order() {
    let converted = Converted::laid("a\nb\nc\n").blocked(vec![block(3, 3), block(1, 2), block(2, 2), block(1, 1)]);
    let lines: Vec<[u32; 2]> = converted.blocks().iter().map(|block| [block.first_line, block.last_line]).collect();
    assert_eq!(lines, [[1, 2], [1, 1], [2, 2], [3, 3]]);
}

#[test]
fn the_blocks_looked_at_for_a_passage_are_the_run_that_reaches_its_lines_not_the_document() {
    let sections: Vec<String> = (0..10_000).map(|number| format!("# h{number}\n\nword{number}\n\n")).collect();
    let converted = markdown(&sections.concat());
    let blocks = converted.blocks();
    let reaching = Reaching::of(blocks);
    let looked: Vec<[u32; 2]> =
        reaching.crossing(blocks, 20_001, 20_003).iter().map(|block| [block.first_line, block.last_line]).collect();
    assert_eq!((blocks.len(), looked), (20_000, vec![[20_001, 20_001], [20_003, 20_003]]));
    assert_eq!(reaching.crossing(blocks, 40_001, 50_000).len(), 0);
    assert_eq!(reaching.crossing(blocks, 2, 2).len(), 0);
}

#[test]
fn a_block_that_spans_many_lines_is_looked_at_for_every_passage_inside_it() {
    let blocks = [block(1, 9), block(2, 3), block(5, 5), block(8, 12)];
    let reaching = Reaching::of(&blocks);
    let run = |first: u32, last: u32| reaching.crossing(&blocks, first, last).len();
    assert_eq!([run(4, 4), run(5, 5), run(10, 11), run(13, 20), run(1, 1)], [2, 3, 1, 0, 1]);
}
