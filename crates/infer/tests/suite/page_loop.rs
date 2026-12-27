use sift_core::looping::unlooped;
use sift_core::page::{PageEnd, PageTask};
use sift_infer::reading::{PageLoop, PagesUnread};
use sift_infer::session::Breakdown;
use sift_proto::reading::{MOST_PAGE_TEXT, PageAtWork, PageMessage, PageText};
use sift_testkit::seeded::Seeded;

use crate::Tested;
use crate::scripted::{BOUND, LOOPING, Scripted, UNFILLED, WORDY, alone, page, piece};

struct Read {
    answers: Vec<PageMessage>,
    decoder: Scripted,
}

fn finished(desk: &mut PageLoop, decoder: &mut Scripted) -> Result<Vec<PageMessage>, String> {
    let mut answers = Vec::new();
    while !desk.idle() {
        answers.extend(desk.turn(decoder).map_err(|unread| unread.error.to_string())?);
    }
    Ok(answers)
}

fn read(lengths: &[u32], places: usize) -> Result<Read, Box<dyn std::error::Error>> {
    let (mut desk, mut decoder) = (PageLoop::new(places, BOUND), Scripted::of(places));
    let mut answers = Vec::new();
    let mut coming = (0_u64..).zip(lengths.iter().copied()).peekable();
    while coming.peek().is_some() || !desk.idle() {
        while let Some((id, length)) = coming.peek().copied() {
            if !desk.take(id, PageTask::Page, page(length)?) {
                break;
            }
            coming.next();
        }
        answers.extend(desk.turn(&mut decoder).map_err(|unread| unread.error.to_string())?);
    }
    Ok(Read { answers, decoder })
}

fn seen(id: u64, text: &str, end: PageEnd) -> PageMessage {
    PageMessage::Seen { id, seen: PageText { text: text.to_owned(), end } }
}

fn text_of(answers: &[PageMessage], asked: u64) -> Option<PageText> {
    answers.iter().find_map(|answer| {
        if let PageMessage::Seen { id, seen } = answer { (*id == asked).then(|| seen.clone()) } else { None }
    })
}

#[test]
fn a_short_page_is_answered_while_a_long_one_is_read_and_its_place_is_free_at_once() -> Tested {
    let Read { answers, decoder } = read(&[30, 2, 3], 2)?;
    let expected =
        [seen(1, &alone(2), PageEnd::Whole), seen(2, &alone(3), PageEnd::Whole), seen(0, &alone(30), PageEnd::Whole)];
    assert_eq!(answers, expected);
    assert_eq!(decoder.freed, [1, 1, 0]);
    Ok(())
}

#[test]
fn at_most_one_new_picture_is_taken_in_between_two_steps() -> Tested {
    let Read { answers, decoder } = read(&[5, 5, 5, 5, 5, 5], 4)?;
    assert_eq!((answers.len(), decoder.most_filled_between_steps), (6, 1));
    Ok(())
}

#[test]
fn a_page_ends_at_the_bound_of_tokens_and_one_that_repeats_itself_where_the_loop_began() -> Tested {
    let Read { answers, .. } = read(&[BOUND.saturating_add(50), LOOPING], 2)?;
    let cut = PageText { text: alone(BOUND.saturating_add(50)), end: PageEnd::AtBound };
    assert_eq!(text_of(&answers, 0), Some(cut));
    let mut written = String::new();
    let kept = loop {
        written.push_str(&piece(LOOPING, 0));
        if let Some(kept) = unlooped(&written) {
            break kept.to_owned();
        }
    };
    assert_eq!(text_of(&answers, 1), Some(PageText { text: kept, end: PageEnd::InLoop }));
    Ok(())
}

#[test]
fn a_page_that_grows_beyond_the_bound_of_text_is_cut_at_that_bound() -> Tested {
    let Read { answers, .. } = read(&[WORDY], 1)?;
    let whole: String = (0..10).map(|step| piece(WORDY, step)).collect();
    let kept = whole.get(..usize::try_from(MOST_PAGE_TEXT)?).map(str::to_owned);
    assert_eq!(text_of(&answers, 0).map(|seen| (seen.text, seen.end)), kept.map(|text| (text, PageEnd::AtBound)));
    Ok(())
}

#[test]
fn a_worker_holds_no_more_pages_than_it_has_places_and_one_taken_back_is_not_answered() -> Tested {
    let (mut desk, mut decoder) = (PageLoop::new(1, BOUND), Scripted::of(1));
    assert!(desk.take(7, PageTask::Page, page(50)?));
    assert!(!desk.take(8, PageTask::Figure, page(2)?));
    assert_eq!(desk.turn(&mut decoder).map_err(|unread| unread.error.to_string())?, []);
    assert_eq!(desk.at_work(), [PageAtWork { id: 7, tokens: 1 }]);
    assert!(desk.take_back(7, &mut decoder));
    assert!(desk.take(8, PageTask::Figure, page(2)?));
    assert!(!desk.take_back(9, &mut decoder));
    assert!(!desk.take_back(7, &mut decoder));
    let answers = finished(&mut desk, &mut decoder)?;
    assert_eq!((answers, decoder.freed), (vec![seen(8, &alone(2), PageEnd::Whole)], vec![0, 0]));
    Ok(())
}

#[test]
fn a_page_taken_back_while_it_waits_is_never_shown_to_the_reader() -> Tested {
    let (mut desk, mut decoder) = (PageLoop::new(2, BOUND), Scripted::of(2));
    assert!(desk.take(1, PageTask::Page, page(4)?));
    assert!(desk.take(2, PageTask::Page, page(4)?));
    assert!(desk.take_back(2, &mut decoder));
    let answers = finished(&mut desk, &mut decoder)?;
    assert_eq!((answers, decoder.most_filled_between_steps), (vec![seen(1, &alone(4), PageEnd::Whole)], 1));
    assert_eq!(decoder.freed, [0]);
    Ok(())
}

#[test]
fn a_picture_that_cannot_be_taken_in_is_unread_alone_and_the_others_are_read() -> Tested {
    let (mut desk, mut decoder) = (PageLoop::new(2, BOUND), Scripted::of(2));
    assert!(desk.take(1, PageTask::Page, page(UNFILLED)?));
    assert!(desk.take(2, PageTask::Page, page(3)?));
    let unread = desk.turn(&mut decoder).map_err(|PagesUnread { ids, error }| (ids, error.to_string()));
    assert_eq!(unread, Err((vec![1], Breakdown::Long { tokens: 777, most: 400 }.to_string())));
    let answers = finished(&mut desk, &mut decoder)?;
    assert_eq!(answers, [seen(2, &alone(3), PageEnd::Whole)]);
    Ok(())
}

#[test]
fn a_step_that_fails_or_answers_for_too_few_pages_leaves_every_page_at_work_unread() -> Tested {
    let uneven = Breakdown::Shape("the reader wrote for 1 pages where 2 are at work".to_owned());
    let broken = Scripted::of(2).breaking(2);
    let short = Scripted::of(2).short(2);
    for (mut decoder, fault) in [(broken, Breakdown::Number), (short, uneven)] {
        let mut desk = PageLoop::new(2, BOUND);
        assert!(desk.take(1, PageTask::Page, page(9)?));
        assert!(desk.take(2, PageTask::Page, page(9)?));
        assert_eq!(desk.turn(&mut decoder).map_err(|unread| unread.error.to_string())?, []);
        assert_eq!(desk.turn(&mut decoder).map_err(|unread| unread.error.to_string())?, []);
        let unread = desk.turn(&mut decoder).map_err(|PagesUnread { ids, error }| (ids, error.to_string()));
        assert_eq!(unread, Err((vec![1, 2], fault.to_string())));
        assert_eq!((desk.idle(), decoder.held(), &decoder.freed), (true, 0, &vec![0, 1]));
    }
    Ok(())
}

#[test]
fn a_step_that_fails_leaves_the_pages_that_wait_unread_too_and_a_refused_page_leaves_them_waiting() -> Tested {
    let (mut desk, mut broken) = (PageLoop::new(3, BOUND), Scripted::of(3).breaking(0));
    for id in 1..=3 {
        assert!(desk.take(id, PageTask::Page, page(9)?));
    }
    let unread = desk.turn(&mut broken).map_err(|PagesUnread { ids, error }| (ids, error.to_string()));
    assert_eq!(unread, Err((vec![1, 2, 3], Breakdown::Number.to_string())));
    assert_eq!((desk.idle(), broken.held()), (true, 0));
    let (mut patient, mut decoder) = (PageLoop::new(3, BOUND), Scripted::of(3));
    for (id, length) in [(1, UNFILLED), (2, 1), (3, 2)] {
        assert!(patient.take(id, PageTask::Page, page(length)?));
    }
    assert_eq!(patient.turn(&mut decoder).map_err(|refused| refused.ids), Err(vec![1]));
    let answers = finished(&mut patient, &mut decoder)?;
    assert_eq!(answers, [seen(2, &alone(1), PageEnd::Whole), seen(3, &alone(2), PageEnd::Whole)]);
    Ok(())
}

#[test]
fn any_mix_of_page_lengths_gives_each_page_the_text_it_would_have_alone() -> Tested {
    let mut seeded = Seeded::new(22_209);
    for _ in 0..40 {
        let places = usize::try_from(seeded.below(6))?.saturating_add(1);
        let lengths: Vec<u32> =
            (0..seeded.below(14)).map(|_| u32::try_from(seeded.below(59)).unwrap_or(0).saturating_add(1)).collect();
        let Read { answers, .. } = read(&lengths, places)?;
        let mut texts: Vec<(u64, String)> = Vec::new();
        for answer in answers {
            if let PageMessage::Seen { id, seen } = answer {
                texts.push((id, seen.text));
            }
        }
        texts.sort();
        let expected: Vec<(u64, String)> = (0_u64..).zip(&lengths).map(|(id, length)| (id, alone(*length))).collect();
        assert_eq!(texts, expected, "{places} places, {lengths:?}");
    }
    Ok(())
}
