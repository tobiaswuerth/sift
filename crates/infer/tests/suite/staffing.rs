use sift_infer::session::staffing::threads;

use crate::Tested;
use crate::session::runtime;

#[test]
fn the_runtime_gets_the_threads_that_were_named() -> Tested {
    let given = |most: usize| Ok::<_, Box<dyn std::error::Error>>(threads(&runtime()?.staffed(most)));
    assert_eq!([given(1)?, given(3)?], [1, 3]);
    Ok(())
}
