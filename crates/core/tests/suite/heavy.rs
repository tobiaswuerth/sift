use sift_core::query::parsed;

type Outcome = Result<(), Box<dyn std::error::Error>>;

#[test]
fn a_query_of_a_megabyte_is_read_once() -> Outcome {
    let others: Vec<String> = (0..100).map(|number| format!("word{number}")).collect();
    let text = format!("{}{}", "gull ".repeat(200_000), others.join(" "));
    let query = parsed(&text)?;
    assert_eq!((query.cut, query.wanted.len(), query.wanted.first().map(String::as_str)), (true, 64, Some("gull")));
    Ok(())
}
