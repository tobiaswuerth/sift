use std::sync::Arc;
use std::time::Duration;

use sift_core::time::{Clock, Moment};
use sift_engine::config::Secret;
use sift_engine::door::{DOOR, Door, announce, found, vacated, withdraw, withheld};
use sift_engine::home::Home;
use sift_store::failure::Failure;
use sift_testkit::clock::Eventful;

use crate::rig::{Rig, Tested};

fn door(token: &str) -> Door {
    Door { address: "127.0.0.1:7000".to_owned(), token: Secret::new(token), mark: Some("m".to_owned()) }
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
    assert_eq!((withheld(&rig.home), rig.home.folder.exists()), (Ok(false), false));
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

#[test]
fn a_home_whose_engine_took_its_door_back_is_held_as_soon_as_that_engine_is_gone() -> Tested {
    let rig = Rig::new()?;
    let ending = rig.engine()?;
    let clock = Arc::new(Eventful::at_first_rest(Box::new(move || drop(ending))));
    let shared: Arc<dyn Clock> = Arc::<Eventful>::clone(&clock);
    let home = Home { clock: shared, ..rig.home };
    let lock = vacated(&home)?;
    assert_eq!(clock.now().since(Moment::default()), Duration::from_millis(50));
    assert_eq!(withheld(&home), Ok(true));
    drop(lock);
    Ok(())
}

#[test]
fn a_home_that_is_not_let_go_is_given_up_on_after_fifteen_seconds_and_at_once_if_a_door_is_announced() -> Tested {
    let rig = Rig::new()?;
    let _serving = rig.engine()?;
    let owned = Some(Failure::Owned(rig.home.folder.clone()));
    let begun = rig.home.clock.now();
    assert_eq!(vacated(&rig.home).err(), owned);
    assert_eq!(rig.home.clock.now().since(begun), Duration::from_secs(15));
    announce(&rig.home, &door("one"))?;
    let again = rig.home.clock.now();
    assert_eq!(vacated(&rig.home).err(), owned);
    assert_eq!(rig.home.clock.now(), again);
    Ok(())
}
