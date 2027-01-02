use sift_infer::session::Breakdown;
use sift_infer::session::plugged::{MadeOnce, Plugged};

use crate::Tested;

#[test]
fn what_was_plugged_once_is_not_plugged_again_also_through_a_copy_of_the_runtime() -> Tested {
    let plugged = Plugged::default();
    let copy = plugged.clone();
    let mut times = 0_u32;
    for runtime in [&plugged, &copy, &plugged] {
        runtime.once(|| {
            times = times.saturating_add(1);
            Ok(())
        })?;
    }
    assert_eq!(times, 1);
    Ok(())
}

#[test]
fn a_plugging_that_failed_is_told_and_tried_again_at_the_next_session() -> Tested {
    let plugged = Plugged::default();
    assert!(matches!(plugged.once(|| Err(Breakdown::Empty)), Err(Breakdown::Empty)));
    let mut times = 0_u32;
    plugged.once(|| {
        times = times.saturating_add(1);
        Ok(())
    })?;
    assert_eq!(times, 1);
    Ok(())
}

#[test]
fn what_was_made_once_is_given_back_at_every_later_asking() -> Tested {
    let made = MadeOnce::<u32>::default();
    let mut next = 6_u32;
    let mut asked = || {
        made.once(|| {
            next = next.saturating_add(1);
            Ok(next)
        })
    };
    assert_eq!([asked()?, asked()?, asked()?], [7, 7, 7]);
    Ok(())
}
