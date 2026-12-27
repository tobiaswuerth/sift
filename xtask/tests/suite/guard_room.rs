use std::fs;

use serde_json::json;
use xtask::blames::MOST_FAULTS;

use crate::Tested;
use crate::guard_after::{Called, Repository};

#[test]
fn as_many_new_faults_as_the_record_holds_are_all_kept_and_none_is_only_counted() -> Tested {
    let own = Repository::new()?;
    let faults = |lead: &str, numbers: std::ops::Range<usize>| {
        numbers.map(|number| format!("{lead} fault {number}\n")).collect::<Vec<_>>().concat()
    };
    let record = format!("told an old fault\n{}", faults("new", 0..MOST_FAULTS));
    own.put(".git/sift-guard/faults", &record)?;
    own.asked(&Called { agent: None, id: "", event: "PostToolUse" }, "Read", &json!({}));
    let kept = fs::read_to_string(own.path(".git/sift-guard/faults"))?;
    assert_eq!(kept, format!("{}{}", faults("told", 0..8), faults("new", 8..MOST_FAULTS)));
    Ok(())
}
