use std::path::PathBuf;

use sift_engine::config::{Origin, Remote, Secret};
use sift_engine::settings::table::listed;

use crate::mistakes::assert_refused;
use crate::rig::{Rig, Tested};
use crate::settings::{OPENING, contents};

const PROVES: &str = "a door shows its certificate and proves it with the key";

#[test]
fn the_doors_certificate_and_key_are_written_beside_its_address_and_read_back() -> Tested {
    let rig = Rig::new()?;
    rig.configure(|config| {
        config.listen = Some("0.0.0.0:7461".to_owned());
        config.certificate = Some(PathBuf::from("tls/door.pem"));
        config.key = Some(PathBuf::from("tls/door.key"));
    })?;
    let written = "[door]\nlisten = \"0.0.0.0:7461\"\ncertificate = \"tls/door.pem\"\nkey = \"tls/door.key\"\n";
    assert_eq!(contents(&rig)?, format!("{OPENING}{written}"));
    let read = rig.home.read()?;
    assert_eq!(read.certificate, Some(PathBuf::from("tls/door.pem")));
    assert_eq!(read.key, Some(PathBuf::from("tls/door.key")));
    Ok(())
}

#[test]
fn the_doors_certificate_and_key_are_listed_with_the_settings_in_force() -> Tested {
    let rig = Rig::new()?;
    rig.configure(|config| {
        config.certificate = Some(PathBuf::from("tls/door.pem"));
        config.key = Some(PathBuf::from("tls/door.key"));
    })?;
    let held = listed(&rig.home.read()?);
    let door: Vec<(&str, &str, bool)> = held
        .iter()
        .filter(|one| one.key.starts_with("door."))
        .map(|one| (one.key.as_str(), one.value.as_str(), one.default))
        .collect();
    let wanted = [
        ("door.listen", "none", true),
        ("door.certificate", "tls/door.pem", false),
        ("door.key", "tls/door.key", false),
    ];
    assert_eq!(door, wanted);
    Ok(())
}

#[test]
fn a_certificate_without_its_key_or_a_key_without_its_certificate_is_refused() -> Tested {
    assert_refused(&[
        (b"[door]\ncertificate = \"door.pem\"\n", &format!("`door.certificate` stands without `door.key`: {PROVES}")),
        (b"[door]\nkey = \"door.key\"\n", &format!("`door.key` stands without `door.certificate`: {PROVES}")),
        (b"[door]\ncertificate = 5\n", "`door.certificate` must be text in quotes"),
        (b"[door]\nkey = \"\"\n", "`door.key` must not be empty"),
    ])
}

fn far() -> Remote {
    Remote {
        address: "host:7461".to_owned(),
        token: Secret::new("s3"),
        collection: "papers".to_owned(),
        certificate: Some(PathBuf::from("tls/far.pem")),
    }
}

#[test]
fn a_remote_collections_certificate_stands_in_its_section_and_is_read_back() -> Tested {
    let rig = Rig::new()?;
    rig.configure(|config| drop(config.collections.insert("far".to_owned(), Origin::Remote(far()))))?;
    let section = "[collections.far]\nremote = \"host:7461\"\ntoken = \"s3\"\ncollection = \"papers\"\n";
    assert_eq!(contents(&rig)?, format!("{OPENING}{section}certificate = \"tls/far.pem\"\n"));
    assert_eq!(rig.home.read()?.collections.get("far"), Some(&Origin::Remote(far())));
    Ok(())
}

#[test]
fn a_remote_collection_that_drops_its_certificate_loses_the_line() -> Tested {
    let rig = Rig::new()?;
    rig.configure(|config| drop(config.collections.insert("far".to_owned(), Origin::Remote(far()))))?;
    let plain = Remote { certificate: None, ..far() };
    rig.configure(|config| drop(config.collections.insert("far".to_owned(), Origin::Remote(plain))))?;
    let section = "[collections.far]\nremote = \"host:7461\"\ntoken = \"s3\"\ncollection = \"papers\"\n";
    assert_eq!(contents(&rig)?, format!("{OPENING}{section}"));
    Ok(())
}

#[test]
fn a_folder_collection_with_a_certificate_is_refused() -> Tested {
    assert_refused(&[
        (
            b"[collections.a]\nfolder = \"x\"\ncertificate = \"far.pem\"\n",
            "`collections.a` holds `folder` and `certificate`: give folder, or remote and token",
        ),
        (
            b"[collections.a]\nremote = \"h:1\"\ntoken = \"t\"\ncertificate = 1\n",
            "`collections.a.certificate` must be text in quotes",
        ),
    ])
}
