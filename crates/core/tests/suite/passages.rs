use sift_core::markup::{markdown, plain, titled};
use sift_core::passages::{Policy, cut};
use sift_core::text::Converted;

fn pieces(converted: &Converted, target: u32, most: u32) -> Result<Vec<&str>, String> {
    let policy = Policy::new(target, most).ok_or("a policy")?;
    let cuts = cut(converted, policy);
    let slice = |from: u32, to: u32| converted.text().get(usize::try_from(from).ok()?..usize::try_from(to).ok()?);
    let pieces: Vec<&str> = cuts.iter().filter_map(|passage| slice(passage.start, passage.end)).collect();
    assert_eq!(pieces.concat(), converted.text(), "the passages are the text, each part once");
    Ok(pieces)
}

#[test]
fn a_title_stays_with_the_text_under_it_though_together_they_pass_the_target() -> Result<(), String> {
    let record = titled("A title of five words", "one two three four five six");
    assert_eq!(pieces(&record, 4, 8)?, ["A title of five words\n\none two three four five six"]);
    let longer = titled("Title", "one two three four\n\nfive six seven eight");
    assert_eq!(pieces(&longer, 4, 8)?, ["Title\n\none two three four\n\n", "five six seven eight"]);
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
