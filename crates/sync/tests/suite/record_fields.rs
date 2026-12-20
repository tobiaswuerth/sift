use sift_core::fields::FieldValue;
use sift_sync::records::record;

type Tested = Result<(), Box<dyn std::error::Error>>;

fn named(fields: Vec<FieldValue>) -> Vec<(String, String)> {
    fields.into_iter().map(|field| (field.name, field.value)).collect()
}

fn fields(line: &str) -> Result<Vec<(String, String)>, String> {
    record(line.as_bytes(), 1).map(|record| named(record.fields)).map_err(|unread| unread.to_string())
}

fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
    list.iter().map(|(key, held)| ((*key).to_owned(), (*held).to_owned())).collect()
}

#[test]
fn strings_numbers_and_booleans_become_fields_but_the_text_field_does_not() -> Tested {
    let line = r#"{"id": "r1", "text": "the body", "year": 2021, "ratio": 1.5, "draft": true, "kind": "memo"}"#;
    let mut found = fields(line)?;
    found.sort();
    let expected = pairs(&[("draft", "true"), ("id", "r1"), ("kind", "memo"), ("ratio", "1.5"), ("year", "2021")]);
    assert_eq!(found, expected);
    Ok(())
}

#[test]
fn lists_of_scalars_give_one_field_per_item() -> Tested {
    let line = r#"{"text": "body", "tags": ["a", "b", 3, false, null, {"x": 1}, ["deep"]]}"#;
    assert_eq!(
        fields(line)?,
        pairs(&[("tags", "a"), ("tags", "b"), ("tags", "3"), ("tags", "false"), ("tags.x", "1"), ("tags", "deep")])
    );
    Ok(())
}

#[test]
fn objects_nulls_and_empty_strings_give_no_field() -> Tested {
    let line = r#"{"text": "body", "nested": {"a": 1}, "gone": null, "blank": ""}"#;
    let read = record(line.as_bytes(), 1).map_err(|unread| unread.to_string())?;
    assert_eq!(named(read.fields), pairs(&[("nested.a", "1")]));
    assert_eq!((read.dropped, read.first_dropped.as_deref()), (2, Some("gone")));
    Ok(())
}

#[test]
fn a_number_past_64_bits_keeps_its_digits() -> Tested {
    let line = r#"{"id": 123456789012345678901234567890, "text": "body", "large": 987654321098765432109876543210, "exponent": 1.234567890123456789e300}"#;
    let read = record(line.as_bytes(), 1).map_err(|unread| unread.to_string())?;
    assert_eq!(read.id, "123456789012345678901234567890");
    let mut found = named(read.fields);
    found.sort();
    let expected = pairs(&[
        ("exponent", "1.234567890123456789e+300"),
        ("id", "123456789012345678901234567890"),
        ("large", "987654321098765432109876543210"),
    ]);
    assert_eq!(found, expected);
    Ok(())
}

#[test]
fn nested_objects_become_dotted_fields_and_nested_lists_flatten() -> Tested {
    let line = r#"{"id": "n", "text": "body", "author": {"name": "Ada", "address": {"city": "Oslo"}}, "tags": [["a", "b"], "c", ["d"]], "items": [{"sku": "x", "qty": 2}, null], "empty": {}, "blank": []}"#;
    let read = record(line.as_bytes(), 1).map_err(|unread| unread.to_string())?;
    let mut found = named(read.fields);
    found.sort();
    let expected = pairs(&[
        ("author.address.city", "Oslo"),
        ("author.name", "Ada"),
        ("id", "n"),
        ("items.qty", "2"),
        ("items.sku", "x"),
        ("tags", "a"),
        ("tags", "b"),
        ("tags", "c"),
        ("tags", "d"),
    ]);
    assert_eq!(found, expected);
    assert_eq!((read.dropped, read.first_dropped.as_deref()), (3, Some("items")));
    Ok(())
}

#[test]
fn a_string_equal_to_the_text_is_not_a_field_but_a_longer_text_field_stays_one() -> Tested {
    let line = r#"{"title": "short", "note": "the longest string is the text"}"#;
    assert_eq!(fields(line)?, pairs(&[("title", "short")]));
    Ok(())
}

#[test]
fn values_over_200_bytes_and_fields_past_the_64th_are_dropped() -> Tested {
    let long = "x".repeat(201);
    let keys: String = (0..70).map(|number| [", \"k", &format!("{number:02}"), "\": \"v\""].concat()).collect();
    let line = format!(r#"{{"text": "body", "long": "{long}"{keys}}}"#);
    let found = record(line.as_bytes(), 1).map_err(|unread| unread.to_string())?;
    assert_eq!(named(found.fields.clone()).len(), 64);
    assert!(found.fields.iter().all(|field| field.name != "long"));
    assert_eq!((found.dropped, found.first_dropped.as_deref()), (7, Some("long")));
    Ok(())
}

#[test]
fn a_line_starting_with_a_byte_order_mark_is_read() -> Tested {
    let mut line = b"\xEF\xBB\xBF".to_vec();
    line.extend_from_slice(br#"{"id": "b", "text": "marked", "year": 7}"#);
    let read = record(&line, 1).map_err(|unread| unread.to_string())?;
    assert_eq!((read.id.as_str(), read.text.as_str()), ("b", "marked"));
    assert_eq!(named(read.fields), pairs(&[("id", "b"), ("year", "7")]));
    Ok(())
}
