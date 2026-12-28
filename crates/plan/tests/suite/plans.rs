use sift_plan::reckoning::{Directive, due, reckoned};
use sift_plan::shifts::replanned;
use sift_plan::situation::Standings;

use crate::{DESCRIBING, PAGE, RANKING, READING, Sketch, TEXT, card, on, tenths};

fn one_large_card() -> Sketch {
    let large = card(0);
    Sketch::new()
        .device(large, tenths(216))
        .footing(on(TEXT, large), 32, [5.4, 377_695.0, 4.0])
        .footing(on(PAGE, large), 8, [3.8, 20.0, 5.0])
        .footing(on(READING, large), 16, [10.1, 13_000.0, 8.0])
        .footing(on(DESCRIBING, large), 2, [11.1, 1_500.0, 10.0])
        .backlog(TEXT, 10_000_000, 40_000.0)
        .backlog(PAGE, 500, 100.0)
        .backlog(READING, 150_000, 1_300.0)
        .backlog(DESCRIBING, 20_000, 100.0)
}

#[test]
fn on_one_large_card_text_page_and_reading_stand_together_and_describing_takes_its_turn() {
    let sketch = one_large_card();
    let planned = replanned(&sketch.situation, &Standings::default(), 0.0);
    let large = card(0);
    assert_eq!(
        due(&sketch.situation, &planned.standings),
        [
            Directive::Load { hosting: on(TEXT, large), size: 32 },
            Directive::Load { hosting: on(READING, large), size: 16 },
            Directive::Load { hosting: on(PAGE, large), size: 8 },
        ]
    );
    let told = reckoned(&sketch.situation, &planned.standings);
    assert_eq!((told.unplaced, told.stranded, (told.end * 100.0).round()), (0, 0.0, 8035.0));
}

#[test]
fn two_unequal_cards_share_text_and_page_work_and_end_in_about_half_the_time_of_one() {
    let (large, small) = (card(0), card(1));
    let sketch = one_large_card()
        .device(small, tenths(72))
        .footing(on(TEXT, small), 8, [2.7, 300_000.0, 4.0])
        .footing(on(TEXT, small), 32, [5.4, 377_695.0, 4.0])
        .footing(on(PAGE, small), 8, [3.8, 20.0, 5.0])
        .footing(on(READING, small), 16, [10.1, 13_000.0, 8.0])
        .footing(on(DESCRIBING, small), 2, [11.1, 1_500.0, 10.0]);
    let planned = replanned(&sketch.situation, &Standings::default(), 0.0);
    let loads = due(&sketch.situation, &planned.standings);
    assert_eq!(
        loads,
        [
            Directive::Load { hosting: on(TEXT, large), size: 32 },
            Directive::Load { hosting: on(TEXT, small), size: 8 },
            Directive::Load { hosting: on(READING, large), size: 16 },
            Directive::Load { hosting: on(PAGE, large), size: 8 },
            Directive::Load { hosting: on(PAGE, small), size: 8 },
        ]
    );
    let told = reckoned(&sketch.situation, &planned.standings);
    assert_eq!((planned.shifts.len(), (told.end * 100.0).round()), (6, 4369.0));
}

#[test]
fn a_search_on_a_small_card_gets_its_models_there_beside_a_smaller_bulk_model() {
    let small = card(0);
    let sketch = Sketch::new()
        .device(small, tenths(72))
        .footing(on(TEXT, small), 8, [2.7, 300_000.0, 4.0])
        .footing(on(TEXT, small), 32, [5.4, 377_695.0, 4.0])
        .footing(on(RANKING, small), 20, [2.0, 50_000.0, 3.0])
        .backlog(TEXT, 10_000_000, 40_000.0)
        .sought(RANKING)
        .sought(TEXT);
    let planned = replanned(&sketch.situation, &Standings::default(), 0.0);
    assert_eq!(
        due(&sketch.situation, &planned.standings),
        [
            Directive::Load { hosting: on(TEXT, small), size: 8 },
            Directive::Load { hosting: on(RANKING, small), size: 20 },
        ]
    );
}
