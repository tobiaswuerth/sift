use sift_testkit::kit::Kit;

use crate::field_filters::passing;

type Tested = Result<(), Box<dyn std::error::Error>>;

fn dated_notes(name: &str) -> Result<Kit, Box<dyn std::error::Error>> {
    let kit = Kit::new()?;
    for (path, [day, due]) in [("a.md", ["2024-05", "2024-05-20"]), ("b.md", ["2024-05-20T18:30", "2024-05"])] {
        kit.tree.put(path, &format!("---\n{name}: {day}\ndue: {due}\n---\nthe gull glides"));
    }
    kit.sync()?;
    assert_eq!(kit.collection.snapshot().parts().len(), 1);
    Ok(kit)
}

#[test]
fn a_date_of_a_month_hides_no_later_day_from_a_filter_whichever_document_comes_first() -> Tested {
    let kit = dated_notes("day")?;
    for (filter, found) in [
        ("day > 2024-05-10", vec!["b.md"]),
        ("due > 2024-05-10", vec!["a.md"]),
        ("day = 2024-05-20", vec!["b.md"]),
        ("due = 2024-05-20", vec!["a.md"]),
        ("day = 2024-05", vec!["a.md", "b.md"]),
        ("day > 2024-05-20T12:00", vec!["b.md"]),
        ("due < 2024-05-10", vec!["b.md"]),
    ] {
        assert_eq!(passing(&kit, filter)?, found, "{filter}");
    }
    Ok(())
}

#[test]
fn a_field_whose_name_holds_a_space_is_filtered_by_its_name_in_quotes() -> Tested {
    let kit = dated_notes("Date created")?;
    assert_eq!(passing(&kit, "\"date created\" > 2024-05-10")?, ["b.md"]);
    assert_eq!(passing(&kit, "'Date Created' and not \"date created\" = 2024-05-20")?, ["a.md"]);
    let refused = passing(&kit, "\"date changed\"").map_err(|error| error.to_string());
    let said = "no searched collection holds the field `date changed` the filter names; they hold: date created, due";
    assert_eq!(refused, Err(said.to_owned()));
    Ok(())
}
