use sift_core::fields::{FieldValue, counted};

#[test]
fn a_count_is_the_first_field_of_its_name_and_nothing_where_that_is_no_whole_number() {
    let field = |name: &str, value: &str| FieldValue { name: name.to_owned(), value: value.to_owned() };
    let fields = [field("pages", " 12 "), field("pages", "9"), field("words", "some"), field("less", "-1")];
    assert_eq!(counted(&fields, "pages"), 12);
    for name in ["words", "less", "absent", "Pages", ""] {
        assert_eq!(counted(&fields, name), 0, "{name}");
    }
    let largest = [field("pages", "18446744073709551615"), field("words", "18446744073709551616")];
    assert_eq!((counted(&largest, "pages"), counted(&largest, "words")), (u64::MAX, 0));
}
