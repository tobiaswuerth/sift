use sift_core::markup::{markdown, titled};
use sift_core::num::wide;
use sift_core::passages::{Policy, cut};
use sift_core::text::{Converted, MOST_HEADING};
use sift_core::words::terms;

const LONG: usize = 1 << 20;
const MARK: &str = "\u{2026}";

fn paths(converted: &Converted) -> Vec<Vec<String>> {
    let lines: Vec<u32> = cut(converted, Policy::STANDARD).iter().map(|passage| passage.first_line).collect();
    converted.unders(&lines)
}

fn assert_bounded(converted: &Converted) {
    let paths = paths(converted);
    assert!(paths.len() > 200, "{}", paths.len());
    let longest = paths.iter().flatten().map(String::len).max();
    assert_eq!(longest, Some("wave ".repeat(40).trim_end().len().saturating_add(MARK.len())));
    let copied: usize = paths.iter().flatten().map(String::len).sum();
    assert!(wide(copied) < wide(converted.text().len()), "{copied} bytes");
}

#[test]
fn a_heading_without_end_gives_each_passage_under_it_only_its_beginning() {
    let line = "wave ".repeat(LONG / 5);
    let converted = markdown(&format!("# {line}\n\nthe sea below"));
    assert_bounded(&converted);
    assert!(converted.text().contains(line.trim_end()));
}

#[test]
fn the_title_of_a_record_without_end_is_clipped_alike_and_stays_in_the_text() {
    let line = "wave ".repeat(LONG / 5);
    let converted = titled(&line, "the sea below");
    assert_bounded(&converted);
    assert!(converted.text().contains(line.trim_end()));
}

fn title(heading: &str) -> Vec<String> {
    paths(&markdown(&format!("# {heading}\ntext"))).concat()
}

#[test]
fn a_heading_is_whole_up_to_the_bound_and_ends_with_a_word_behind_it() {
    let fits = format!("{} end", "k".repeat(196));
    assert_eq!((MOST_HEADING, title(&fits)), (200, vec![fits.clone()]));
    assert_eq!(title(&format!("{fits}s")), [format!("{}{MARK}", "k".repeat(196))]);
    let last = format!("{} {}", "k".repeat(100), "e".repeat(99));
    assert_eq!(title(&format!("{last}, more words")), [format!("{last}{MARK}")]);
    assert_eq!(title(&format!("{last}e, more words")), [format!("{}{MARK}", "k".repeat(100))]);
    assert_eq!(title(&"\u{65e5}".repeat(67)), [format!("{}{MARK}", "\u{65e5}".repeat(66))]);
    let marked = format!("{} {}e\u{301}", "k".repeat(100), "e".repeat(98));
    assert_eq!(title(&format!("{marked} more words")), [format!("{}{MARK}", "k".repeat(100))]);
}

#[test]
fn a_heading_whose_first_word_passes_the_bound_is_shown_as_cut_and_lends_no_word() {
    let long = title(&"k".repeat(1_000));
    assert_eq!((long.concat().as_str(), terms(&long.join(" "))), (MARK, Vec::new()));
    assert_eq!(title(&"k".repeat(201)).concat(), MARK);
    assert_eq!(title(&"\u{10400}".repeat(100)).concat(), MARK);
    assert_eq!(title(&format!("k{}", "\u{10400}".repeat(100))).concat(), MARK);
    assert_eq!(title(&"-".repeat(300)).concat(), MARK);
    let cut = title(&format!("the committee {}", "k".repeat(1_000)));
    assert_eq!(
        (cut.concat(), terms(&cut.join(" "))),
        (format!("the committee{MARK}"), vec!["the".to_owned(), "committee".to_owned()])
    );
}
