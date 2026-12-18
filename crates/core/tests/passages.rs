use sift_core::markup::{markdown, plain};
use sift_core::passages::{Policy, cut};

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
