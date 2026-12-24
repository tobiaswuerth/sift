use std::sync::Arc;
use std::time::Duration;

use sift_core::time::Deadline;
use sift_encode::Encoder;
use sift_search::answer::{Answer, Learned, Request};
use sift_search::nearest::distance;
use sift_search::search;
use sift_testkit::clock::Ticking;
use sift_testkit::encoder::{Fake, Manner};
use sift_testkit::kit::Kit;
use sift_testkit::meaning::{encode, meant};

use crate::buried::one_segment_of;
use crate::hurried::Hurried;
use crate::lateness::{never_silent, quiet, sweep};
use crate::learned::ready;
use crate::widths::{Filing, aliasing, beginning, held};

type Tested = Result<(), Box<dyn std::error::Error>>;

const EVERY: Duration = Duration::from_secs(60);
const WIDTH: u32 = 8;

fn timed() -> Result<(Arc<Ticking>, Kit), Box<dyn std::error::Error>> {
    let ticking = Arc::new(Ticking::default());
    let kit = Kit::timed(Arc::<Ticking>::clone(&ticking))?;
    Ok((ticking, kit))
}

#[test]
fn a_phrase_asked_with_meaning_out_of_time_is_never_ranked_in_part_without_a_word() -> Tested {
    let (ticking, kit) = timed()?;
    for number in 0..6 {
        let (boats, herds) = ("ferry ".repeat(number), "herd ".repeat(6 - number));
        kit.tree.put(&format!("{number}.md"), &format!("{boats}stripes of {herds}"));
    }
    kit.sync()?;
    let encoder: Arc<dyn Encoder> = Arc::new(Fake::with("model", Manner::aliased(&[["boat", "ferry"]])));
    encode(&kit, &encoder, EVERY)?;
    let query = "boat \"stripes of herd\"";
    let whole = meant(&kit, query, 4_000, Some(&encoder))?;
    assert_eq!((whole.hits.len(), whole.partial.clone()), (6, None));
    let all = sweep(&quiet(&kit)?, &ticking, &Request::one(query, 4_000), &ready(&encoder), 0..500)?;
    never_silent(&all, &whole);
    Ok(())
}

fn scattered(codes: &[u8]) -> Filing {
    let near = beginning(codes, WIDTH);
    let far: Vec<u8> = near.iter().map(|value| value.cast_signed().saturating_neg().cast_unsigned()).collect();
    let rows = 3_300_u32;
    let clusters = 100_u32;
    let mut all = near.clone();
    all.resize(near.len().saturating_mul(3_300), 0);
    let starts = (0..=clusters).map(|number| if number == clusters { rows } else { number }).collect();
    let centres = (0..clusters).flat_map(|number| if number == 0 { near.clone() } else { far.clone() }).collect();
    Filing { width: WIDTH, short: WIDTH, own: 1.0, codes: all, centres, starts }
}

#[test]
fn a_store_kept_by_clusters_that_is_cut_short_never_loses_a_hit_without_a_word() -> Tested {
    let (ticking, kit) = timed()?;
    let kit = held(kit, scattered)?;
    let encoder = aliasing();
    let whole = meant(&kit, "automobile", 4_000, Some(&encoder))?;
    assert_eq!((whole.hits.len(), whole.partial.clone()), (1, None));
    let all = sweep(&quiet(&kit)?, &ticking, &Request::one("automobile", 4_000), &ready(&encoder), 0..120)?;
    never_silent(&all, &whole);
    Ok(())
}

fn unlisted(codes: &[u8], rows: usize) -> Filing {
    let near = beginning(codes, WIDTH);
    let mut all = near.clone();
    all.resize(near.len().saturating_mul(rows), 0);
    Filing { width: WIDTH, short: WIDTH, own: 1.0, codes: all, centres: near, starts: vec![1, 1] }
}

#[test]
fn as_many_rows_as_are_scored_exactly_are_scored_without_the_clusters() -> Tested {
    let few = held(Kit::new()?, |codes| unlisted(codes, 3_200))?;
    let answer = meant(&few, "automobile", 4_000, Some(&aliasing()))?;
    assert_eq!((answer.hits.len(), answer.partial), (1, None));
    let many = held(Kit::new()?, |codes| unlisted(codes, 3_201))?;
    let broken = meant(&many, "automobile", 4_000, Some(&aliasing()))?;
    assert_eq!(broken.hits, []);
    assert!(broken.partial.is_some_and(|told| told.contains("could not be read")));
    Ok(())
}

#[test]
fn a_phrase_that_is_held_is_never_called_absent_for_lack_of_time() -> Tested {
    let hurried = Hurried::over(Arc::default(), |kit| {
        for number in 0..6 {
            kit.tree.put(&format!("{number}.md"), &format!("zebra {number}\n\nstripes of herd {number}"));
            kit.sync()?;
        }
        Ok(())
    })?;
    for budget in 0..600 {
        let answer = hurried.within(&["\"stripes of\" -zebra".to_owned()], budget)?.answer;
        assert_eq!(answer.absent, [], "budget {budget}");
    }
    Ok(())
}

#[test]
fn a_hit_that_costs_exactly_the_size_is_shown_whole() -> Tested {
    let kit = Kit::new()?;
    let text = format!("# first\n\nneedle {}\n\n# last\n\nneedle needle needle", "grass ".repeat(200).trim_end());
    kit.tree.put("a.md", &text);
    kit.sync()?;
    let whole = kit.search("needle", 4_000)?.cost();
    let shown = |size: usize| -> Result<Vec<(String, bool)>, Box<dyn std::error::Error>> {
        Ok(kit.search("needle", size)?.hits.into_iter().map(|hit| (hit.text, hit.cut)).collect())
    };
    assert_eq!(shown(whole)?, [(text, false)]);
    assert_eq!(shown(whole.saturating_sub(1))?.iter().map(|(_, cut)| *cut).collect::<Vec<_>>(), [true]);
    Ok(())
}

#[test]
fn a_beginning_of_as_many_words_as_are_searched_is_searched_without_a_note() -> Tested {
    let kit = Kit::new()?;
    let letters = || ('a'..='z').map(String::from);
    let endings: Vec<String> = letters().flat_map(|one| letters().map(move |other| format!("{one}{other}"))).collect();
    for (beginning, count) in [("aq", 64), ("zq", 65)] {
        let words: Vec<String> = endings.iter().take(count).map(|ending| format!("{beginning}{ending}")).collect();
        kit.tree.put(&format!("{beginning}.txt"), &words.join(" "));
    }
    kit.sync()?;
    assert_eq!(kit.search("aq*", 100_000)?.partial, None);
    let told = "`zq*` matched 65 words: the 64 most common were searched";
    assert_eq!(kit.search("zq*", 100_000)?.partial.as_deref(), Some(told));
    Ok(())
}

#[test]
fn the_number_of_passages_checked_for_a_phrase_is_written_in_full() -> Tested {
    let kit = Kit::new()?;
    for number in 0..1_006 {
        kit.tree.put(&format!("{number}.txt"), &format!("alpha beta number{number}"));
    }
    one_segment_of(&kit, 2_000)?;
    let deadline = Deadline::within(kit.clock.as_ref(), Duration::from_secs(30));
    for (phrase_checks, said) in [(999, "999"), (1_000, "1,000"), (1_005, "1,005")] {
        let request = Request { phrase_checks, ..Request::one("\"alpha beta\"", 4_000) };
        let answer = search(&kit.pool, &kit.scopes(), &request, deadline, &Learned::default())?;
        let told = format!(
            "more than {said} passages of a segment hold the words of a quoted phrase: only the {said} best by those words were checked for it"
        );
        assert_eq!(answer.partial, Some(told));
    }
    Ok(())
}

#[test]
fn only_the_first_64_letters_of_a_name_are_compared() {
    let name = |ending: &str| format!("{}{ending}", "x".repeat(63));
    assert_eq!(distance(&name("a"), &name("b")), 1);
    assert_eq!(distance(&name("ab"), &name("ac")), 0);
}

fn asked_for(fields: &[&str], held: &[&str]) -> Result<String, Box<dyn std::error::Error>> {
    let kit = Kit::new()?;
    let front: Vec<String> = held.iter().map(|name| format!("{name}: 1")).collect();
    let fillers: Vec<String> = (0..20).map(|number| format!("{}{number}: 1", "q".repeat(20))).collect();
    kit.tree.put("a.md", &format!("---\n{}\n{}\n---\na gull", front.join("\n"), fillers.join("\n")));
    kit.sync()?;
    let deadline = Deadline::within(kit.clock.as_ref(), Duration::from_secs(30));
    let fields = fields.iter().map(|name| (*name).to_owned()).collect();
    let request = Request { fields, ..Request::one("gull", 4_000) };
    let answer = search(&kit.pool, &kit.scopes(), &request, deadline, &Learned::default())?;
    let told = answer.partial.unwrap_or_default();
    Ok(told.split_once("the nearest by name: ").ok_or("a list")?.1.to_owned())
}

#[test]
fn a_field_that_holds_the_name_asked_for_is_as_near_as_one_a_letter_away() -> Tested {
    let near = asked_for(&["year"], &["publicationyear", "aear", "abar"])?;
    assert!(near.starts_with("aear, publicationyear, abar, "), "{near}");
    Ok(())
}

#[test]
fn the_nearest_fields_are_those_of_the_first_five_names_asked_for() -> Tested {
    let far = ["aaaaaaaaaaaa1", "aaaaaaaaaaaa2", "aaaaaaaaaaaa3", "aaaaaaaaaaaa4"];
    let near = asked_for(&[&far[..], &["colur", "yeaq"]].concat(), &["colour", "year", "cabur"])?;
    assert!(near.starts_with("colour, cabur, year, "), "{near}");
    Ok(())
}

#[test]
fn two_hundred_passages_are_ranked_after_words_and_meaning_are_joined() -> Tested {
    let kit = Kit::new()?;
    for number in 0..201 {
        kit.tree.put(&format!("w{number}.txt"), &format!("ferry sails far along coast number{number}"));
        kit.tree.put(&format!("m{number}.txt"), &format!("boat boat boat boat n{number}"));
    }
    kit.sync()?;
    let encoder: Arc<dyn Encoder> = Arc::new(Fake::with("model", Manner::aliased(&[["boat", "ferry"]])));
    encode(&kit, &encoder, EVERY)?;
    let named = |answer: &Answer| answer.hits.len() + answer.left_out.len();
    let words = kit.search("ferry", 1_000_000)?;
    let answer = meant(&kit, "ferry", 1_000_000, Some(&encoder))?;
    let by_meaning = answer.hits.iter().take_while(|hit| hit.at.starts_with("kit/m")).count();
    assert_eq!((named(&words), named(&answer), answer.more), (200, 200, 0));
    assert!(by_meaning >= 199, "the last of a leg weighs as much as what the leg lacks: {by_meaning}");
    Ok(())
}

#[test]
fn every_step_of_a_search_is_timed() -> Tested {
    let (ticking, kit) = timed()?;
    kit.tree.put("a.txt", "zebra");
    kit.sync()?;
    ticking.tick(Duration::from_micros(1));
    let answer = kit.search("zebra", 4_000)?;
    assert!(answer.steps.iter().all(|timed| timed.took > Duration::ZERO), "{:?}", answer.steps);
    assert_eq!(answer.steps.len(), 6);
    Ok(())
}
