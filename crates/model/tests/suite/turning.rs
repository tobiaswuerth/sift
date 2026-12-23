use sift_model::unfit::Unfit;

use crate::published::{MODERN, QWEN, with};

fn refused(body: &str) -> Option<Unfit> {
    with(body, &[]).err()
}

#[test]
fn a_rule_of_turning_other_than_the_default_is_refused_by_its_name() {
    let scaled = [
        "\"rope_parameters\": {\"rope_theta\": 10000, \"rope_type\": \"yarn\"}",
        "\"rope_parameters\": {\"full_attention\": {\"rope_type\": \"yarn\"}}",
        "\"rope_parameters\": {\"sliding_attention\": {\"rope_type\": \"yarn\"}}",
        "\"rope_scaling\": {\"rope_type\": \"yarn\", \"factor\": 2}",
        "\"rope_scaling\": {\"type\": \"yarn\", \"factor\": 2}",
    ];
    let said = "turns its positions by the rule `yarn`, which sift cannot write: only `default`";
    for rule in scaled {
        for body in [QWEN, MODERN] {
            assert_eq!(refused(&format!("{body}, {rule}")), Some(Unfit::Config(said.to_owned())), "{rule}");
        }
    }
    let plain = format!("{QWEN}, \"rope_scaling\": null, \"rope_parameters\": {{\"rope_type\": \"default\"}}");
    assert_eq!(refused(&plain), None);
}

#[test]
fn an_epsilon_that_is_no_usable_number_is_refused_by_its_key() {
    for value in ["0", "0.0", "-1e-6", "1e300", "\"tiny\"", "null", "[]"] {
        for (body, key) in [(QWEN, "rms_norm_eps"), (MODERN, "norm_eps")] {
            let what = format!("has a `{key}` that is not a number a model can use");
            assert_eq!(refused(&format!("{body}, \"{key}\": {value}")), Some(Unfit::Config(what)), "{value}");
        }
    }
}

#[test]
fn a_turning_number_that_is_no_number_is_lacking() {
    let named = format!("{QWEN}, \"rope_theta\": \"10000\"");
    assert_eq!(refused(&named), Some(Unfit::Config(String::from("lacks `rope_theta`"))));
}
