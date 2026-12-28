use std::sync::Arc;

use sift_engine::changes::change;
use sift_engine::config::Config;
use sift_engine::engine::Engine;
use sift_engine::fault::Fault;
use sift_engine::home::{CONFIG, standing};

use crate::rig::{Rig, Tested, Unplugged, options};

#[test]
fn a_home_with_an_earlier_configuration_is_refused_with_the_advice_and_nothing_is_touched() -> Tested {
    let rig = Rig::new()?;
    rig.home.put("sift.json", b"{}")?;
    let segment = rig.home.store("notes").join("segment");
    rig.home.files.write(&segment, b"held")?;
    let advice = Fault::Refused(format!(
        "{} holds `sift.json`, the configuration of an earlier sift 4: delete that file, then add each collection \
         again under its old name and source with `sift add NAME FOLDER`; no store has been erased",
        rig.home.folder.display()
    ));
    let opened = Engine::open(rig.home.clone(), options(&rig), Arc::new(Unplugged));
    assert_eq!(opened.err(), Some(advice.clone()));
    assert_eq!(change(&rig.home, |_| Ok(())), Err(advice.clone()));
    assert_eq!(rig.home.read(), Err(advice.clone()));
    assert_eq!(rig.home.write(&Config::default()), Err(advice.clone()));
    assert_eq!(standing(&rig.home).err(), Some(advice));
    assert_eq!(rig.home.get(CONFIG)?, None);
    assert_eq!(rig.home.get("sift.json")?, Some(b"{}".to_vec()));
    assert_eq!(std::fs::read(segment)?, b"held");
    Ok(())
}

#[test]
fn a_home_that_holds_both_configurations_reads_the_toml_one() -> Tested {
    let rig = Rig::new()?;
    rig.home.put("sift.json", b"not read")?;
    rig.home.put(CONFIG, b"[door]\nlisten = \"h:1\"\n")?;
    assert_eq!(rig.home.read()?.listen.as_deref(), Some("h:1"));
    Ok(())
}
