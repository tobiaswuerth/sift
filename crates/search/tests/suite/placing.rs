use sift_search::answer::{Answer, Form, Hit, VersionShown};

fn hit(at: &str, under: &str, text: &str) -> Hit {
    Hit {
        at: at.to_owned(),
        under: under.to_owned(),
        text: text.to_owned(),
        copies: Vec::new(),
        phrasings: vec![0],
        fields: Vec::new(),
        marked: false,
        version: VersionShown::Newest,
        cut: false,
        focus: Some(0),
    }
}

#[test]
fn a_hit_that_fits_enters_as_text_and_spends_its_whole_cost() {
    let mut answer = Answer::default();
    let mut budget = 21;
    answer.place(&mut budget, hit("a.md:1-1", "Top", "ten chars!"), Form::Whole);
    assert_eq!((answer.hits.len(), budget, answer.left_out.len(), answer.more), (1, 0, 0, 0));
}

#[test]
fn a_hit_whose_text_does_not_fit_enters_as_a_pointer() {
    let mut answer = Answer::default();
    let mut budget = 20;
    answer.place(&mut budget, hit("a.md:1-1", "Top", "ten chars!"), Form::Whole);
    assert_eq!(
        (answer.hits.len(), budget, answer.left_out.clone(), answer.more),
        (0, 12, vec!["a.md:1-1".to_owned()], 0)
    );
}

#[test]
fn a_hit_without_text_is_a_pointer_even_when_everything_fits() {
    let mut answer = Answer::default();
    let mut budget = 1_000;
    answer.place(&mut budget, hit("a.md:1-1", "", ""), Form::Whole);
    assert_eq!((answer.hits.len(), budget, answer.left_out.len()), (0, 992, 1));
}

#[test]
fn a_pointer_that_fits_exactly_is_kept_and_one_that_does_not_is_counted() {
    let mut answer = Answer::default();
    let mut budget = 8;
    answer.place(&mut budget, hit("a.md:1-1", "", "text"), Form::Whole);
    assert_eq!((budget, answer.left_out.len(), answer.more), (0, 1, 0));
    answer.place(&mut budget, hit("b.md:1-1", "", "text"), Form::Whole);
    answer.place(&mut budget, hit("c.md:1-1", "", "text"), Form::Whole);
    assert_eq!((budget, answer.left_out.len(), answer.more, answer.hits.len()), (0, 1, 2, 0));
}

#[test]
fn a_hit_whose_room_holds_only_the_cut_mark_and_no_character_stays_a_pointer() {
    let mut answer = Answer::default();
    let mut budget = 19;
    answer.place(&mut budget, hit("a.md:1-1", "", "twelve chars"), Form::Whole);
    assert_eq!((answer.hits.len(), answer.left_out.clone()), (0, vec!["a.md:1-1".to_owned()]));
}

#[test]
fn a_hit_whose_first_character_does_not_fit_the_room_stays_a_pointer() {
    let mut answer = Answer::default();
    let mut budget = 20;
    answer.place(&mut budget, hit("a.md:1-1", "", &"\u{e9}".repeat(10)), Form::Whole);
    assert_eq!((answer.hits.len(), answer.left_out.clone()), (0, vec!["a.md:1-1".to_owned()]));
}

#[test]
fn fitting_cuts_a_hits_text_instead_of_dropping_the_hit() {
    let mut answer = Answer::default();
    let mut budget = 1_000;
    answer.place(&mut budget, hit("a.md:1-1", "", &"x".repeat(100)), Form::Whole);
    answer.fit(60);
    assert_eq!(answer.cost(), 60);
    let hit = answer.hits.first().ok_or("a hit");
    assert!(hit.is_ok_and(|hit| hit.cut && hit.text.len() == 41), "{:?}", answer.hits);
}

#[test]
fn a_hit_is_cut_around_the_place_of_its_match() {
    let mut answer = Answer::default();
    let mut budget = 41;
    let text = format!("{}zebra herd {}", "grass ".repeat(20), "grass ".repeat(20));
    answer.place(&mut budget, Hit { focus: Some(120), ..hit("a.md:1-1", "", &text) }, Form::Whole);
    let shown: Vec<(&str, Option<usize>)> = answer.hits.iter().map(|hit| (hit.text.as_str(), hit.focus)).collect();
    assert_eq!((shown, budget), (vec![("grass zebra herd grass", Some(6))], 0));
}

#[test]
fn a_hit_that_does_not_say_where_it_matches_is_never_cut() {
    let unsaid = || Hit { focus: None, ..hit("a.md:1-1", "", "twelve chars") };
    let mut answer = Answer::default();
    let mut budget = 60;
    answer.place(&mut budget, unsaid(), Form::Whole);
    answer.place(&mut budget, unsaid(), Form::Whole);
    answer.place(&mut budget, unsaid(), Form::Whole);
    assert_eq!((answer.hits.len(), answer.left_out.len(), budget), (3, 0, 0));
    answer.left_out = vec!["b.md:1-1".to_owned()];
    answer.fit(56);
    assert_eq!(
        (answer.hits.len(), answer.left_out.clone(), answer.more),
        (2, vec!["a.md:1-1".to_owned(), "b.md:1-1".to_owned()], 0)
    );
    answer.fit(24);
    assert_eq!((answer.hits.len(), answer.left_out, answer.more), (0, vec!["a.md:1-1".to_owned(); 3], 1));
}

#[test]
fn a_hit_of_which_a_newer_version_is_held_costs_what_its_line_adds() {
    let newest = hit("a.md:1-1", "", "text");
    let older = Hit { version: VersionShown::NewerHeld, ..newest.clone() };
    let line = r#","newer":"held until its pages are read""#;
    assert_eq!(older.cost(), newest.cost() + line.len());
}
