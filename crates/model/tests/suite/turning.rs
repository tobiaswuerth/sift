use crate::published::{QWEN, with};

type Tested = Result<(), Box<dyn std::error::Error>>;

#[test]
fn rope_parameters_of_one_attention_kind_give_their_theta_to_both() -> Tested {
    let flat = QWEN.replace(
        "\"rope_theta\": 1000000.0",
        "\"rope_parameters\": {\"rope_theta\": 250000, \"rope_type\": \"default\"}",
    );
    let shape = with(&flat, &[])?.shape;
    assert_eq!((shape.theta_full, shape.theta_near), (250_000.0, 250_000.0));
    Ok(())
}

#[test]
fn a_rule_of_turning_other_than_the_default_is_refused_by_its_name() -> Tested {
    let scaled = [
        "\"rope_parameters\": {\"rope_theta\": 10000, \"rope_type\": \"yarn\"}",
        "\"rope_parameters\": {\"full_attention\": {\"rope_type\": \"yarn\"}}",
        "\"rope_parameters\": {\"sliding_attention\": {\"rope_type\": \"yarn\"}}",
        "\"rope_scaling\": {\"rope_type\": \"yarn\", \"factor\": 2}",
        "\"rope_scaling\": {\"type\": \"yarn\", \"factor\": 2}",
    ];
    for rule in scaled {
        let unfit = with(&format!("{QWEN}, {rule}"), &[]).err().ok_or("a scaled rotation was accepted")?;
        assert!(unfit.to_string().contains("turns its positions by the rule `yarn`"), "{rule}: {unfit}");
    }
    let plain = format!("{QWEN}, \"rope_scaling\": null, \"rope_parameters\": {{\"rope_type\": \"default\"}}");
    assert_eq!(with(&plain, &[])?.shape.theta_full, 1_000_000.0);
    Ok(())
}

#[test]
fn an_epsilon_of_zero_or_below_is_refused() -> Tested {
    for small in ["0", "0.0", "-1e-6"] {
        let body = QWEN.replace("\"rms_norm_eps\": 1e-6", &format!("\"rms_norm_eps\": {small}"));
        let unfit = with(&body, &[]).err().ok_or("an epsilon that divides by nothing was accepted")?;
        assert!(
            unfit.to_string().contains("has a `rms_norm_eps` that is not a number a model can use"),
            "{small}: {unfit}"
        );
    }
    Ok(())
}
