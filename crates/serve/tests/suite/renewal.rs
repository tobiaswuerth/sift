use sift_engine::config::Config;
use sift_engine::door::DOOR;
use sift_engine::fault::Fault;
use sift_serve::host::{Host, check};

use crate::network::UNOPENED;
use crate::rig::{Rig, Tested, folders};
use crate::secure::{HOST, laid, papers, secured};

const MOST_PEM: usize = 1 << 20;
const READABLE: &str = "give a PEM file that sift may read";
const OTHER_KEY: &str = "holds a key that does not belong to the certificate: give the two that were made together";

fn plain(address: &str) -> Fault {
    Fault::Refused(format!(
        "`door.listen` is `{address}`, an address other machines reach, and a door on a network speaks TLS: give it \
         a certificate and its key with `sift door {address} --certificate FILE --key FILE`, or listen on 127.0.0.1"
    ))
}

#[test]
fn a_certificate_replaced_on_disk_is_shown_without_a_restart() -> Tested {
    let mut door = secured(&papers(1, HOST))?;
    let renewal = door.hosted.host.renewal().ok_or("the door has no certificate to renew")?;
    let before = laid(&door.hosted.rig, "before.pem", &papers(1, HOST).certificate)?;
    renewal.renew()?;
    assert_eq!(door.called(Some(&before))?, ["alpha"]);
    let fresh = papers(2, HOST);
    laid(&door.hosted.rig, "door.pem", &fresh.certificate)?;
    laid(&door.hosted.rig, "door.key", &fresh.key)?;
    renewal.renew()?;
    assert_eq!(door.called(Some(&door.certificate))?, ["alpha"]);
    assert_eq!(door.called(Some(&before)).map_err(|refused| refused.to_string().contains("BadSignature")), Err(true));
    Ok(())
}

#[test]
fn a_replacement_that_does_not_fit_is_told_and_the_door_shows_what_it_read_before() -> Tested {
    let mut door = secured(&papers(1, HOST))?;
    let renewal = door.hosted.host.renewal().ok_or("the door has no certificate to renew")?;
    let key = laid(&door.hosted.rig, "door.key", &papers(2, HOST).key)?;
    let told = Fault::Refused(format!("`door.key`: {} {OTHER_KEY}", key.display()));
    assert_eq!(renewal.renew(), Err(told.clone()));
    assert_eq!(renewal.renew(), Err(told));
    assert_eq!(door.called(Some(&door.certificate))?, ["alpha"]);
    Ok(())
}

#[test]
fn a_host_gives_its_renewal_once_and_a_plain_door_has_none() -> Tested {
    let mut door = secured(&papers(1, HOST))?;
    let given = [
        door.hosted.host.renewal().is_some(),
        door.hosted.host.renewal().is_some(),
        crate::rig::Hosted::new()?.host.renewal().is_some(),
    ];
    assert_eq!(given, [true, false, false]);
    Ok(())
}

fn unmended(said: impl std::fmt::Display) -> Fault {
    Fault::Refused(format!("{said}; {UNOPENED}"))
}

fn unopened(
    change: impl FnOnce(&Rig, &mut Config) -> Result<(), Fault>,
) -> Result<Option<Fault>, Box<dyn std::error::Error>> {
    let rig = Rig::new()?;
    let alpha = rig.folder("alpha", &[("a.md", "amber cedar")])?;
    let mut config = folders(&[("alpha", &alpha)]);
    config.listen = Some("127.0.0.1:0".to_owned());
    change(&rig, &mut config)?;
    rig.home.write(&config)?;
    let engine = rig.engine()?;
    let refused = Host::open(&engine).err();
    assert_eq!(rig.home.get(DOOR)?, None);
    Ok(refused)
}

#[test]
fn a_door_other_machines_reach_does_not_open_without_a_certificate() -> Tested {
    let refused = unopened(|_rig, config| {
        config.listen = Some("0.0.0.0:0".to_owned());
        Ok(())
    })?;
    assert_eq!(refused, Some(unmended(plain("0.0.0.0:0"))));
    Ok(())
}

#[test]
fn a_door_whose_certificate_file_is_missing_does_not_open() -> Tested {
    let mut absent = std::path::PathBuf::new();
    let refused = unopened(|rig, config| {
        absent = rig.home.folder.join("absent.pem");
        config.certificate = Some(absent.clone());
        config.key = Some(laid(rig, "door.key", &papers(1, HOST).key)?);
        Ok(())
    })?;
    let said = format!("`door.certificate`: {} is missing: {READABLE}", absent.display());
    assert_eq!(refused, Some(unmended(said)));
    Ok(())
}

#[test]
fn a_door_whose_key_belongs_to_another_certificate_does_not_open() -> Tested {
    let mut key = std::path::PathBuf::new();
    let refused = unopened(|rig, config| {
        config.certificate = Some(laid(rig, "door.pem", &papers(1, HOST).certificate)?);
        key = laid(rig, "door.key", &papers(2, HOST).key)?;
        config.key = Some(key.clone());
        Ok(())
    })?;
    assert_eq!(refused, Some(unmended(format!("`door.key`: {} {OTHER_KEY}", key.display()))));
    Ok(())
}

#[test]
fn a_door_whose_certificate_file_is_larger_than_a_certificate_does_not_open() -> Tested {
    let mut large = std::path::PathBuf::new();
    let refused = unopened(|rig, config| {
        large = laid(rig, "door.pem", &"x".repeat(MOST_PEM.saturating_add(1)))?;
        config.certificate = Some(large.clone());
        config.key = Some(laid(rig, "door.key", &papers(1, HOST).key)?);
        Ok(())
    })?;
    let said = format!("`door.certificate`: {} holds more than 1 MiB: {READABLE}", large.display());
    assert_eq!(refused, Some(unmended(said)));
    Ok(())
}

#[test]
fn a_door_whose_certificate_file_is_as_large_as_allowed_is_read_and_found_to_hold_none() -> Tested {
    let mut full = std::path::PathBuf::new();
    let refused = unopened(|rig, config| {
        full = laid(rig, "door.pem", &"x".repeat(MOST_PEM))?;
        config.certificate = Some(full.clone());
        config.key = Some(laid(rig, "door.key", &papers(1, HOST).key)?);
        Ok(())
    })?;
    let lack = "holds no certificate in PEM: give the certificate file, with its chain if it has one";
    assert_eq!(refused, Some(unmended(format!("`door.certificate`: {} {lack}", full.display()))));
    Ok(())
}

#[test]
fn the_check_of_a_door_setting_refuses_what_the_start_would_refuse() -> Tested {
    let rig = Rig::new()?;
    let listening = |address: &str| Config { listen: Some(address.to_owned()), ..Config::default() };
    let shown = Config {
        certificate: Some(laid(&rig, "door.pem", &papers(1, HOST).certificate)?),
        key: Some(laid(&rig, "door.key", &papers(1, HOST).key)?),
        ..listening("0.0.0.0:7461")
    };
    let mismatched = Config { key: Some(laid(&rig, "other.key", &papers(2, HOST).key)?), ..shown.clone() };
    let found = [
        check(&rig.home, &Config::default()),
        check(&rig.home, &listening("127.0.0.1:7461")),
        check(&rig.home, &listening("no address at all")),
        check(&rig.home, &shown),
        check(&rig.home, &listening("0.0.0.0:7461")),
        check(&rig.home, &mismatched),
    ];
    let other = rig.home.folder.join("other.key");
    let wanted = [
        Ok(()),
        Ok(()),
        Ok(()),
        Ok(()),
        Err(plain("0.0.0.0:7461")),
        Err(Fault::Refused(format!("`door.key`: {} {OTHER_KEY}", other.display()))),
    ];
    assert_eq!(found, wanted);
    Ok(())
}
