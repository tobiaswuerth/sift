use sift_engine::config::Secret;
use sift_engine::door::{DOOR, Door, announce, found, withdraw, withheld};
use sift_engine::home::Home;

use crate::rig::{Rig, Tested};

fn door(token: &str) -> Door {
    Door { address: "127.0.0.1:7000".to_owned(), token: Secret::new(token) }
}

#[test]
fn an_announced_door_is_found_and_withdrawn() -> Tested {
    let rig = Rig::new()?;
    assert_eq!(found(&rig.home), None);
    announce(&rig.home, &door("one"))?;
    assert_eq!(found(&rig.home), Some(door("one")));
    withdraw(&rig.home, &door("one"))?;
    assert_eq!(found(&rig.home), None);
    assert_eq!(rig.home.get(DOOR)?, None);
    Ok(())
}

#[test]
fn a_door_of_another_engine_is_not_withdrawn() -> Tested {
    let rig = Rig::new()?;
    announce(&rig.home, &door("theirs"))?;
    withdraw(&rig.home, &door("mine"))?;
    assert_eq!(found(&rig.home), Some(door("theirs")));
    Ok(())
}

#[test]
fn a_door_file_that_is_no_door_is_not_found() -> Tested {
    let rig = Rig::new()?;
    for written in ["", "not json", "{}", r#"{"address": "a"}"#, r#"{"address": "a", "token": "t", "more": 1}"#] {
        rig.home.put(DOOR, written.as_bytes())?;
        assert_eq!(found(&rig.home), None, "{written}");
    }
    Ok(())
}

#[test]
fn a_home_is_withheld_while_an_engine_lives_and_free_once_it_is_gone() -> Tested {
    let rig = Rig::new()?;
    let engine = rig.engine()?;
    assert_eq!(withheld(&rig.home), Ok(true));
    drop(engine);
    assert_eq!(withheld(&rig.home), Ok(false));
    let file = rig.dir.path().join("a-file");
    std::fs::write(&file, b"x")?;
    let told = withheld(&Home { folder: file, ..rig.home }).err().ok_or("a fault")?.to_string();
    assert!(told.contains("a-file"), "{told}");
    Ok(())
}
