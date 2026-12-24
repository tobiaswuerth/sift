use std::path::{Path, PathBuf};

use sift_engine::config::{Config, Origin, Remote, Secret, WorkerAt, check_name};
use sift_engine::door::Door;
use sift_engine::fault::Fault;
use sift_engine::settings::table::listed;

use crate::rig::Tested;

fn refused(name: &str) -> Result<String, Box<dyn std::error::Error>> {
    match check_name(name) {
        Err(Fault::Refused(reason)) => Ok(reason),
        other => Err(format!("`{name}` gave {other:?}").into()),
    }
}

#[test]
fn a_worker_written_as_token_at_address_is_read_and_written_back() -> Tested {
    let worker = WorkerAt::parse("secret@127.0.0.1:4000")?;
    assert_eq!((worker.token.as_str(), worker.address.as_str()), ("secret", "127.0.0.1:4000"));
    assert_eq!(worker.written(), "secret@127.0.0.1:4000");
    Ok(())
}

#[test]
fn a_worker_without_a_token_or_an_address_is_refused_with_the_form_to_write() -> Tested {
    let cases = [
        ("host:1", "host:1"),
        ("a-token:host:1", "redacted"),
        ("a-token:host", "redacted"),
        ("a-token-alone", "redacted"),
        ("@host:1", "redacted@host:1"),
        ("token@", "redacted@"),
        ("@", "redacted@"),
        ("pa@ss@", "redacted@"),
    ];
    for (written, shown) in cases {
        let fault = WorkerAt::parse(written).err().ok_or("a fault")?;
        let wanted = format!("`{shown}` names no worker: write it as token@host:port");
        assert_eq!(fault, Fault::Refused(wanted));
    }
    Ok(())
}

#[test]
fn a_name_of_lower_case_letters_digits_dash_and_underscore_names_a_collection() {
    let longest = "a".repeat(64);
    let names = ["notes", "a", "9lives", "team-notes_2", "com", "com0", "com10", longest.as_str()];
    let accepted: Vec<bool> = names.iter().map(|name| check_name(name).is_ok()).collect();
    assert_eq!(accepted, [true; 8]);
}

#[test]
fn a_name_that_is_empty_upper_case_too_long_or_not_starting_with_a_letter_or_digit_is_refused() -> Tested {
    let too_long = "a".repeat(65);
    for name in ["", "Notes", "-notes", "_notes", "a b", "a/b", "ä", too_long.as_str()] {
        let reason = refused(name)?;
        assert!(reason.contains("cannot name a collection"), "{reason}");
        assert!(reason.contains("up to 64 lower-case letters, digits, - and _"), "{reason}");
    }
    Ok(())
}

#[test]
fn a_name_of_a_windows_device_is_refused_whatever_the_system() -> Tested {
    for name in ["con", "prn", "aux", "nul", "com1", "com9", "lpt1", "lpt9"] {
        let reason = refused(name)?;
        assert_eq!(
            reason,
            format!("`{name}` names a device on Windows, so no store can be made for it: pick another name")
        );
    }
    Ok(())
}

#[test]
fn a_folder_origin_names_its_folder_and_a_remote_origin_none() {
    let folder = Origin::Folder(PathBuf::from("notes-folder"));
    let remote = Origin::Remote(Remote {
        address: "127.0.0.1:1".to_owned(),
        token: Secret::new("t"),
        collection: "shared".to_owned(),
        certificate: None,
    });
    assert_eq!(folder.folder(), Some(Path::new("notes-folder")));
    assert_eq!(remote.folder(), None);
}

#[test]
fn no_printed_form_of_a_configuration_holds_a_token() -> Tested {
    let secret = "a-secret-token-text";
    let remote = Remote {
        address: "127.0.0.1:9".to_owned(),
        token: Secret::new(secret),
        collection: "shared".to_owned(),
        certificate: None,
    };
    let worker = WorkerAt::parse(&format!("{secret}@127.0.0.1:4000"))?;
    let door = Door { address: "127.0.0.1:7000".to_owned(), token: Secret::new(secret), mark: None };
    let mut config = Config { worker: Some(worker.clone()), ranker_worker: Some(worker.clone()), ..Config::default() };
    config.collections.insert("team".to_owned(), Origin::Remote(remote.clone()));
    let printed = [
        format!("{remote:?}"),
        format!("{worker:?}"),
        format!("{door:?}"),
        format!("{config:?}"),
        Secret::new(secret).to_string(),
        format!("{:?}", Secret::new(secret)),
    ];
    for shown in printed {
        assert!(!shown.contains(secret), "{shown}");
        assert!(shown.contains("redacted"), "{shown}");
    }
    Ok(())
}

#[test]
fn a_token_that_holds_an_at_sign_is_read_whole_and_never_shown() -> Tested {
    let worker = WorkerAt::parse("pa@ss@gpu:7000")?;
    assert_eq!((worker.token.as_str(), worker.address.as_str()), ("pa@ss", "gpu:7000"));
    assert_eq!(WorkerAt::parse(&worker.written())?, worker);
    let config = Config { worker: Some(worker), ..Config::default() };
    let shown: Vec<String> = listed(&config).into_iter().filter(|one| !one.default).map(|one| one.value).collect();
    assert_eq!(shown, ["redacted@gpu:7000"]);
    Ok(())
}
