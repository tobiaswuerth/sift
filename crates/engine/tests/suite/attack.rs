use sift_engine::config::{Origin, Remote, Secret};
use sift_engine::reply::{Documents, Missed, Reply};
use sift_search::answer::Lines;

use crate::fakes::Scripted;
use crate::rig::{Rig, Tested, read};

fn lines(at: &str, text: &str, rest: Option<&str>) -> Lines {
    Lines { at: at.to_owned(), text: text.to_owned(), rest: rest.map(str::to_owned), fields: Vec::new() }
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
    let boundary = lines("shared/doc.md:1-2", "a\nb", None);
    assert_eq!(remote_read(boundary, 3)?, wanted);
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
fn a_remote_read_of_one_long_line_or_within_the_size_is_taken() -> Tested {
    let one = lines("shared/doc.md:1-1", "one very long single line", None);
    let mapped = lines("team/doc.md:1-1", "one very long single line", None);
    let wanted = Documents { read: vec![mapped], ..Documents::default() };
    assert_eq!(remote_read(one, 1)?, wanted);
    let two = lines("shared/doc.md:1-2", "one\ntwo", None);
    let mapped_two = lines("team/doc.md:1-2", "one\ntwo", None);
    let wanted_two = Documents { read: vec![mapped_two], ..Documents::default() };
    assert_eq!(remote_read(two, 100)?, wanted_two);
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
