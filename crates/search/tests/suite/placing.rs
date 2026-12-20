use sift_search::answer::{Answer, Form, Hit};

fn hit(at: &str, under: &str, text: &str) -> Hit {
    Hit {
        at: at.to_owned(),
        under: under.to_owned(),
        text: text.to_owned(),
        copies: Vec::new(),
        phrasings: vec![0],
        fields: Vec::new(),
        marked: false,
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
