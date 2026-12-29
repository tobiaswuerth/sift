use std::sync::Arc;

use sift_core::fields::FieldValue;
use sift_engine::call::{Call, Reading};
use sift_engine::config::{Origin, Remote, Secret};
use sift_engine::reply::{Documents, Missed, Reply};
use sift_search::answer::{Lines, VersionShown};

use crate::fakes::Scripted;
use crate::remote::{reading_reply, teamed};
use crate::rig::{Rig, Tested, read, reading};

fn lines(at: &str, text: &str, rest: Option<&str>) -> Lines {
    Lines {
        at: at.to_owned(),
        text: text.to_owned(),
        rest: rest.map(str::to_owned),
        note: None,
        fields: Vec::new(),
        version: VersionShown::Newest,
    }
}

fn remote_read(answered: Lines, size: usize) -> Result<Documents, Box<dyn std::error::Error>> {
    let rig = Rig::new()?;
    rig.configure(|config| {
        let remote = Remote {
            address: "127.0.0.1:9".to_owned(),
            token: Secret::new("peer"),
            collection: "shared".to_owned(),
            certificate: None,
        };
        config.collections.insert("team".to_owned(), Origin::Remote(remote));
    })?;
    let far = Scripted::new(move |_, _| {
        Ok(Reply::Documents(Documents { read: vec![answered.clone()], ..Documents::default() }))
    });
    let engine = rig.engine_with(far)?;
    read(&engine, &["team/doc.md"], size)
}

#[test]
fn a_remote_read_that_ignores_the_size_is_missed_rather_than_taken() -> Tested {
    let answered = lines("shared/doc.md:1-20", &"line\n".repeat(20), None);
    let wanted = Documents {
        failed: vec![Missed {
            pointer: "team/doc.md".to_owned(),
            reason: "the remote engine answered more than it was asked".to_owned(),
        }],
        ..Documents::default()
    };
    assert_eq!(remote_read(answered, 10)?, wanted);
    let one = lines("shared/doc.md:1-1", "one very long single line", None);
    assert_eq!(remote_read(one, 24)?, wanted);
    Ok(())
}

#[test]
fn a_read_with_no_room_lists_its_pointers_as_left_out() -> Tested {
    let rig = Rig::new()?;
    let folder = rig.folder("notes", &[("vpn.md", "amber cedar")])?;
    rig.add("notes", &folder)?;
    let engine = rig.engine()?;
    let documents = read(&engine, &["notes/vpn.md:1-1"], 0)?;
    let wanted = Documents { left_out: vec!["notes/vpn.md:1-1".to_owned()], ..Documents::default() };
    assert_eq!(documents, wanted);
    Ok(())
}

#[test]
fn a_remote_read_within_the_size_is_taken_with_what_it_says_of_a_cut_line() -> Tested {
    let measured = "line 1 is cut at the size: the line holds 900 bytes";
    let outlined = "line 1 is cut at the size: its entries in the outline hold 900 bytes";
    let unmeasured = "a line is cut at the size";
    for (said, told) in [
        (measured.to_owned(), measured),
        (outlined.to_owned(), outlined),
        (format!("{outlined}; ask someone else"), unmeasured),
        (format!("{measured}; ask someone else"), unmeasured),
        ("line one is cut at the size: the line holds 900 bytes".to_owned(), unmeasured),
        ("line 1 is cut at the size: the line holds  bytes".to_owned(), unmeasured),
        (format!("line 1 is cut at the size: the line holds {} bytes", "9".repeat(21)), unmeasured),
        (format!("another note: {}", "x".repeat(50_000)), unmeasured),
    ] {
        let cut = Lines { note: Some(said), ..lines("shared/doc.md:1-1", "one long", None) };
        let mapped = Lines { note: Some(told.to_owned()), ..lines("team/doc.md:1-1", "one long", None) };
        let wanted = Documents { read: vec![mapped], ..Documents::default() };
        assert_eq!(remote_read(cut, 8)?, wanted);
    }
    let two = lines("shared/doc.md:1-2", "one\ntwo", None);
    let mapped_two = lines("team/doc.md:1-2", "one\ntwo", None);
    let wanted_two = Documents { read: vec![mapped_two], ..Documents::default() };
    assert_eq!(remote_read(two, 7)?, wanted_two);
    Ok(())
}

#[test]
fn a_remote_read_whose_rest_lies_outside_the_remote_collection_is_missed() -> Tested {
    let answered = lines("shared/doc.md:1-2", "one\ntwo", Some("other/doc.md:3-4"));
    let wanted = Documents {
        failed: vec![Missed {
            pointer: "team/doc.md".to_owned(),
            reason: "the remote engine answered another call than the one asked".to_owned(),
        }],
        ..Documents::default()
    };
    assert_eq!(remote_read(answered, 100)?, wanted);
    Ok(())
}

#[test]
fn the_fields_of_a_remote_read_are_those_asked_for_within_the_bounds_of_a_documents_fields() -> Tested {
    let named = |name: &str, value: &str| FieldValue { name: name.to_owned(), value: value.to_owned() };
    let mut fields = vec![named("other", "x"), named("year", &"9".repeat(201)), named("year", &"9".repeat(200))];
    fields.extend((0..80).map(|number| named("Year", &number.to_string())));
    let answered = Lines { fields, ..lines("shared/doc.md:1-1", "one", None) };
    let far = reading_reply(Documents { read: vec![answered], ..Documents::default() });
    let (_rig, engine) = teamed(far)?;
    let Call::Read(plain) = reading(&["team/doc.md"], 4_000) else { return Err("a read".into()) };
    let call = Call::Read(Reading { fields: vec!["year".to_owned()], ..plain });
    let Reply::Documents(found) = engine.call(&call)? else { return Err("documents".into()) };
    let kept = &found.read.first().ok_or("a document")?.fields;
    assert_eq!((kept.len(), kept.first().map(|field| field.value.len())), (64, Some(200)));
    Ok(())
}

#[test]
fn an_address_of_a_remote_read_that_no_file_can_have_is_missed() -> Tested {
    let long = format!("shared/{}", "x".repeat(200_000));
    for answered in [lines(&long, "one", None), lines("shared/doc.md:1-1", "one", Some(&long))] {
        let found = remote_read(answered, 100)?;
        let reasons: Vec<&str> = found.failed.iter().map(|missed| missed.reason.as_str()).collect();
        assert_eq!(reasons, ["the remote engine answered more than it was asked"]);
    }
    Ok(())
}

#[test]
fn a_remote_is_asked_for_less_where_its_addresses_are_longer_here() -> Tested {
    let rig = Rig::new()?;
    rig.configure(|config| {
        let remote = Remote {
            address: "127.0.0.1:9".to_owned(),
            token: Secret::new("peer"),
            collection: "shared".to_owned(),
            certificate: None,
        };
        config.collections.insert("longer-name".to_owned(), Origin::Remote(remote));
    })?;
    let far = reading_reply(Documents::default());
    let engine = rig.engine_with(Arc::<Scripted>::clone(&far))?;
    read(&engine, &["longer-name/doc.md"], 100)?;
    read(&engine, &["longer-name/doc.md"], 5)?;
    let sizes: Vec<usize> = far
        .seen()
        .iter()
        .filter_map(|asked| if let Call::Read(reading) = &asked.call { Some(reading.size) } else { None })
        .collect();
    assert_eq!(sizes, [90, 1]);
    Ok(())
}
