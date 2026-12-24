use std::cell::RefCell;
use std::io::{self, ErrorKind};

const WITHOUT_A_WINDOW: u32 = 0x0800_0000;
const IN_A_GROUP_OF_ITS_OWN: u32 = 0x0200;
const OUT_OF_THE_JOB: u32 = 0x0100_0000;
const APART: u32 = WITHOUT_A_WINDOW | IN_A_GROUP_OF_ITS_OWN;

fn assert_tried(outcomes: &[Result<(), ErrorKind>], flags: &[u32]) {
    let tried = RefCell::new(Vec::new());
    let ended = sift_start::attempts(|asked| {
        let place = tried.borrow().len();
        tried.borrow_mut().push(asked);
        outcomes.get(place).copied().unwrap_or(Ok(())).map_err(io::Error::from)
    });
    let wanted = outcomes.last().copied().unwrap_or(Ok(()));
    assert_eq!((tried.into_inner().as_slice(), ended.map_err(|error| error.kind())), (flags, wanted));
}

#[test]
fn a_program_is_started_out_of_its_starters_job_and_only_a_refusal_of_that_is_tried_again_without_it() {
    let refused = Err(ErrorKind::PermissionDenied);
    assert_tried(&[Ok(())], &[APART | OUT_OF_THE_JOB]);
    assert_tried(&[refused, Ok(())], &[APART | OUT_OF_THE_JOB, APART]);
    assert_tried(&[refused, refused], &[APART | OUT_OF_THE_JOB, APART]);
    assert_tried(&[Err(ErrorKind::NotFound)], &[APART | OUT_OF_THE_JOB]);
}
