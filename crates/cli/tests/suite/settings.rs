use std::fs;

use serde_json::json;

use crate::rig::{Tested, at, hinted, json, quiet, refused, sandbox, sift, text};

const WRITTEN: &str = "[agent]\naddress = \"topsecret@host:7000\"\ncertificate = \"own.pem\"\n\
[reading]\npdf = false\nseconds_a_file = 45\n[collections.notes]\nfolder = \"notes\"\ndimensions = 512\n[collections.far]\n\
remote = \"host:7461\"\ntoken = \"farsecret\"\ncollection = \"papers\"\n";

#[test]
fn a_status_of_a_fresh_home_names_the_settings_file_that_is_still_to_be_and_no_setting() -> Tested {
    let kit = sandbox()?;
    let status = json(&sift(&kit.home, &["status"])?)?;
    let file = kit.home.join("sift.toml");
    assert_eq!(at(&status, "/settings"), json!({ "file": text(&file), "changed": [] }));
    assert!(!file.exists());
    Ok(())
}

#[test]
fn a_status_shows_the_settings_that_differ_beside_their_defaults_and_never_a_token() -> Tested {
    let kit = sandbox()?;
    fs::create_dir_all(&kit.home)?;
    fs::write(kit.home.join("sift.toml"), WRITTEN)?;
    let output = sift(&kit.home, &["status"])?;
    let changed = [
        ("agent.address", "redacted@host:7000", "none"),
        ("agent.certificate", "own.pem", "none"),
        ("reading.pdf", "false", "true"),
        ("reading.seconds_a_file", "45", "30"),
        ("collections.notes.dimensions", "512", "all"),
    ];
    let wanted = changed.map(|(key, value, default)| json!({ "key": key, "value": value, "default": default }));
    assert_eq!(at(&json(&output)?, "/settings/changed"), json!(wanted));
    let printed = String::from_utf8(output.stdout)?;
    assert!(!printed.contains("secret"), "{printed}");
    Ok(())
}

#[test]
fn a_command_changes_one_setting_and_keeps_what_a_person_wrote() -> Tested {
    let kit = sandbox()?;
    fs::create_dir_all(&kit.home)?;
    let written = "# mine\n[door]\n\n[reading]\npdf = false # not now\n";
    fs::write(kit.home.join("sift.toml"), written)?;
    json(&sift(&kit.home, &["door", "127.0.0.1:7461"])?)?;
    let wanted = "# mine\n[door]\nlisten = \"127.0.0.1:7461\"\n\n[reading]\npdf = false # not now\n";
    assert_eq!(fs::read_to_string(kit.home.join("sift.toml"))?, wanted);
    Ok(())
}

#[test]
fn a_home_with_an_earlier_configuration_is_refused_by_a_status_and_by_a_change() -> Tested {
    let kit = sandbox()?;
    fs::create_dir_all(&kit.home)?;
    fs::write(kit.home.join("sift.json"), "{}")?;
    let advice = format!(
        "sift: {} holds `sift.json`, the configuration of an earlier sift 4: delete that file, then add each \
         collection again under its old name and source with `sift add NAME FOLDER`; no store has been erased",
        kit.home.display()
    );
    let notes = text(&kit.notes);
    for arguments in [vec!["status"], vec!["add", "notes", notes.as_str()], vec!["door", "127.0.0.1:7461"]] {
        assert_eq!(refused(&sift(&kit.home, &arguments)?), (Some(1), hinted(&advice, &kit.home)), "{arguments:?}");
    }
    assert!(!kit.home.join("sift.toml").exists() && !kit.home.join("stores").exists());
    assert_eq!(fs::read_to_string(kit.home.join("sift.json"))?, "{}");
    Ok(())
}

#[test]
fn a_setting_of_an_earlier_sift_is_refused_with_the_settings_its_section_holds() -> Tested {
    let kit = sandbox()?;
    fs::create_dir_all(&kit.home)?;
    let cases = [
        ("[model]\nworker = \"tok@host:7000\"\n", "model.worker"),
        ("[reader]\nworker_certificate = \"own.pem\"\n", "reader.worker_certificate"),
        ("[model]\nidle_minutes = 5\n", "model.idle_minutes"),
        ("[runtime]\nthreads = 2\n", "runtime.threads"),
    ];
    for (written, key) in cases {
        fs::write(kit.home.join("sift.toml"), written)?;
        let (code, said) = refused(&sift(&kit.home, &["collections"])?);
        let (section, _) = key.split_once('.').ok_or("a section")?;
        let holds = if section == "runtime" { "library, device" } else { "package" };
        let wanted = format!("`{key}` is no setting: `{section}` holds {holds}");
        assert!(code == Some(1) && said.contains(&wanted), "{wanted}: {said}");
    }
    Ok(())
}

#[test]
fn a_status_names_no_setting_where_each_is_written_as_its_default() -> Tested {
    let kit = sandbox()?;
    fs::create_dir_all(&kit.home)?;
    let written = "[model]\npackage = \"none\"\n[ranker]\npackage = \"none\"\n[reader]\npackage = \"none\"\n\
                   [runtime]\ndevice = \"cpu\"\n\
                   [door]\nanswer_seconds = 50\n[engine]\nidle_minutes = 5\n[reading]\npdf = true\nword = true\n\
                   powerpoint = true\nexcel = true\nweb = true\nmail = true\narchives = true\n\
                   seconds_a_file = 30\nmemory_mib = 512\n";
    fs::write(kit.home.join("sift.toml"), written)?;
    let status = json(&sift(&kit.home, &["status"])?)?;
    assert_eq!(at(&status, "/settings/changed"), json!([]), "{status}");
    Ok(())
}

#[test]
fn a_key_that_the_settings_do_not_have_is_told_by_name_and_never_passed_over() -> Tested {
    let kit = sandbox()?;
    fs::create_dir_all(&kit.home)?;
    let cases = [
        ("[door]\nwait_seconds = 5\n", "`door.wait_seconds` is no setting: `door` holds "),
        ("[agent]\nfolder = \"/a\"\n", "`agent.folder` is no setting: `agent` holds "),
        ("[sync]\nwait = \"words\"\n", "`sync` is no section of the settings: the sections are model, "),
        ("wait = 5\n", "`wait` stands outside a section: the sections are model, "),
    ];
    for (written, wanted) in cases {
        fs::write(kit.home.join("sift.toml"), written)?;
        let (code, said) = refused(&sift(&kit.home, &["collections"])?);
        assert!(said.contains(wanted), "{said}");
        assert_eq!(code, Some(1));
        let status = json(&sift(&kit.home, &["status"])?)?;
        assert!(at(&status, "/config").as_str().is_some_and(|told| told.contains(wanted)), "{status}");
    }
    quiet(&kit.home)?;
    Ok(())
}
