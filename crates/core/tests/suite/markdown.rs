use sift_core::markup::{markdown, plain, titled};
use sift_core::text::{Block, Converted, Kind};

struct Shown {
    kind: Kind,
    text: String,
}

const fn block(kind: Kind, first_line: u32, last_line: u32) -> Block {
    Block { kind, first_line, last_line, place: None, marked: false }
}

fn titles(converted: &Converted) -> Vec<String> {
    let headings = converted.blocks().iter().filter(|block| matches!(block.kind, Kind::Heading(_)));
    headings.map(|block| converted.title(block)).collect()
}

fn code(text: &str) -> Vec<String> {
    let converted = markdown(text);
    let shown = converted
        .blocks()
        .iter()
        .map(|block| Shown { kind: block.kind, text: converted.span(block.first_line, block.last_line).to_owned() });
    shown.filter(|shown| shown.kind == Kind::Code).map(|shown| shown.text).collect()
}

#[test]
fn front_matter_is_one_paragraph_whose_comments_are_no_headings() {
    let converted = markdown("---\n# template v2\nkind: note\ntags:\n  - a\n\n---\n# Real\nText\n");
    let expected = [block(Kind::Paragraph, 1, 7), block(Kind::Heading(1), 8, 8), block(Kind::Paragraph, 9, 9)];
    assert_eq!(converted.blocks(), expected);
    assert_eq!(titles(&converted), ["Real"]);
    let marked = markdown("\u{feff}---\r\n# note\r\na: 1\r\n...\r\n# Real\r\n");
    assert_eq!(titles(&marked), ["Real"]);
}

#[test]
fn a_rule_over_a_heading_is_no_front_matter() {
    for text in ["---\n# Real\n---\nText", "---\n# Real\n\nText: more", "\n---\n# Real\na: 1\n---\n"] {
        assert_eq!(titles(&markdown(text)), ["Real"], "{text:?}");
    }
    assert_eq!(titles(&markdown("---\n# Real\na: \"open\n---\n")), ["Real"]);
}

#[test]
fn a_fence_opened_in_a_list_item_is_closed_within_it() {
    for (text, held) in [
        ("- ```sh\n  ls\n  ```\n\n# Next\ntext", "- ```sh\n  ls\n  ```"),
        ("12. ~~~\n    # in\n    ~~~\n# Next", "12. ~~~\n    # in\n    ~~~"),
        ("  *  ```\n     # in\n\n     ```\n# Next", "  *  ```\n     # in\n\n     ```"),
        ("+ ```\n  a\n     ```\n# Next", "+ ```\n  a\n     ```"),
    ] {
        assert_eq!(code(text), [held], "{text:?}");
        assert_eq!(titles(&markdown(text)), ["Next"], "{text:?}");
    }
}

#[test]
fn a_fence_in_a_list_item_ends_with_the_item() {
    assert_eq!(code("- ```\n  a\n- b"), ["- ```\n  a"]);
    assert_eq!(titles(&markdown("- ```\n  # in\n# Next")), ["Next"]);
    assert_eq!(titles(&markdown("- ```\n  # in\n      ```\n  # still\n# Next")), ["Next"]);
    assert_eq!(code("- ```\n  a\n```\nb\n```"), ["- ```\n  a", "```\nb\n```"]);
    assert_eq!(code("- ```\n\ta\n  ```\nb"), ["- ```\n\ta\n  ```"]);
}

#[test]
fn a_mark_without_a_fence_after_it_opens_none() {
    for text in ["-```\n# Next", "- a ```\n# Next", "1 ```\n# Next", "- `` a\n# Next", "-     ```\n# Next"] {
        assert_eq!(titles(&markdown(text)), ["Next"], "{text:?}");
    }
}

#[test]
fn only_a_markdown_heading_loses_its_marks() {
    assert_eq!(titles(&markdown("# C# #\n## #42 Crash")), ["C#", "#42 Crash"]);
    assert_eq!(titles(&titled("#42 Crash on start", "body")), ["#42 Crash on start"]);
    assert_eq!(titles(&titled("## Closing ##", "body")), ["## Closing ##"]);
    let written = Converted::laid("# 1 Results #\n\ntext");
    let blocked = written.blocked(vec![block(Kind::Heading(1), 1, 1), block(Kind::Paragraph, 3, 3)]);
    assert_eq!(titles(&blocked), ["# 1 Results #"]);
}

#[test]
fn a_title_of_nothing_but_a_byte_order_mark_is_no_title() {
    let nothing = titled("\u{feff}", "");
    assert_eq!((nothing.lines(), nothing.blocks().len()), (0, 0));
    assert_eq!(titled(" \u{feff} \n", "body"), titled("", "body"));
    assert_eq!(titled("\u{feff}Title", "body"), titled("Title", "body"));
    assert_eq!(plain("\u{feff}").lines(), 0);
}
