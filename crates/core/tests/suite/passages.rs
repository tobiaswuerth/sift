use sift_core::markup::{markdown, plain, titled};
use sift_core::num::at;
use sift_core::passages::{Passage, Policy, cut};
use sift_core::text::{Block, Converted, Kind};
use sift_core::words::terms;
use sift_testkit::seeded::Seeded;

fn pieces(converted: &Converted, target: u32, most: u32) -> Result<Vec<&str>, String> {
    let policy = Policy::new(target, most).ok_or("a policy")?;
    let cuts = cut(converted, policy);
    let slice = |from: u32, to: u32| converted.text().get(usize::try_from(from).ok()?..usize::try_from(to).ok()?);
    let pieces: Vec<&str> = cuts.iter().filter_map(|passage| slice(passage.start, passage.end)).collect();
    assert_eq!(pieces.concat(), converted.text(), "the passages are the text, each part once");
    Ok(pieces)
}

#[test]
fn a_title_and_the_text_under_it_stay_together_up_to_the_most_words() -> Result<(), String> {
    let fits = titled("A title of five words", "one two three");
    assert_eq!(pieces(&fits, 4, 8)?, ["A title of five words\n\none two three"]);
    let over = titled("A title of five words", "one two three four five six");
    assert_eq!(pieces(&over, 4, 8)?, ["A title of five words\n\n", "one two three four five six"]);
    let longer = titled("Title", "one two three four\n\nfive six seven eight");
    assert_eq!(pieces(&longer, 4, 8)?, ["Title\n\none two three four\n\n", "five six seven eight"]);
    Ok(())
}

#[test]
fn a_run_of_headings_is_bounded_by_the_most_words() -> Result<(), String> {
    let converted = markdown("# one two\n## three four\n### five six\nbody");
    assert_eq!(pieces(&converted, 2, 3)?, ["# one two\n", "## three four\n", "### five six\nbody"]);
    Ok(())
}

#[test]
fn headings_that_follow_each_other_open_one_passage_with_the_block_after_them() -> Result<(), String> {
    let nested = markdown("# One\n## Two\n### Three\nbody words here\n\nnext block of words");
    assert_eq!(pieces(&nested, 3, 6)?, ["# One\n## Two\n### Three\nbody words here\n\n", "next block of words"]);
    Ok(())
}

#[test]
fn a_heading_after_text_opens_a_passage_and_one_with_nothing_under_it_stands_alone() -> Result<(), String> {
    let converted = markdown("lead\n\n# Mid\ntext\n\n# Last");
    assert_eq!(pieces(&converted, 50, 100)?, ["lead\n\n", "# Mid\ntext\n\n", "# Last"]);
    Ok(())
}

#[test]
fn of_a_block_past_the_most_only_the_first_sentence_joins_its_heading() -> Result<(), String> {
    let converted = markdown("# Head\nOne two three. Four five six seven eight. Nine.");
    assert_eq!(pieces(&converted, 3, 4)?, ["# Head\nOne two three. ", "Four five six ", "seven eight. Nine."]);
    Ok(())
}

#[test]
fn text_without_words_is_cut_into_passages_of_at_most_four_kibibytes_at_line_ends() {
    let rules = "-----\n".repeat(10_000);
    let converted = markdown(&format!("# Rules\n\n{rules}"));
    let passages = cut(&converted, Policy::STANDARD);
    assert!(passages.len() > 10, "{}", passages.len());
    assert!(passages.iter().all(|passage| passage.end - passage.start <= 4_096));
    let text = converted.text();
    for pair in passages.windows(2) {
        let (one, next) = (pair.first(), pair.last());
        assert_eq!(one.map(|one| one.end), next.map(|next| next.start), "passages follow each other");
        let before = next.and_then(|next| text.get(..usize::try_from(next.start).ok()?));
        assert!(before.is_some_and(|before| before.ends_with('\n')), "a cut falls at a line's end");
    }
    assert_eq!(passages.last().map(|last| last.end), u32::try_from(text.len()).ok());
}

#[test]
fn a_line_longer_than_four_kibibytes_is_cut_inside_at_a_character() {
    let line = "é".repeat(5_000);
    let converted = plain(&line);
    let passages = cut(&converted, Policy::STANDARD);
    assert_eq!(passages.len(), 3);
    for passage in &passages {
        let piece = converted
            .text()
            .get(usize::try_from(passage.start).unwrap_or(0)..usize::try_from(passage.end).unwrap_or(0));
        assert!(piece.is_some_and(|piece| piece.len() <= 4_096), "a cut falls on a character boundary");
    }
}

#[test]
fn ordinary_prose_keeps_its_word_counted_passages() {
    let prose = "The quick brown fox jumps over the lazy dog. ".repeat(30);
    assert_eq!(cut(&plain(&prose), Policy::STANDARD).len(), 1, "270 words in one block stay one passage");
    let longer = "The quick brown fox jumps over the lazy dog. ".repeat(50);
    assert_eq!(cut(&plain(&longer), Policy::STANDARD).len(), 3, "450 words are cut by sentences near 200");
}

#[test]
fn a_passage_of_exactly_the_most_bytes_stays_whole_and_one_byte_more_is_cut() {
    let most = 4 << 10;
    let whole = cut(&plain(&"a".repeat(most)), Policy::STANDARD);
    let over = cut(&plain(&"a".repeat(most + 1)), Policy::STANDARD);
    let spans = |passages: &[sift_core::passages::Passage]| -> Vec<(u32, u32)> {
        passages.iter().map(|passage| (passage.start, passage.end)).collect()
    };
    assert_eq!(spans(&whole), [(0, 4096)]);
    assert_eq!(spans(&over), [(0, 4096), (4096, 4097)]);
}

#[test]
fn blocks_that_together_hold_exactly_the_target_stay_one_passage_and_one_word_more_is_cut() -> Result<(), String> {
    assert_eq!(pieces(&markdown("one two\n\nthree four"), 4, 8)?, ["one two\n\nthree four"]);
    assert_eq!(pieces(&markdown("one two\n\nthree four five"), 4, 8)?, ["one two\n\n", "three four five"]);
    Ok(())
}

#[test]
fn a_block_without_words_does_not_cut_off_the_block_after_it_though_that_passes_the_target() -> Result<(), String> {
    assert_eq!(
        pieces(&markdown("-----\n\none two three four five six"), 4, 8)?,
        ["-----\n\none two three four five six"]
    );
    Ok(())
}

fn told(blocks: &[(Kind, &str, bool)]) -> Vec<(String, bool)> {
    let text: Vec<&str> = blocks.iter().map(|(_, text, _)| *text).collect();
    let block = |(line, (kind, _, marked)): (u32, &(Kind, &str, bool))| Block {
        kind: *kind,
        first_line: line,
        last_line: line,
        place: None,
        marked: *marked,
    };
    let converted = Converted::laid(&text.join("\n")).blocked((1..).zip(blocks).map(block).collect());
    let held = |passage: &Passage| {
        let lines = converted.span(passage.first_line, passage.last_line);
        (lines.replace('\n', " | "), passage.marked)
    };
    cut(&converted, Policy::STANDARD).iter().map(held).collect()
}

#[test]
fn words_of_the_file_and_words_a_model_read_never_share_a_passage() {
    let blocks = [
        (Kind::Paragraph, "amber", false),
        (Kind::Paragraph, "basalt", false),
        (Kind::Paragraph, "a chart", true),
        (Kind::Table, "a table", true),
        (Kind::Paragraph, "cedar", false),
    ];
    let expected = [("amber | basalt", false), ("a chart | a table", true), ("cedar", false)];
    assert_eq!(told(&blocks), expected.map(|(text, marked)| (text.to_owned(), marked)));
}

#[test]
fn a_heading_of_the_file_opens_the_text_a_model_read_under_it_but_none_of_a_model_the_words_of_the_file() {
    let blocks = [
        (Kind::Heading(1), "Tides", false),
        (Kind::Heading(2), "Noon", false),
        (Kind::Paragraph, "high water", true),
        (Kind::Heading(2), "Dusk", true),
        (Kind::Paragraph, "low water", false),
    ];
    let expected = [("Tides | Noon | high water", true), ("Dusk", true), ("low water", false)];
    assert_eq!(told(&blocks), expected.map(|(text, marked)| (text.to_owned(), marked)));
}

fn generated_words(seeded: &mut Seeded, most: u64) -> String {
    let count = seeded.below(most.saturating_add(1));
    seeded.words(count)
}

fn generated_block(seeded: &mut Seeded, out: &mut String) {
    match seeded.below(7) {
        0 => {
            let marks = "#".repeat(at(u32::try_from(seeded.below(6).saturating_add(1)).unwrap_or(1)));
            out.push_str(&marks);
            out.push(' ');
            out.push_str(&generated_words(seeded, 10));
            out.push('\n');
        }
        1 => {
            for _ in 0..=seeded.below(4) {
                out.push_str("- ");
                out.push_str(&generated_words(seeded, 8));
                out.push('\n');
            }
        }
        2 => {
            let (one, two) = (seeded.word(), seeded.word());
            let (three, four) = (generated_words(seeded, 6), generated_words(seeded, 6));
            out.push_str("| ");
            out.push_str(one);
            out.push_str(" | ");
            out.push_str(two);
            out.push_str(" |\n|---|---|\n| ");
            out.push_str(&three);
            out.push_str(" | ");
            out.push_str(&four);
            out.push_str(" |\n");
        }
        3 => {
            let code = generated_words(seeded, 8);
            out.push_str("```\n# not a heading\n\n");
            out.push_str(&code);
            out.push_str("\n```\n");
        }
        4 => out.push_str(&"\n".repeat(usize::try_from(seeded.below(4).saturating_add(1)).unwrap_or(1))),
        _ => {
            out.push_str(&generated_words(seeded, 20));
            out.push_str(".\n\n");
        }
    }
}

fn generated_document(seeded: &mut Seeded, round: u64) -> String {
    let mut text = String::new();
    for _ in 0..=seeded.below(10) {
        generated_block(seeded, &mut text);
    }
    if round.is_multiple_of(6) {
        text.push_str(&"a".repeat(100_000));
        text.push('\n');
    }
    if seeded.below(2) == 0 {
        text = text.trim_end_matches('\n').to_owned();
    }
    text
}

fn line_faults(converted: &Converted, policy: Policy) -> Vec<String> {
    let passages = cut(converted, policy);
    let lines = at(converted.lines());
    let mut cover = vec![0_usize; lines.saturating_add(1)];
    let mut faults = Vec::new();
    let (mut previous, mut reached) = (0_u32, 0_usize);
    for passage in &passages {
        let (start, end) = (at(passage.start), at(passage.end));
        if start != reached || start >= end {
            faults.push(format!("bytes {start}..{end} do not follow {reached}"));
        }
        if passage.first_line < previous.max(1)
            || passage.first_line > passage.last_line
            || at(passage.last_line) > lines
            || passage.first_line != converted.line_at(start)
            || passage.last_line != converted.line_at(end.saturating_sub(1))
        {
            faults.push(format!("lines {}..={} out of order after {previous}", passage.first_line, passage.last_line));
        }
        if passage.first_line == previous && previous > 0 {
            let line_end = converted.start(previous.saturating_add(1));
            let inside = start > converted.start(previous) && start < line_end;
            if !inside {
                faults.push(format!("line {previous} overlaps outside a cut inside it"));
            }
        }
        for line in passage.first_line..=passage.last_line.min(converted.lines()) {
            if let Some(slot) = cover.get_mut(at(line)) {
                *slot = slot.saturating_add(1);
            }
        }
        previous = previous.max(passage.last_line);
        reached = end;
    }
    if reached != if passages.is_empty() { 0 } else { converted.text().len() } {
        faults.push(format!("passages end at {reached} of {}", converted.text().len()));
    }
    faults.extend(line_coverage_faults(converted, &cover));
    faults
}

fn line_coverage_faults(converted: &Converted, cover: &[usize]) -> Vec<String> {
    let mut faults = Vec::new();
    for line in 1..=at(converted.lines()) {
        let number = u32::try_from(line).unwrap_or(0);
        let holds_text = !converted.span(number, number).trim().is_empty();
        if holds_text && cover.get(line).copied().unwrap_or(0) == 0 {
            faults.push(format!("line {line} holding text lies in no passage"));
        }
    }
    faults
}

#[test]
fn every_line_of_generated_markdown_and_text_lies_in_one_passage() -> Result<(), String> {
    let mut seeded = Seeded::new(8_08);
    let mut faults = Vec::new();
    for round in 0..60_u64 {
        let text = generated_document(&mut seeded, round);
        let converted = if round % 2 == 0 { markdown(&text) } else { plain(&text) };
        let policy = if round % 4 == 3 {
            Policy::STANDARD
        } else {
            let target = u32::try_from(1 + round % 9).unwrap_or(1);
            let most = u32::try_from(9 + round % 30).unwrap_or(9);
            Policy::new(target, most).ok_or("a policy")?
        };
        let found = line_faults(&converted, policy);
        faults.extend(found.into_iter().map(|fault| format!("round {round}: {fault}")));
    }
    assert_eq!(faults, Vec::<String>::new());
    Ok(())
}

fn starts(converted: &Converted) -> Vec<u32> {
    cut(converted, Policy::STANDARD).iter().map(|passage| passage.start).collect()
}

fn found(converted: &Converted) -> Result<Vec<String>, String> {
    let texts = pieces(converted, 200, 400)?;
    Ok(texts.iter().flat_map(|text| terms(text)).collect())
}

#[test]
fn a_long_line_is_cut_at_its_last_sentence_in_reach() {
    let sentence = "Гавань закрыта до рассвета и до прилива. ";
    let line = sentence.repeat(56);
    assert_eq!(starts(&plain(&line)), [0, u32::try_from(4_096 / sentence.len() * sentence.len()).unwrap_or(0)]);
}

#[test]
fn a_long_sentence_is_cut_at_its_last_word_in_reach() -> Result<(), String> {
    let line = (0..380).map(|number| format!("слово{number}")).collect::<Vec<_>>().join(" ");
    let converted = plain(&line);
    assert_eq!(starts(&converted).len(), 2);
    assert_eq!(found(&converted)?, terms(&line));
    Ok(())
}

#[test]
fn a_line_break_in_reach_wins_over_a_later_sentence() {
    let short = "Гавань закрыта.\n";
    let text = format!("{short}{}", "Гавань закрыта до рассвета и до прилива. ".repeat(56));
    assert_eq!(starts(&plain(&text)).get(1).copied(), u32::try_from(short.len()).ok());
}

#[test]
fn no_word_of_a_text_is_cut_in_two() -> Result<(), String> {
    let words = [
        "гаваньгавань",
        "é",
        "корабельный.",
        "\u{65e5}\u{672c}",
        "маяк",
        "longer-word",
        "Прилив!",
        "\u{915}\u{93e}\u{92e}",
    ];
    let mut random = Seeded::new(0x51f7_0513);
    for _ in 0..40 {
        let count = random.below(1_200);
        let picks = (0..count).filter_map(|_| words.get(usize::try_from(random.below(8)).unwrap_or(0)));
        let line = picks.copied().collect::<Vec<_>>().join(" ");
        let converted = plain(&line);
        assert_eq!(found(&converted)?, terms(converted.text()), "{line:?}");
    }
    Ok(())
}
