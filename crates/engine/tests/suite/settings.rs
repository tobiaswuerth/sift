use std::path::{Path, PathBuf};

use sift_engine::config::{AgentNamed, Config, ModelChoice, Origin, Remote, Secret};
use sift_engine::home::CONFIG;
use sift_engine::reply::SettingChanged;
use sift_engine::settings::table::changed;
use sift_engine::tuning::Readable;

use crate::rig::{Rig, Tested};

pub(crate) const OPENING: &str =
    "# sift's settings. A key that is absent has its default: `sift status` shows what differs.\n\n";

const KEPT: &str = "# my settings\n\n# the embedder\n[model]\npackage = \"models/embedder\"\n\n\
# the engine\n[engine]\n# keep it warm\nidle_minutes = 30   # half an hour\n\n[reading]\nexcel = true\npdf = false\n\n[door]\nlisten = \"0.0.0.0:7000\"\n";

pub(crate) fn contents(rig: &Rig) -> Result<String, Box<dyn std::error::Error>> {
    Ok(String::from_utf8(rig.home.get(CONFIG)?.ok_or("a configuration")?)?)
}

pub(crate) fn placed(rig: &Rig, written: &str) -> Tested {
    Ok(rig.home.put(CONFIG, written.as_bytes())?)
}

fn differing(key: &str, value: &str, default: &str) -> SettingChanged {
    SettingChanged { key: key.to_owned(), value: value.to_owned(), default: default.to_owned() }
}

fn idle(rig: &Rig, minutes: u64) -> Tested {
    rig.configure(|config| config.tuning.engine_idle = std::time::Duration::from_mins(minutes))
}

#[test]
fn the_first_change_of_a_fresh_home_writes_one_comment_line_and_only_what_was_set() -> Tested {
    let rig = Rig::new()?;
    rig.configure(|config| config.listen = Some("0.0.0.0:7000".to_owned()))?;
    assert_eq!(contents(&rig)?, format!("{OPENING}[door]\nlisten = \"0.0.0.0:7000\"\n"));
    Ok(())
}

#[test]
fn a_file_with_one_setting_leaves_every_other_at_its_default() -> Tested {
    let rig = Rig::new()?;
    placed(&rig, "[engine]\nidle_minutes = 9\n")?;
    assert_eq!(changed(&rig.home.read()?), [differing("engine.idle_minutes", "9", "5")]);
    Ok(())
}

#[test]
fn a_change_of_one_setting_leaves_the_rest_of_the_file_byte_for_byte() -> Tested {
    let rig = Rig::new()?;
    placed(&rig, KEPT)?;
    idle(&rig, 45)?;
    assert_eq!(contents(&rig)?, KEPT.replace("= 30   #", "= 45   #"));
    Ok(())
}

#[test]
fn a_value_that_would_not_read_back_is_refused_and_the_file_stays() -> Tested {
    let rig = Rig::new()?;
    placed(&rig, KEPT)?;
    let halved = rig.configure(|config| config.tuning.engine_idle = std::time::Duration::from_secs(90));
    let said = "nothing was changed: the settings file, as it is written now, cannot take this change: write it into the \
                file by hand";
    assert_eq!(halved.err().map(|error| error.to_string()), Some(said.to_owned()));
    assert_eq!(contents(&rig)?, KEPT);
    Ok(())
}

#[test]
fn a_setting_changed_back_to_its_default_stays_written() -> Tested {
    let rig = Rig::new()?;
    let uncommented = KEPT.replace("# keep it warm\n", "");
    placed(&rig, &uncommented)?;
    idle(&rig, 5)?;
    assert_eq!(contents(&rig)?, uncommented.replace("= 30   #", "= 5   #"));
    Ok(())
}

#[test]
fn a_setting_cleared_leaves_the_file_and_one_added_joins_its_section() -> Tested {
    let rig = Rig::new()?;
    placed(&rig, "[door]\nlisten = \"0.0.0.0:7000\"\n\n[reading]\n# warm\nseconds_a_file = 30\n")?;
    rig.configure(|config| {
        config.listen = None;
        config.tuning.convert_memory = 128 << 20;
    })?;
    let wanted = "[door]\n\n[reading]\n# warm\nseconds_a_file = 30\nmemory_mib = 128\n";
    assert_eq!(contents(&rig)?, wanted);
    assert_eq!(rig.home.read()?.listen, None);
    Ok(())
}

#[test]
fn a_change_keeps_the_blank_lines_that_begin_a_file() -> Tested {
    let rig = Rig::new()?;
    placed(&rig, "\n\n[engine]\nidle_minutes = 30\n")?;
    idle(&rig, 45)?;
    assert_eq!(contents(&rig)?, "\n\n[engine]\nidle_minutes = 45\n");
    Ok(())
}

#[test]
fn a_change_keeps_the_line_endings_of_a_file_written_on_windows() -> Tested {
    let rig = Rig::new()?;
    let written = "# mine\r\n[engine]\r\nidle_minutes = 30\r\n\r\n[door]\r\nlisten = \"h:1\"\r\n";
    placed(&rig, written)?;
    idle(&rig, 45)?;
    assert_eq!(contents(&rig)?, written.replace("= 30", "= 45"));
    Ok(())
}

fn far() -> Origin {
    let token = Secret::new("secret");
    Origin::Remote(Remote {
        address: "host:7461".to_owned(),
        token,
        collection: "papers".to_owned(),
        certificate: None,
    })
}

fn collect(rig: &Rig, name: &str, origin: Origin) -> Tested {
    rig.configure(|config| {
        config.collections.insert(name.to_owned(), origin);
    })
}

#[test]
fn a_collection_added_gets_its_section_and_one_removed_loses_it() -> Tested {
    let rig = Rig::new()?;
    placed(&rig, "# mine\n[engine]\nidle_minutes = 30\n")?;
    collect(&rig, "notes", Origin::Folder(PathBuf::from("data/notes")))?;
    collect(&rig, "far", far())?;
    let notes = "\n[collections.notes]\nfolder = \"data/notes\"\n";
    let remote = "\n[collections.far]\nremote = \"host:7461\"\ntoken = \"secret\"\ncollection = \"papers\"\n";
    assert_eq!(contents(&rig)?, format!("# mine\n[engine]\nidle_minutes = 30\n{notes}{remote}"));
    rig.configure(|config| {
        config.collections.remove("notes");
    })?;
    assert_eq!(contents(&rig)?, format!("# mine\n[engine]\nidle_minutes = 30\n{remote}"));
    assert_eq!(rig.home.read()?.collections.get("far"), Some(&far()));
    Ok(())
}

#[test]
fn the_dimensions_a_collection_keeps_stand_in_its_section_and_leave_it_when_it_keeps_all() -> Tested {
    let rig = Rig::new()?;
    placed(&rig, "# mine\n[collections.notes]\nfolder = \"data/notes\" # here\n")?;
    rig.configure(|config| {
        config.dimensions.insert("notes".to_owned(), 512);
    })?;
    let kept = "# mine\n[collections.notes]\nfolder = \"data/notes\" # here\ndimensions = 512\n";
    assert_eq!((contents(&rig)?.as_str(), rig.home.read()?.dimensions.get("notes")), (kept, Some(&512)));
    assert_eq!(changed(&rig.home.read()?), [differing("collections.notes.dimensions", "512", "all")]);
    rig.configure(|config| {
        config.dimensions.insert("notes".to_owned(), 256);
    })?;
    assert_eq!(contents(&rig)?, kept.replace("512", "256"));
    rig.configure(|config| {
        config.dimensions.remove("notes");
    })?;
    let read = rig.home.read()?;
    assert_eq!(contents(&rig)?, "# mine\n[collections.notes]\nfolder = \"data/notes\" # here\n");
    assert_eq!((read.dimensions.len(), read.collections.len()), (0, 1));
    assert_eq!(changed(&read), []);
    Ok(())
}

#[test]
fn a_moved_collection_changes_its_folder_and_keeps_the_comments() -> Tested {
    let rig = Rig::new()?;
    let written = "# mine\n\n# the notes\n[collections.notes]\n# where\nfolder = \"data/notes\" # here\n";
    placed(&rig, written)?;
    rig.configure(|config| {
        config.retarget("notes", Path::new("data/moved")).ok();
    })?;
    assert_eq!(contents(&rig)?, written.replace("data/notes", "data/moved"));
    Ok(())
}

#[test]
fn a_collection_added_to_a_file_that_writes_its_sections_inline_is_read_back() -> Tested {
    for written in ["collections = { a = { folder = \"x\" } }\n", "[collections]\na = { folder = \"x\" }\n"] {
        let rig = Rig::new()?;
        placed(&rig, written)?;
        collect(&rig, "far", far())?;
        let mut wanted = Config::default();
        wanted.collections.insert("a".to_owned(), Origin::Folder(PathBuf::from("x")));
        wanted.collections.insert("far".to_owned(), far());
        assert_eq!(rig.home.read()?, wanted, "{written}");
    }
    Ok(())
}

#[test]
fn a_setting_changed_in_a_section_written_inline_is_read_back() -> Tested {
    let rig = Rig::new()?;
    placed(&rig, "engine = { idle_minutes = 30 }\n")?;
    idle(&rig, 45)?;
    assert_eq!(contents(&rig)?, "engine = { idle_minutes = 45 }\n");
    Ok(())
}

#[test]
fn a_setting_that_is_cleared_leaves_the_file_and_the_rest_stays() -> Tested {
    let rig = Rig::new()?;
    placed(&rig, KEPT)?;
    rig.configure(|config| config.model = ModelChoice::Open)?;
    assert_eq!(contents(&rig)?, KEPT.replace("package = \"models/embedder\"\n", ""));
    Ok(())
}

#[test]
fn a_collection_that_turns_remote_loses_its_folder_and_one_that_turns_local_loses_its_remote() -> Tested {
    let rig = Rig::new()?;
    placed(&rig, "# kept\n[collections.notes]\nfolder = \"data/notes\" # here\n")?;
    let far = Remote {
        address: "host:7461".to_owned(),
        token: Secret::new("s3"),
        collection: "papers".to_owned(),
        certificate: None,
    };
    rig.configure(|config| drop(config.collections.insert("notes".to_owned(), Origin::Remote(far))))?;
    let remote = "# kept\n[collections.notes]\nremote = \"host:7461\"\ntoken = \"s3\"\ncollection = \"papers\"\n";
    assert_eq!(contents(&rig)?, remote);
    let near = Origin::Folder(PathBuf::from("data/back"));
    rig.configure(|config| drop(config.collections.insert("notes".to_owned(), near)))?;
    assert_eq!(contents(&rig)?, "# kept\n[collections.notes]\nfolder = \"data/back\"\n");
    Ok(())
}

#[test]
fn every_family_can_be_switched_off_and_names_the_kinds_it_leaves_out() -> Tested {
    let rig = Rig::new()?;
    let off = "pdf = false\nword = false\npowerpoint = false\nexcel = false\nweb = false\nmail = false\n";
    placed(&rig, &format!("[reading]\n{off}archives = false\n"))?;
    let tuning = rig.home.read()?.tuning;
    let kinds: Vec<&str> = tuning.unread_kinds().into_iter().collect();
    let wanted = "excel gzip html mail open-deck open-sheet open-text outlook pdf powerpoint rich-text saved-page tar \
                  word zip";
    assert_eq!(kinds, wanted.split_whitespace().collect::<Vec<_>>());
    let held: Vec<bool> = Readable::EVERY.iter().map(|readable| tuning.unread.holds(*readable)).collect();
    assert_eq!(held, [true; 7]);
    Ok(())
}

#[test]
fn a_remote_written_with_its_token_before_the_address_is_refused_without_showing_it() -> Tested {
    let rig = Rig::new()?;
    placed(&rig, "[collections.team]\nremote = \"s3cret@far:7000\"\ntoken = \"t\"\n")?;
    let refused = rig.home.read().err().ok_or("a refusal")?.to_string();
    let advice = "`collections.team` holds `remote` with an `@`: write it as host:port, and the token as `token`";
    assert!(refused.ends_with(advice) && !refused.contains("s3cret"), "{refused}");
    Ok(())
}

#[test]
fn the_agent_and_its_certificate_are_set_read_back_and_listed_without_the_token() -> Tested {
    let rig = Rig::new()?;
    rig.configure(|config| {
        config.agent = AgentNamed::parse("tok@host:7462").ok();
        config.agent_certificate = Some(PathBuf::from("papers/agent.pem"));
    })?;
    let written = "[agent]\naddress = \"tok@host:7462\"\ncertificate = \"papers/agent.pem\"\n";
    assert_eq!(contents(&rig)?, format!("{OPENING}{written}"));
    let held = rig.home.read()?;
    assert_eq!(held.agent, Some(AgentNamed::parse("tok@host:7462")?));
    assert_eq!(held.agent_certificate, Some(PathBuf::from("papers/agent.pem")));
    let wanted = [("agent.address", "redacted@host:7462"), ("agent.certificate", "papers/agent.pem")];
    assert_eq!(changed(&held), wanted.map(|(key, value)| differing(key, value, "none")));
    rig.configure(|config| (config.agent, config.agent_certificate) = (None, None))?;
    assert_eq!(contents(&rig)?, format!("{OPENING}[agent]\n"));
    Ok(())
}

#[test]
fn the_time_of_a_doors_answer_and_the_agents_folder_of_model_files_are_read_and_shown_beside_their_defaults() -> Tested
{
    let rig = Rig::new()?;
    placed(&rig, "[door]\nanswer_seconds = 20\n\n[agent]\npackages = \"/models\"\n")?;
    let held = rig.home.read()?;
    assert_eq!(held.tuning.door_answer, std::time::Duration::from_secs(20));
    assert_eq!(held.agent_packages, Some(PathBuf::from("/models")));
    let wanted = [differing("agent.packages", "/models", "none"), differing("door.answer_seconds", "20", "50")];
    assert_eq!(changed(&held), wanted);
    for refused in ["0", "3601"] {
        placed(&rig, &format!("[door]\nanswer_seconds = {refused}\n"))?;
        let said = rig.home.read().err().ok_or("a refusal")?.to_string();
        let advice = format!("`door.answer_seconds` is {refused}: give a number from 1 to 3600");
        assert!(said.ends_with(&advice), "{said}");
    }
    Ok(())
}
