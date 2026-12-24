use sift_core::hash::ContentHash;
use sift_core::markup::{markdown, plain, titled};
use sift_core::num::{at, far};
use sift_core::passages::{Passage, Policy, cut};
use sift_core::text::{Block, Converted, Kind, decoded, headed, key, paths, told};
use sift_core::words::terms;
use sift_testkit::seeded::Seeded;

const fn block(kind: Kind, first_line: u32, last_line: u32) -> Block {
    Block { kind, first_line, last_line, place: None, marked: false }
}

#[test]
fn plain_text_becomes_paragraphs_between_blank_lines() {
    let converted = plain("\u{feff}one\r\ntwo\r\n\r\n  \r\nthree\r\n");
    assert_eq!(converted.text(), "one\ntwo\n\n  \nthree\n");
    assert_eq!(converted.lines(), 5);
    assert_eq!(converted.blocks(), [block(Kind::Paragraph, 1, 2), block(Kind::Paragraph, 5, 5)]);
    assert_eq!(converted.span(1, 2), "one\ntwo");
    assert_eq!(converted.span(3, 4), "\n  ");
    assert_eq!(converted.span(5, 9), "three");
    assert_eq!(converted.span(0, 0), "");
    assert_eq!(converted.span(4, 2), "");
    assert_eq!((converted.start(1), converted.start(2), converted.start(6), converted.start(0)), (0, 4, 18, 18));
    assert_eq!((converted.line_at(0), converted.line_at(3), converted.line_at(4), converted.line_at(17)), (1, 1, 2, 5));
    assert_eq!(plain(""), Converted::default());
    assert_eq!(plain("no newline").lines(), 1);
}

#[test]
fn markdown_is_split_into_headings_code_items_tables_and_paragraphs() {
    let text = "# Title\nintro\nmore\n\n## Part ##\n- one\n  goes on\n- two\n1. three\n2) four\n\n| a | b |\n| 1 | 2 |\nafter\n\n```rust\n# not a heading\n\n```\n~~~\nopen";
    let converted = markdown(text);
    let expected = [
        block(Kind::Heading(1), 1, 1),
        block(Kind::Paragraph, 2, 3),
        block(Kind::Heading(2), 5, 5),
        block(Kind::Item, 6, 7),
        block(Kind::Item, 8, 8),
        block(Kind::Item, 9, 9),
        block(Kind::Item, 10, 10),
        block(Kind::Table, 12, 13),
        block(Kind::Paragraph, 14, 14),
        block(Kind::Code, 16, 19),
        block(Kind::Code, 20, 21),
    ];
    assert_eq!(converted.blocks(), expected);
    assert_eq!(converted.unders(&[1]).concat(), ["Title"]);
    assert_eq!(converted.unders(&[4]).concat(), ["Title"]);
    assert_eq!(converted.unders(&[13]).concat(), ["Title", "Part"]);
    assert_eq!(markdown("text\n# Late").unders(&[1]).concat().len(), 0);
    assert_eq!(converted.title(&block(Kind::Heading(2), 5, 5)), "Part");
    let levels = markdown("####### seven\n#none\n#\n### three\n## two\n# one\n*bold* text\n12 apples\n3.no");
    assert_eq!(
        levels.blocks(),
        [
            block(Kind::Paragraph, 1, 2),
            block(Kind::Heading(1), 3, 3),
            block(Kind::Heading(3), 4, 4),
            block(Kind::Heading(2), 5, 5),
            block(Kind::Heading(1), 6, 6),
            block(Kind::Paragraph, 7, 9)
        ]
    );
    assert_eq!(levels.unders(&[9]).concat(), ["one"]);
    assert_eq!(levels.unders(&[5]).concat(), ["", "two"]);
    let heading = |level, line, title| sift_core::text::Heading { level, line, title };
    let nested =
        [heading(1, 1, "a"), heading(2, 2, "b"), heading(3, 3, "c"), heading(2, 4, "d"), heading(1, 9, "late")];
    assert_eq!(paths(nested.into_iter(), &[3, 4]), [vec!["a", "b", "c"], vec!["a", "d"]]);
}

#[test]
fn a_record_is_laid_out_as_its_title_over_its_text() {
    let converted = titled("  A  spread\ntitle ", "first\n\nsecond");
    assert_eq!(converted.text(), "A spread title\n\nfirst\n\nsecond");
    assert_eq!(
        converted.blocks(),
        [block(Kind::Heading(1), 1, 1), block(Kind::Paragraph, 3, 3), block(Kind::Paragraph, 5, 5)]
    );
    assert_eq!(converted.unders(&[5]).concat(), ["A spread title"]);
    assert_eq!(titled(" ", "only text"), plain("only text"));
}

#[test]
fn a_kind_survives_its_tag() {
    let kinds = [Kind::Paragraph, Kind::Code, Kind::Item, Kind::Table, Kind::Heading(1), Kind::Heading(6)];
    for kind in kinds {
        assert_eq!(Kind::of(kind.tag()), Some(kind));
    }
    assert_eq!([Kind::of(4), Kind::of(10), Kind::of(17), Kind::of(255)], [None; 4]);
}

const fn passage(start: u32, end: u32, first_line: u32, last_line: u32) -> Passage {
    Passage { start, end, first_line, last_line, first_place: None, last_place: None, marked: false }
}

#[test]
fn a_policy_needs_a_target_and_a_most_no_smaller() {
    assert_eq!(Policy::new(0, 5), None);
    assert_eq!(Policy::new(6, 5), None);
    assert_eq!(Policy::new(5, 5).map(Policy::target), Some(5));
    assert_eq!(Policy::STANDARD.target(), 200);
}

#[test]
fn passages_follow_headings_and_the_word_target() -> Result<(), String> {
    let policy = Policy::new(4, 6).ok_or("policy")?;
    let converted = markdown("\nlead a b\n\n# One\nc d e\n\nf g\n\n# Two\n# Three\nh");
    let passages = cut(&converted, policy);
    assert_eq!(passages, [passage(0, 11, 1, 3), passage(11, 24, 4, 6), passage(24, 29, 7, 8), passage(29, 44, 9, 11)]);
    assert_eq!(cut(&plain(""), policy).len(), 0);
    assert_eq!(cut(&plain("\n\n"), policy).len(), 0);
    let whole = cut(&plain("a b c d"), policy);
    assert_eq!(whole, [passage(0, 7, 1, 1)]);
    Ok(())
}

#[test]
fn a_passage_is_marked_where_a_model_read_its_blocks() -> Result<(), String> {
    let converted = plain("first\n\nsecond").blocked(vec![
        Block { kind: Kind::Paragraph, first_line: 1, last_line: 1, place: None, marked: false },
        Block { kind: Kind::Paragraph, first_line: 3, last_line: 3, place: None, marked: true },
    ]);
    let policy = Policy::new(1, 1).ok_or("policy")?;
    let passages = cut(&converted, policy);
    assert_eq!(passages.iter().map(|passage| passage.marked).collect::<Vec<_>>(), [false, true]);
    let all = plain("first\n\nsecond").blocked(vec![
        Block { kind: Kind::Paragraph, first_line: 1, last_line: 1, place: None, marked: true },
        Block { kind: Kind::Paragraph, first_line: 3, last_line: 3, place: None, marked: false },
    ]);
    assert_eq!(cut(&all, Policy::STANDARD).iter().map(|passage| passage.marked).collect::<Vec<_>>(), [true, false]);
    Ok(())
}

#[test]
fn a_block_past_the_most_is_cut_at_sentences_then_at_words() -> Result<(), String> {
    let policy = Policy::new(3, 4).ok_or("policy")?;
    let converted = plain("One two. Three four five six seven eight nine. Ten.");
    let passages = cut(&converted, policy);
    let texts: Vec<&str> = passages.iter().filter_map(|cut| converted.text().get(at(cut.start)..at(cut.end))).collect();
    assert_eq!(texts, ["One two. ", "Three four five ", "six seven eight ", "nine. Ten."]);
    assert!(passages.iter().all(|cut| (cut.first_line, cut.last_line) == (1, 1)));
    Ok(())
}

#[test]
fn every_word_of_a_text_lies_in_exactly_one_passage() -> Result<(), String> {
    let mut seeded = Seeded::new(11);
    for round in 0..60 {
        let policy = Policy::new(1 + round % 9, 9 + round % 30).ok_or("policy")?;
        let sections = seeded.below(4);
        let note = seeded.note(sections);
        let converted = if round % 2 == 0 { markdown(&note) } else { plain(&note) };
        let passages = cut(&converted, policy);
        let mut joined = Vec::new();
        let mut reached = 0;
        for passage in &passages {
            assert_eq!(passage.start, reached);
            assert!(passage.start < passage.end && passage.first_line <= passage.last_line);
            assert_eq!(passage.first_line, converted.line_at(at(passage.start)));
            let text = converted.text().get(at(passage.start)..at(passage.end)).ok_or("range")?;
            joined.extend(terms(text));
            reached = passage.end;
        }
        assert_eq!(at(reached), if passages.is_empty() { 0 } else { converted.text().len() });
        assert_eq!(joined, terms(converted.text()));
    }
    Ok(())
}

#[test]
fn an_error_is_told_as_the_text_it_displays() {
    assert_eq!(told(std::io::Error::other("it broke")), "it broke");
    assert_eq!(told("plain"), "plain");
}

#[test]
fn a_text_is_decoded_by_its_byte_order_mark_or_refused() {
    assert_eq!(decoded(b"plain \xc3\xa4").as_deref(), Some("plain \u{e4}"));
    assert_eq!(decoded(b"\xEF\xBB\xBFmarked").as_deref(), Some("marked"));
    assert_eq!(decoded(&[0xFF, 0xFE, 0x67, 0x00, 0xE4, 0x00]).as_deref(), Some("g\u{e4}"));
    assert_eq!(decoded(&[0xFE, 0xFF, 0x00, 0x67, 0x00, 0xE4]).as_deref(), Some("g\u{e4}"));
    assert_eq!(decoded(b"plain \xff"), None);
    assert_eq!(decoded(&[0xFF, 0xFE, 0x67]), None);
    assert_eq!(decoded(&[0xFF, 0xFE, 0x00, 0xD8]), None);
    assert_eq!(decoded(&[0xFF, 0xFE, 0x00, 0x00, 0x67, 0x00, 0x00, 0x00]), None);
}

#[test]
fn the_paths_of_many_lines_in_any_order_agree_with_each_line_alone() {
    let mut seed = 7_u64;
    let mut next = |most: u64| {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (seed >> 33) % most
    };
    let titles: Vec<String> = (0..200).map(|number| format!("h{number}")).collect();
    let mut line = 0_u32;
    let headings: Vec<sift_core::text::Heading<'_>> = titles
        .iter()
        .map(|title| {
            line += u32::try_from(next(5)).unwrap_or(0) + 1;
            sift_core::text::Heading { level: u8::try_from(next(4)).unwrap_or(0) + 1, line, title: title.as_str() }
        })
        .collect();
    let lines: Vec<u32> = (0..300).map(|_| u32::try_from(next(u64::from(line) + 10)).unwrap_or(0)).collect();
    let alone = |wanted: &u32| paths(headings.iter().copied(), &[*wanted]).pop().unwrap_or_default();
    let alone: Vec<Vec<String>> = lines.iter().map(alone).collect();
    assert_eq!(paths(headings.iter().copied(), &lines), alone);
    assert_eq!(paths(headings.iter().copied(), &[]), Vec::<Vec<String>>::new());
}

fn lines_of(converted: &Converted) -> Vec<String> {
    converted.text().split('\n').take(at(converted.lines())).map(str::to_owned).collect()
}

#[test]
fn laying_out_a_text_again_from_its_own_lines_changes_nothing() {
    let pieces = ["a", "ä", " ", "\n", "\r", "\r\n", "\u{feff}", "word"];
    let mut seeded = Seeded::new(23);
    for _ in 0..500 {
        let length = seeded.below(12);
        let text: String = (0..length).filter_map(|_| pieces.get(far(seeded.below(8)))).copied().collect();
        let once = Converted::laid(&text);
        let lines = lines_of(&once);
        let again: String = lines.iter().flat_map(|line| [line.as_str(), "\n"]).collect();
        assert_eq!(lines_of(&Converted::laid(&again)), lines, "{text:?}");
        assert_eq!(Converted::laid(once.text()).text(), once.text(), "{text:?}");
    }
}

#[test]
fn a_heading_path_leads_the_text_it_heads_and_a_key_is_the_front_of_the_hash() {
    assert_eq!(headed(&["One", "Two"], "body"), "One > Two\nbody");
    assert_eq!(headed(&Vec::<String>::new(), "body"), "body");
    let hash = ContentHash::of(b"body");
    assert_eq!(key("body").as_slice(), hash.bytes().get(..16).unwrap_or_default());
}

#[test]
fn a_heading_is_read_as_commonmark_reads_its_indent_its_space_and_its_closing_marks() {
    let converted = markdown("   ## Indented ##\n\n    # Code, not a heading\n\n#\tTabbed\n\n# C#\n\n### ###\n");
    let headings: Vec<(Kind, String)> = converted
        .blocks()
        .iter()
        .filter(|block| matches!(block.kind, Kind::Heading(_)))
        .map(|block| (block.kind, converted.title(block)))
        .collect();
    let expected = [
        (Kind::Heading(2), "Indented"),
        (Kind::Heading(1), "Tabbed"),
        (Kind::Heading(1), "C#"),
        (Kind::Heading(3), ""),
    ];
    assert_eq!(headings, expected.map(|(kind, title)| (kind, title.to_owned())));
}

#[test]
fn a_code_fence_closes_only_with_its_own_mark_at_its_length_or_more_and_nothing_after() {
    let titles = |text: &str| -> Vec<String> {
        let converted = markdown(text);
        let headings = converted.blocks().iter().filter(|block| matches!(block.kind, Kind::Heading(_)));
        headings.map(|block| converted.title(block)).collect()
    };
    assert_eq!(titles("```\n# in\n```js\n# still in\n```\n# after"), ["after"]);
    assert_eq!(titles("````\n```\n# inner\n````\n# after"), ["after"]);
    assert_eq!(titles("~~~~~\n~~~\n# inner\n```\n~~~~~~\n# after"), ["after"]);
    assert_eq!(titles("```\n    ```\n# inside\n   ```\n# after"), ["after"]);
    assert_eq!(titles("    ```\n# heading"), ["heading"]);
    assert_eq!(titles("``` a`b\n# heading"), ["heading"]);
    assert_eq!(titles("~~~ a`b\n# inside"), Vec::<String>::new());
    assert_eq!(titles("``\n# heading"), ["heading"]);
}

#[test]
fn a_line_that_begins_with_a_dot_or_a_bracket_but_no_number_is_no_list_item() {
    assert_eq!(markdown(". one\n) two").blocks(), [block(Kind::Paragraph, 1, 2)]);
    assert_eq!(markdown("1. one\n2) two").blocks(), [block(Kind::Item, 1, 1), block(Kind::Item, 2, 2)]);
}
