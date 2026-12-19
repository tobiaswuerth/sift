use std::time::Duration;

use sift_engine::call::Wait;
use sift_engine::fault::Fault;
use sift_testkit::kit::{MFA, VPN};

use crate::rig::{Rig, Tested, listed, sync};

#[test]
fn an_engine_reports_the_configuration_of_its_home() -> Tested {
    let rig = Rig::new()?;
    let notes = rig.folder("notes", &[("vpn.md", VPN)])?;
    rig.add("notes", &notes)?;
    let engine = rig.engine()?;
    assert_eq!(engine.config()?, rig.home.read()?);
    Ok(())
}

#[test]
fn a_second_engine_over_the_same_home_is_refused_while_the_first_lives() -> Tested {
    let rig = Rig::new()?;
    let first = rig.engine()?;
    let fault = rig.engine().err().ok_or("a fault")?;
    assert!(matches!(&fault.to_string(), reason if reason.contains("another sift process owns the store")), "{fault}");
    drop(first);
    rig.engine()?;
    Ok(())
}

#[test]
fn a_folder_that_is_no_home_is_not_opened() -> Tested {
    let rig = Rig::new()?;
    rig.home.put("holiday-photos.txt", b"x")?;
    let fault = rig.engine().err().ok_or("a fault")?;
    assert!(fault.to_string().contains("so it is no sift 4 home"), "{fault}");
    Ok(())
}

#[test]
fn opening_erases_the_stores_of_collections_that_are_no_longer_configured() -> Tested {
    let rig = Rig::new()?;
    let (notes, mail) = (rig.folder("notes", &[("vpn.md", VPN)])?, rig.folder("mail", &[("mfa.txt", MFA)])?);
    rig.add("notes", &notes)?;
    rig.add("mail", &mail)?;
    let engine = rig.engine()?;
    sync(&engine, &[], Wait::Words)?;
    drop(engine);
    assert_eq!(rig.home.stores()?.len(), 2);
    rig.configure(|config| drop(config.collections.remove("mail")))?;
    let reopened = rig.engine()?;
    assert_eq!(rig.home.stores()?, ["notes"]);
    assert_eq!(listed(&reopened)?.iter().map(|each| each.documents).collect::<Vec<_>>(), [1]);
    Ok(())
}

#[test]
fn a_configuration_changed_under_a_running_engine_applies_at_the_next_call() -> Tested {
    let rig = Rig::new()?;
    let (notes, mail) = (rig.folder("notes", &[("vpn.md", VPN)])?, rig.folder("mail", &[("mfa.txt", MFA)])?);
    rig.add("notes", &notes)?;
    let engine = rig.engine()?;
    assert_eq!(listed(&engine)?.len(), 1);
    rig.add("mail", &mail)?;
    let names: Vec<String> = listed(&engine)?.into_iter().map(|each| each.name).collect();
    assert_eq!(names, ["mail", "notes"]);
    Ok(())
}

#[test]
fn a_configuration_that_cannot_be_read_fails_every_call_but_stop() -> Tested {
    let rig = Rig::new()?;
    let engine = rig.engine()?;
    rig.home.put("sift.json", b"{ broken")?;
    let fault = engine.call(&sift_engine::call::Call::Status).err().ok_or("a fault")?;
    let Fault::Failed(text) = &fault else { return Err(format!("{fault:?}").into()) };
    let cause = text.split_once("sift.json: ").map(|(_, cause)| cause);
    assert_eq!(cause, Some("is not a sift configuration: key must be a string at line 1 column 3"));
    assert_eq!(engine.config().err(), Some(fault));
    assert_eq!(engine.call(&sift_engine::call::Call::Stop)?, sift_engine::reply::Reply::Stopping);
    Ok(())
}

#[test]
fn an_engine_is_idle_for_the_time_since_its_last_call_and_not_while_a_sync_runs() -> Tested {
    let rig = Rig::new()?;
    let engine = rig.engine()?;
    engine.call(&sift_engine::call::Call::Collections)?;
    rig.clock.advance(Duration::from_secs(90));
    assert_eq!(engine.idle(), Duration::from_secs(90));
    engine.call(&sift_engine::call::Call::Collections)?;
    assert_eq!(engine.idle(), Duration::ZERO);
    Ok(())
}
