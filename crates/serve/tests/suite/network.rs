use std::net::TcpListener;

use sift_engine::access::{Credential, Rights};
use sift_engine::door::DOOR;
use sift_engine::fault::Fault;
use sift_engine::tokens;
use sift_serve::host::Host;
use sift_testkit::wire::{free_address, request};

use crate::rig::{Hosted, Rig, Tested, door_of, folders};

fn sealed(collections: &[&str], secret: &str) -> Credential {
    let collections = collections.iter().map(|name| (*name).to_owned()).collect();
    Credential::sealed(collections, Rights::default(), "salt".to_owned(), secret)
}

#[test]
fn a_network_door_answers_with_its_named_tokens_and_the_local_door_with_its_own() -> Tested {
    let listen = free_address()?;
    let wanted = listen.clone();
    let hosted = Hosted::over(|config| {
        config.listen = Some(wanted);
    })?;
    tokens::add(&hosted.rig.home, "remote", sealed(&["alpha"], "net-secret"))?;
    assert_eq!(hosted.host.network().map(|place| place.to_string()), Some(listen.clone()));
    assert_eq!(request(&listen, "/v1/collections", Some("net-secret"), "{}")?.status, 200);
    assert_eq!(request(&listen, "/v1/collections", Some(&hosted.token), "{}")?.status, 401);
    assert_eq!(request(&listen, "/v1/collections", None, "{}")?.status, 401);
    assert_eq!(request(&hosted.address, "/v1/collections", Some("net-secret"), "{}")?.status, 401);
    assert_eq!(hosted.post("/v1/collections", "{}")?.status, 200);
    assert_eq!(
        door_of(&hosted.rig.home)?.0,
        hosted.address,
        "the door file names the local door, never the network one"
    );
    Ok(())
}

#[test]
fn a_host_without_a_network_door_has_none() -> Tested {
    let hosted = Hosted::new()?;
    assert_eq!(hosted.host.network(), None);
    Ok(())
}

#[test]
fn a_network_door_without_tokens_answers_nobody_and_leaves_its_door_file() -> Tested {
    let rig = Rig::new()?;
    let alpha = rig.folder("alpha", &[("a.md", "amber cedar")])?;
    let mut config = folders(&[("alpha", &alpha)]);
    config.listen = Some("127.0.0.1:0".to_owned());
    rig.home.write(&config)?;
    let engine = rig.engine()?;
    let host = Host::open(&engine)?;
    let address = host.network().ok_or("no network door")?.to_string();
    assert_eq!(request(&address, "/v1/collections", Some("anything"), "{}")?.status, 401);
    let door = rig.home.get(DOOR)?.ok_or("a door file")?;
    assert_eq!(door.first().copied(), Some(b'{'));
    Ok(())
}

#[test]
fn a_network_door_on_an_address_in_use_or_no_address_refuses_to_open() -> Tested {
    let taken = TcpListener::bind("127.0.0.1:0")?;
    let address = taken.local_addr()?.to_string();
    for listen in [address, "not an address".to_owned()] {
        let rig = Rig::new()?;
        let alpha = rig.folder("alpha", &[("a.md", "amber cedar")])?;
        let mut config = folders(&[("alpha", &alpha)]);
        config.listen = Some(listen.clone());
        rig.home.write(&config)?;
        let engine = rig.engine()?;
        let Some(Fault::Failed(said)) = Host::open(&engine).err() else {
            return Err(format!("{listen} opened").into());
        };
        assert!(said.starts_with(&format!("{listen} cannot be opened: ")), "{said}");
        assert_eq!(rig.home.get(DOOR)?, None);
    }
    Ok(())
}

#[test]
fn a_host_that_cannot_announce_its_door_does_not_open() -> Tested {
    let rig = Rig::seeded()?;
    let engine = rig.engine()?;
    rig.files.faults.crash_at(rig.files.faults.changes());
    let refused = Host::open(&engine).err();
    let draft = rig.home.folder.join("door.json.new");
    assert_eq!(refused, Some(Fault::Refused(format!("{}: the process crashed", draft.display()))));
    Ok(())
}
