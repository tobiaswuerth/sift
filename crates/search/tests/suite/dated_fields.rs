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

#[test]
fn a_moment_is_met_by_its_day_however_its_time_is_written() -> Tested {
    let kit = Kit::new()?;
    let moments = [
        "2024-05-20T08:00:00Z",
        "2024-05-20T00:30+02:00",
        "2024-05-20T23:30:00+02:00",
        "2024-05-20T08:00:00.123",
        "2024-05-20 08:00:00",
        "2024-05-20 08:00:00 +0200",
    ];
    let paths: Vec<String> = (0..moments.len()).map(|number| format!("{number}.md")).collect();
    for (path, moment) in paths.iter().zip(moments) {
        kit.tree.put(path, &format!("---\nday: {moment}\n---\nthe gull glides"));
    }
    kit.tree.put("other.md", "---\nday: 2025-01-02 08:00:00\n---\nthe gull glides");
    kit.sync()?;
    for filter in ["day = 2024-05-20", "day < 2025", "day >= 2024 and day < 2024-05-21", "day != 2025-01-02"] {
        assert_eq!(passing(&kit, filter)?, paths, "{filter}");
    }
    assert_eq!(passing(&kit, "day > 2024-05-20T09:00")?, ["2.md", "other.md"]);
    Ok(())
}
