use crate::mail_build::{field, letter, paragraph, piece, read_outlook};
use crate::mail_items::{CLASS, DONE, DUE, JANUARY, STATE, known, told};
use crate::mail_msg::bare;
use crate::msg_build::{Fixed, SUBJECT, number, time};
use crate::office::Tested;
use sift_core::text::Kind;

const DAY_DUE: u64 = JANUARY - 84_600;
const NO_DAY_SET: u64 = 79_870_665_600;
const YES_OR_NO: u16 = 0x000B;
const OTHER_PHONES: [u16; 7] = [0x3A02, 0x3A1D, 0x3A1E, 0x3A21, 0x3A2D, 0x3A2E, 0x3A4B];

const fn done(value: u64) -> Fixed {
    Fixed { id: DONE, kind: YES_OR_NO, value }
}

fn task(entries: &[Fixed]) -> Tested<Vec<u8>> {
    bare(entries).with(known()).wide("", CLASS, "IPM.Task").build()
}

#[test]
fn a_task_gives_its_subject_the_day_it_is_due_its_state_and_whether_it_is_done() -> Tested<()> {
    let msg = bare(&[time(DUE, DAY_DUE), number(STATE, 1), done(0)]).with(known()).wide("", CLASS, "IPM.Task").wide(
        "",
        SUBJECT,
        "Paint the pier",
    );
    let lines = "Due: 2026-01-15\nState: in progress\nDone: no";
    let fields = vec![
        field("subject", "Paint the pier"),
        field("due", "2026-01-15"),
        field("state", "in progress"),
        field("done", "no"),
    ];
    let words = vec![piece(Kind::Heading(1), "Paint the pier"), paragraph(lines)];
    assert_eq!(read_outlook(msg.build()?)?, vec![letter("", fields, words)]);
    Ok(())
}

#[test]
fn every_state_of_a_task_is_named_and_one_that_is_none_is_left_out() -> Tested<()> {
    let states = ["not started", "in progress", "complete", "waiting on someone else", "deferred"];
    for (value, state) in (0_u64..).zip(states) {
        let read = read_outlook(task(&[number(STATE, value), done(1)])?)?;
        assert_eq!(read, told(&[&format!("State: {state}"), "Done: yes"]));
    }
    assert_eq!(read_outlook(task(&[number(STATE, 5)])?)?, told(&[]));
    assert_eq!(read_outlook(task(&[number(STATE, u64::from(u32::MAX))])?)?, told(&[]));
    Ok(())
}

#[test]
fn a_task_without_a_day_it_is_due_gives_none() -> Tested<()> {
    let unset = Fixed { id: DUE, kind: 0x0040, value: 0 };
    for due in [unset, time(DUE, NO_DAY_SET)] {
        assert_eq!(read_outlook(task(&[due])?)?, told(&[]));
    }
    Ok(())
}

#[test]
fn a_contact_gives_the_numbers_of_its_car_pager_radio_and_assistant_too() -> Tested<()> {
    let numbered = OTHER_PHONES
        .iter()
        .zip(1_u32..)
        .fold(bare(&[]), |msg, (id, number)| msg.wide("", *id, &format!("+41 44 555 02 0{number}")));
    let read = read_outlook(numbered.wide("", CLASS, "IPM.Contact").build()?)?;
    let expected: Vec<String> = (1..=7).map(|number| format!("Phone: +41 44 555 02 0{number}")).collect();
    assert_eq!(read, told(&expected.iter().map(String::as_str).collect::<Vec<_>>()));
    Ok(())
}
