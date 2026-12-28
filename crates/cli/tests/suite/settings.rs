use std::fs;

use serde_json::{Value, json};
use sift_engine::settings::table::TUNABLES;

use crate::rig::{Tested, at, hinted, json, refused, sandbox, sift, text};

const DEFAULTS: [(&str, &str); 20] = [
    ("model.package", "none"),
    ("ranker.package", "none"),
    ("reader.package", "none"),
    ("agent.address", "none"),
    ("agent.certificate", "none"),
    ("runtime.library", "none"),
    ("runtime.device", "cpu"),
    ("door.listen", "none"),
    ("door.certificate", "none"),
    ("door.key", "none"),
    ("engine.idle_minutes", "5"),
    ("reading.pdf", "true"),
    ("reading.word", "true"),
    ("reading.powerpoint", "true"),
    ("reading.excel", "true"),
    ("reading.web", "true"),
    ("reading.mail", "true"),
    ("reading.archives", "true"),
    ("reading.seconds_a_file", "30"),
    ("reading.memory_mib", "512"),
];

const WRITTEN: &str = "[agent]\naddress = \"topsecret@host:7000\"\ncertificate = \"own.pem\"\n\
[reading]\npdf = false\nseconds_a_file = 45\n[collections.notes]\nfolder = \"notes\"\n[collections.far]\n\
remote = \"host:7461\"\ntoken = \"farsecret\"\ncollection = \"papers\"\n";

fn shown(value: &Value) -> Vec<(String, String, bool, String)> {
    let listed = value.get("settings").and_then(Value::as_array).cloned().unwrap_or_default();
    let text = |one: &Value, key: &str| at(one, key).as_str().unwrap_or_default().to_owned();
    let row = |one: &Value| {
        let default = at(one, "/default") == json!(true);
        (text(one, "/key"), text(one, "/value"), default, text(one, "/about"))
    };
    listed.iter().map(row).collect()
}

#[test]
fn config_on_a_fresh_home_lists_every_setting_as_its_default_in_the_tables_order() -> Tested {
    let kit = sandbox()?;
    let answered = json(&sift(&kit.home, &["config"])?)?;
    assert_eq!(at(&answered, "/file"), json!(text(&kit.home.join("sift.toml"))));
    let wanted: Vec<(String, String, bool, String)> = DEFAULTS
        .iter()
        .zip(TUNABLES)
        .map(|((key, value), tunable)| ((*key).to_owned(), (*value).to_owned(), true, tunable.about.to_owned()))
        .collect();
    assert_eq!(wanted.len(), TUNABLES.len());
    assert_eq!(shown(&answered), wanted);
    assert!(!kit.home.join("sift.toml").exists());
    Ok(())
}

#[test]
fn config_shows_the_values_in_force_and_never_a_token() -> Tested {
    let kit = sandbox()?;
    fs::create_dir_all(&kit.home)?;
    fs::write(kit.home.join("sift.toml"), WRITTEN)?;
    let output = sift(&kit.home, &["config"])?;
    let answered = json(&output)?;
    let changed: Vec<(String, String)> =
        shown(&answered).into_iter().filter(|row| !row.2).map(|row| (row.0, row.1)).collect();
    let wanted = [
        ("agent.address", "redacted@host:7000"),
        ("agent.certificate", "own.pem"),
        ("reading.pdf", "false"),
        ("reading.seconds_a_file", "45"),
        ("collections.far", "host:7461/papers"),
        ("collections.notes", "notes"),
    ];
    assert_eq!(changed, wanted.map(|(key, value)| (key.to_owned(), value.to_owned())));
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
fn a_home_with_an_earlier_configuration_is_refused_by_config_and_by_a_change() -> Tested {
    let kit = sandbox()?;
    fs::create_dir_all(&kit.home)?;
    fs::write(kit.home.join("sift.json"), "{}")?;
    let advice = format!(
        "sift: {} holds `sift.json`, the configuration of an earlier sift 4: delete that file, then add each \
         collection again under its old name and source with `sift add NAME FOLDER`; no store has been erased",
        kit.home.display()
    );
    let notes = text(&kit.notes);
    for arguments in [vec!["config"], vec!["add", "notes", notes.as_str()], vec!["door", "127.0.0.1:7461"]] {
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
        let (code, said) = refused(&sift(&kit.home, &["config"])?);
        let (section, _) = key.split_once('.').ok_or("a section")?;
        let holds = if section == "runtime" { "library, device" } else { "package" };
        let wanted = format!("`{key}` is no setting: `{section}` holds {holds}");
        assert!(code == Some(1) && said.contains(&wanted), "{wanted}: {said}");
    }
    Ok(())
}
