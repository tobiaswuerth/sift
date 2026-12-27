use std::io::Cursor;
use std::time::Duration;

use sift_core::page::PageTask;
use sift_infer::pages::PageServing;
use sift_infer::reading::{PagePlaces, PageStep};
use sift_infer::session::Breakdown;
use sift_proto::message::Message;
use sift_proto::page::Picture;
use sift_proto::reading::PageMessage;
use sift_proto::stream::receive;

use crate::Tested;
use crate::page_serving::{look, reader};
use crate::serve::{TOKEN, encoded, hello};

const SELDOM: Duration = Duration::from_hours(1);

#[derive(Default)]
struct Spent {
    fails_to_fill: bool,
    fills: usize,
    steps: usize,
}

impl PagePlaces for Spent {
    fn fill(&mut self, _place: usize, _task: PageTask, _picture: &Picture) -> Result<(), Breakdown> {
        self.fills = self.fills.saturating_add(1);
        if self.fails_to_fill { Err(Breakdown::Number) } else { Ok(()) }
    }

    fn step(&mut self, _at_work: &[usize]) -> Result<Vec<PageStep>, Breakdown> {
        self.steps = self.steps.saturating_add(1);
        Err(Breakdown::Number)
    }

    fn free(&mut self, _place: usize) {}
}

#[test]
fn a_reading_model_that_failed_is_asked_for_none_of_the_pages_behind_the_failed_one() -> Tested {
    let described = reader(3);
    for (fails_to_fill, steps) in [(true, 0), (false, 1)] {
        let mut decoder = Spent { fails_to_fill, ..Spent::default() };
        let said = encoded(&[hello(), look(1, 5)?, look(2, 5)?, look(3, 5)?])?;
        let mut written = Vec::new();
        let serving = PageServing { decoder: &mut decoder, described: &described, journal: None, sign_every: SELDOM };
        serving.serve(TOKEN, Cursor::new(said), &mut written)?;
        assert_eq!((decoder.fills, decoder.steps), (1, steps));
        let mut answers = Cursor::new(written.as_slice());
        assert_eq!(receive(&mut answers)?, Some(Message::Ready(described.clone())));
        let number = Message::Failed { id: 1, reason: Breakdown::Number.to_string() };
        assert_eq!(receive(&mut answers)?, Some(number));
        while let Some(answer) = receive(&mut answers)? {
            assert!(!matches!(answer, Message::Page(PageMessage::Seen { .. })), "{answer:?}");
        }
    }
    Ok(())
}
