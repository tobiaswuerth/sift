use sift_engine::call::Wait;
use sift_engine::fault::Fault;
use sift_engine::reply::Documents;
use sift_search::answer::Lines;
use sift_testkit::kit::{MFA, VPN};

use crate::rig::{Rig, Tested, read, reading, sync};

fn synced(rig: &Rig) -> Result<sift_engine::engine::Engine, Box<dyn std::error::Error>> {
    let folder = rig.folder("notes", &[("vpn.md", VPN), ("mfa.txt", MFA)])?;
    rig.add("notes", &folder)?;
    let engine = rig.engine()?;
    sync(&engine, &[], Wait::Words)?;
    Ok(engine)
}

#[test]
fn a_read_of_no_pointer_or_of_too_many_says_how_many_to_give() -> Tested {
    let rig = Rig::new()?;
    let engine = synced(&rig)?;
    let many: Vec<&str> = vec!["notes/vpn.md:1-2"; 21];
    for (pointers, given) in [(Vec::new(), 0), (many, 21)] {
        let fault = engine.call(&reading(&pointers, 1_000)).err().ok_or("a fault")?;
        assert_eq!(fault, Fault::Misasked(format!("give between 1 and 20 pointers, not {given}")));
    }
    Ok(())
}

#[test]
fn a_pointer_that_names_nothing_held_is_missed_with_the_reason_and_the_others_are_read() -> Tested {
    let rig = Rig::new()?;
    let engine = synced(&rig)?;
    let documents = read(&engine, &["notes/ghost.md:1-2", "ghost/x.md:1-2", "notes/mfa.txt:1-1"], 4_000)?;
    assert_eq!(documents.read.len(), 1);
    let missed: Vec<(&str, &str)> =
        documents.failed.iter().map(|missed| (missed.pointer.as_str(), missed.reason.as_str())).collect();
    let held = |path: &str| format!("no document `{path}` is held: take the pointer from a search hit");
    assert_eq!(
        missed,
        [("notes/ghost.md:1-2", held("notes/ghost.md").as_str()), ("ghost/x.md:1-2", held("ghost/x.md").as_str())]
    );
    Ok(())
}

#[test]
fn a_read_of_exactly_twenty_pointers_reads_them_all() -> Tested {
    let rig = Rig::new()?;
    let engine = synced(&rig)?;
    let many = vec!["notes/mfa.txt:1-1"; 20];
    let documents = read(&engine, &many, 4_000)?;
    assert_eq!(documents.read.len(), 20);
    assert_eq!(documents.failed.len(), 0);
    assert_eq!(documents.left_out.len(), 0);
    Ok(())
}

#[test]
fn once_the_size_is_used_up_the_pointers_left_come_back_as_addresses() -> Tested {
    let rig = Rig::new()?;
    let engine = synced(&rig)?;
    let documents = read(&engine, &["notes/vpn.md:1-7", "notes/mfa.txt:1-1", "notes/vpn.md:1-2"], 40)?;
    let lines = |at: &str, text: &str, rest: Option<&str>| Lines {
        at: at.to_owned(),
        text: text.to_owned(),
        rest: rest.map(str::to_owned),
        fields: Vec::new(),
    };
    let wanted = Documents {
        read: vec![
            lines("notes/vpn.md:1-2", "# VPN access\n", Some("notes/vpn.md:3-7")),
            lines("notes/mfa.txt:1-1", MFA.lines().next().unwrap_or_default(), None),
        ],
        left_out: vec!["notes/vpn.md:1-2".to_owned()],
        failed: Vec::new(),
    };
    assert_eq!(documents, wanted);
    Ok(())
}
