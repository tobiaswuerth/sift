use sift_infer::session::Breakdown;

#[test]
fn a_call_of_too_many_rows_says_how_many_the_model_takes() {
    let said = Breakdown::Crowd { rows: 9, most: 8 }.to_string();
    assert_eq!(said, "9 rows in one call, where this model takes 8: send fewer at once");
}
