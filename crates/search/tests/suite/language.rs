use std::collections::BTreeSet;

use sift_core::query::holds;
use sift_core::words::sequence;
use sift_search::answer::{Answer, Missing};
use sift_search::refusal::Refusal;
use sift_testkit::kit::{Kit, VPN, filled};
use sift_testkit::seeded::Seeded;

type Tested = Result<(), Box<dyn std::error::Error>>;

fn lines_of(answer: &Answer, keep: impl Fn(&str) -> bool) -> Vec<String> {
    let mut lines: Vec<String> = answer
        .hits
        .iter()
        .flat_map(|hit| hit.text.lines())
        .filter(|line| !line.is_empty() && keep(line))
        .map(str::to_owned)
        .collect();
    lines.sort();
    lines
}

fn texts(answer: &Answer) -> Vec<String> {
    lines_of(answer, |line| !line.starts_with('#'))
}

fn asked(kit: &Kit, query: &str) -> Result<Vec<String>, Refusal> {
    Ok(texts(&kit.search(query, 1_000_000)?))
}

fn fox() -> Result<Kit, Box<dyn std::error::Error>> {
    let kit = Kit::new()?;
    kit.tree.put(
        "fox.md",
        "# One\n\nThe quick brown fox jumps.\n\n# Two\n\nA brown dog and a red fox.\n\n# Three\n\nthe fox is brown\n",
    );
    kit.tree.put("lines.md", "# L\n\nred fox\nruns fast\n\n# M\n\nunrelated words\n");
    kit.tree.put("head.md", "# Alpha Beta\n\nthe body speaks of gamma\n\n## Delta\n\nmore about epsilon\n");
    kit.sync()?;
    Ok(kit)
}

#[test]
fn a_phrase_finds_only_passages_holding_its_words_in_that_order() -> Tested {
    let kit = fox()?;
    assert_eq!(asked(&kit, "\"brown fox\"")?, ["The quick brown fox jumps."]);
    assert_eq!(asked(&kit, "\"BROWN   Fox\"")?, ["The quick brown fox jumps."]);
    assert_eq!(asked(&kit, "\"fox brown\"")?, Vec::<String>::new());
    assert_eq!(asked(&kit, "\"brown dog\"")?, ["A brown dog and a red fox."]);
    assert_eq!(asked(&kit, "\"quick fox\"")?, Vec::<String>::new());
    assert_eq!(kit.search("\"fox brown\"", 100)?.partial, None);
    Ok(())
}

#[test]
fn a_phrase_may_run_across_a_line_break() -> Tested {
    let kit = fox()?;
    assert_eq!(asked(&kit, "\"fox runs fast\"")?, ["red fox", "runs fast"]);
    assert_eq!(asked(&kit, "\"fast fox\"")?, Vec::<String>::new());
    Ok(())
}

#[test]
fn a_phrase_may_lie_in_the_heading_path_of_a_passage() -> Tested {
    let kit = fox()?;
    assert_eq!(
        lines_of(&kit.search("\"alpha beta\"", 1_000_000)?, |line| line.starts_with('#')),
        ["# Alpha Beta", "## Delta"]
    );
    let under = kit.search("\"beta delta\"", 1_000_000)?;
    assert_eq!(under.hits.iter().map(|hit| hit.under.as_str()).collect::<Vec<_>>(), ["Alpha Beta > Delta"]);
    assert_eq!(asked(&kit, "\"beta alpha\"")?, Vec::<String>::new());
    Ok(())
}

#[test]
fn a_phrase_with_a_word_the_store_lacks_finds_nothing_and_names_it() -> Tested {
    let kit = fox()?;
    let answer = kit.search("\"brown unicorn\"", 100)?;
    assert_eq!(texts(&answer), Vec::<String>::new());
    assert_eq!(answer.absent, [Missing { word: "unicorn".to_owned(), nearest: None }]);
    Ok(())
}

#[test]
fn a_phrase_beside_loose_words_ranks_by_all_of_them_but_holds_the_phrase() -> Tested {
    let kit = fox()?;
    let found = asked(&kit, "dog \"brown fox\"")?;
    assert_eq!(found, ["The quick brown fox jumps."]);
    assert_eq!(asked(&kit, "\"brown fox\" \"red fox\"")?, Vec::<String>::new());
    assert_eq!(asked(&kit, "\"red fox\" \"red fox\"")?, ["A brown dog and a red fox.", "red fox", "runs fast"]);
    Ok(())
}

fn covered(answer: &Answer) -> Result<BTreeSet<(String, u32)>, Box<dyn std::error::Error>> {
    let mut set = BTreeSet::new();
    for hit in &answer.hits {
        let (path, lines) = hit.at.rsplit_once(':').ok_or("a pointer names its lines")?;
        let (first, last) = lines.split_once('-').ok_or("a range names its ends")?;
        for line in first.parse::<u32>()?..=last.parse::<u32>()? {
            set.insert((path.to_owned(), line.saturating_sub(1).div_euclid(4)));
        }
    }
    Ok(set)
}

type Passage = (String, u32, Vec<String>);

fn corpus(kit: &Kit, seeded: &mut Seeded) -> Vec<Passage> {
    let mut passages = Vec::new();
    for number in 0..14 {
        let mut text = String::new();
        for section in 0..seeded.below(5).saturating_add(2) {
            let length = seeded.below(6).saturating_add(3);
            let (heading, body) = (seeded.words(2), seeded.words(length));
            text = format!("{text}# {heading}\n\n{body}\n\n");
            passages.push((
                format!("kit/n{number}.md"),
                u32::try_from(section).unwrap_or(0),
                sequence(&format!("{heading}\n\n{body}")),
            ));
        }
        kit.tree.put(&format!("n{number}.md"), &text);
    }
    passages
}

#[test]
fn phrases_of_a_seeded_corpus_agree_with_a_scan_of_every_passage() -> Tested {
    let (kit, mut seeded) = (Kit::new()?, Seeded::new(5));
    let passages = corpus(&kit, &mut seeded);
    kit.sync()?;
    let mut matched = 0;
    for turn in 0..60 {
        let from = passages.get(usize::try_from(seeded.below(u64::try_from(passages.len())?))?).ok_or("a passage")?;
        let start = usize::try_from(seeded.below(u64::try_from(from.2.len())?))?;
        let phrase: Vec<String> = if turn % 3 == 0 {
            vec![seeded.word().to_owned(), seeded.word().to_owned()]
        } else {
            from.2.iter().skip(start).take(2).cloned().collect()
        };
        let expected: BTreeSet<(String, u32)> = passages
            .iter()
            .filter(|(_, _, words)| holds(words, &phrase))
            .map(|(at, number, _)| (at.clone(), *number))
            .collect();
        matched += expected.len();
        let answer = kit.search(&format!("\"{}\"", phrase.join(" ")), 1_000_000)?;
        assert_eq!((covered(&answer)?, answer.partial), (expected, None), "{phrase:?}");
    }
    assert!(matched > 60, "{matched}");
    Ok(())
}

#[test]
fn a_one_word_phrase_is_the_word() -> Tested {
    let kit = filled()?;
    kit.sync()?;
    assert_eq!(kit.found("\"wireguard\"")?, kit.found("wireguard")?);
    assert!(texts(&kit.search("\"wireguard\"", 1_000_000)?).iter().all(|text| VPN.contains(text.as_str())));
    Ok(())
}

fn prefixed() -> Result<Kit, Box<dyn std::error::Error>> {
    let kit = Kit::new()?;
    kit.tree.put(
        "net.md",
        "# A\n\nnetwork traffic\n\n# B\n\nnetware legacy\n\n# C\n\nnettle soup\n\n# D\n\nnet worth\n\n# E\n\nunrelated words\n",
    );
    kit.tree.put("more.md", "# F\n\nnetwork network network\n\n# G\n\nnothing here\n");
    kit.sync()?;
    Ok(kit)
}

#[test]
fn a_prefix_stands_for_the_words_that_start_so() -> Tested {
    let kit = prefixed()?;
    assert_eq!(
        asked(&kit, "net*")?,
        ["net worth", "nettle soup", "netware legacy", "network network network", "network traffic"]
    );
    assert_eq!(asked(&kit, "NETW*")?, ["netware legacy", "network network network", "network traffic"]);
    assert_eq!(asked(&kit, "netw* soup")?.len(), 4);
    assert_eq!(asked(&kit, "network*")?, asked(&kit, "network")?);
    assert_eq!(asked(&kit, "net* -legacy")?.len(), 4);
    assert_eq!(kit.search("net*", 100)?.absent, []);
    Ok(())
}

#[test]
fn a_prefix_without_a_word_is_absent_and_a_phrase_may_hold_none() -> Tested {
    let kit = prefixed()?;
    let answer = kit.search("zzq*", 100)?;
    assert_eq!((answer.hits.len(), answer.absent), (0, vec![Missing { word: "zzq*".to_owned(), nearest: None }]));
    let beside = kit.search("zzq* nettle", 100)?;
    assert_eq!(texts(&beside), ["nettle soup"]);
    assert_eq!(beside.absent, [Missing { word: "zzq*".to_owned(), nearest: None }]);
    Ok(())
}

fn letters(number: usize) -> String {
    let mut names = ('a'..='z').flat_map(|first| ('a'..='z').map(move |second| format!("tok{first}{second}")));
    names.nth(number).unwrap_or_default()
}

#[test]
fn a_prefix_of_more_than_sixty_four_words_searches_the_most_common_and_says_so() -> Tested {
    let kit = Kit::new()?;
    for number in 0..70 {
        kit.tree.put(&format!("w{number:02}.md"), &format!("about {}", letters(number)));
    }
    kit.sync()?;
    let answer = kit.search("tok*", 1_000_000)?;
    let note = "`tok*` matched 70 words: the 64 most common were searched";
    assert_eq!(answer.partial.as_deref(), Some(note));
    assert_eq!(answer.hits.len(), 64);
    assert!(answer.hits.iter().any(|hit| hit.text == format!("about {}", letters(0))));
    assert!(answer.hits.iter().any(|hit| hit.text == format!("about {}", letters(63))));
    assert!(answer.hits.iter().all(|hit| hit.text != format!("about {}", letters(64))));
    let sixty = kit.search("toka*", 1_000_000)?;
    assert_eq!((sixty.hits.len(), sixty.partial), (26, None));
    Ok(())
}

#[test]
fn a_more_common_word_wins_a_place_among_the_sixty_four() -> Tested {
    let kit = Kit::new()?;
    for number in 0..70 {
        kit.tree.put(&format!("w{number:02}.md"), &format!("about {}", letters(number)));
    }
    kit.tree.put("last.md", &format!("{0} {0}\n\n{0} again\n\nonly {0}", letters(69)));
    kit.sync()?;
    let answer = kit.search("tok*", 1_000_000)?;
    assert!(answer.hits.iter().any(|hit| hit.text == format!("about {}", letters(69))));
    assert!(answer.hits.iter().all(|hit| hit.text != format!("about {}", letters(63))));
    Ok(())
}

#[test]
fn a_word_the_store_lacks_is_absent_with_its_nearest_indexed_word() -> Tested {
    let kit = filled()?;
    kit.sync()?;
    let swapped = kit.search("wirgeuard", 100)?;
    assert_eq!(swapped.absent, [Missing { word: "wirgeuard".to_owned(), nearest: Some("wireguard".to_owned()) }]);
    assert_eq!(swapped.hits.len(), 0);
    let one = kit.search("wireguardx clientt", 100)?;
    assert_eq!(
        one.absent,
        [
            Missing { word: "wireguardx".to_owned(), nearest: Some("wireguard".to_owned()) },
            Missing { word: "clientt".to_owned(), nearest: Some("client".to_owned()) }
        ]
    );
    let far = kit.search("wireguard xylophone", 1_000_000)?;
    assert_eq!(far.absent, [Missing { word: "xylophone".to_owned(), nearest: None }]);
    assert_eq!(texts(&far).len(), 2);
    assert_eq!(kit.search("wireguard client", 100)?.absent, []);
    Ok(())
}

#[test]
fn a_word_two_edits_away_is_near_and_three_are_not() -> Tested {
    let kit = filled()?;
    kit.sync()?;
    assert_eq!(
        kit.search("wirgeuardd", 100)?.absent,
        [Missing { word: "wirgeuardd".to_owned(), nearest: Some("wireguard".to_owned()) }]
    );
    assert_eq!(kit.search("wirgeuarddd", 100)?.absent, [Missing { word: "wirgeuarddd".to_owned(), nearest: None }]);
    Ok(())
}

#[test]
fn a_word_held_by_any_searched_segment_is_not_absent() -> Tested {
    let kit = Kit::new()?;
    for number in 0..8 {
        kit.tree.put(&format!("a{number}.md"), &format!("common {}", letters(number)));
    }
    kit.sync()?;
    let near = kit.search("toka tokb zzzzzz", 100)?;
    let expected = [
        Missing { word: "toka".to_owned(), nearest: Some("tokaa".to_owned()) },
        Missing { word: "tokb".to_owned(), nearest: Some("tokab".to_owned()) },
        Missing { word: "zzzzzz".to_owned(), nearest: None },
    ];
    assert_eq!(near.absent, expected);
    assert_eq!(kit.search("tokaa tokah", 100)?.absent, []);
    Ok(())
}

#[test]
fn a_query_whose_words_are_all_absent_skips_the_words_leg_and_names_the_nearest() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("vpn.txt", "opener vpn client");
    kit.sync()?;
    let answer = kit.search("openVp", 100_000)?;
    assert_eq!(answer.hits, []);
    assert_eq!(answer.absent, [Missing { word: "openvp".to_owned(), nearest: Some("opener".to_owned()) }]);
    assert_eq!(answer.partial, None);
    Ok(())
}
