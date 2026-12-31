use sift_engine::config::Config;
use sift_engine::fault::Fault;
use sift_engine::home::CONFIG;

use crate::rig::{Rig, Tested};

pub(crate) fn assert_refused(cases: &[(&[u8], &str)]) -> Tested {
    let rig = Rig::new()?;
    let file = rig.home.folder.join(CONFIG);
    for (written, reason) in cases {
        rig.home.put(CONFIG, written)?;
        let wanted = Fault::Failed(format!("{}: {reason}", file.display()));
        assert_eq!(rig.home.read(), Err(wanted), "{}", String::from_utf8_lossy(written));
    }
    Ok(())
}

#[test]
fn a_section_or_a_key_that_is_no_setting_is_refused() -> Tested {
    assert_refused(&[
        (
            b"[colour]\nred = 1\n",
            "`colour` is no section of the settings: the sections are model, ranker, reader, agent, runtime, door, engine, reading and collections",
        ),
        (b"[model]\ncolour = 1\n", "`model.colour` is no setting: `model` holds package"),
        (
            b"[reading]\ncolour = 1\n",
            "`reading.colour` is no setting: `reading` holds pdf, word, powerpoint, excel, web, mail, archives, \
             seconds_a_file, memory_mib",
        ),
        (
            b"model = \"x\"\n",
            "`model` stands outside a section: the sections are model, ranker, reader, agent, runtime, door, engine, reading and collections",
        ),
        (
            b"collections = 1\n",
            "`collections` stands outside a section: the sections are model, ranker, reader, agent, runtime, door, engine, reading and collections",
        ),
    ])
}

#[test]
fn a_key_of_an_earlier_release_is_refused_saying_what_its_section_holds_now() -> Tested {
    let gone = |place: &str, holds: &str| {
        let section = place.split('.').next().unwrap_or_default();
        format!("`{place}` is no setting: `{section}` holds {holds}")
    };
    let cases: [(&[u8], String); 8] = [
        (b"[model]\nworker = \"t@h:1\"\n", gone("model.worker", "package")),
        (b"[model]\nworker_certificate = \"w.pem\"\n", gone("model.worker_certificate", "package")),
        (b"[model]\nidle_minutes = 5\n", gone("model.idle_minutes", "package")),
        (b"[ranker]\nworker = \"t@h:1\"\n", gone("ranker.worker", "package")),
        (b"[ranker]\nworker_certificate = \"w.pem\"\n", gone("ranker.worker_certificate", "package")),
        (b"[reader]\nworker = \"t@h:1\"\n", gone("reader.worker", "package")),
        (b"[reader]\nworker_certificate = \"w.pem\"\n", gone("reader.worker_certificate", "package")),
        (b"[runtime]\nthreads = 2\n", gone("runtime.threads", "library, device")),
    ];
    for (written, said) in cases {
        assert_refused(&[(written, &said)])?;
    }
    Ok(())
}

#[test]
fn a_value_of_the_wrong_sort_is_refused_saying_what_the_key_takes() -> Tested {
    let minutes = "`engine.idle_minutes` must be a whole number from 1 to 1440";
    assert_refused(&[
        (b"[engine]\nidle_minutes = \"5\"\n", minutes),
        (b"[engine]\nidle_minutes = true\n", minutes),
        (b"[engine]\nidle_minutes = 1.5\n", minutes),
        (b"[engine]\nidle_minutes = 1979-05-27\n", minutes),
        (b"[engine]\nidle_minutes = [1]\n", minutes),
        (b"[engine]\nidle_minutes = { a = 1 }\n", minutes),
        (b"[reading]\npdf = \"no\"\n", "`reading.pdf` must be true or false"),
        (b"[reading]\npdf = 0\n", "`reading.pdf` must be true or false"),
        (b"[model]\npackage = 5\n", "`model.package` must be text in quotes"),
        (b"[agent]\naddress = false\n", "`agent.address` must be text in quotes"),
        (b"[agent]\ncertificate = 1\n", "`agent.certificate` must be text in quotes"),
        (b"[door]\nlisten = 7000\n", "`door.listen` must be text in quotes"),
        (b"[runtime]\nlibrary = 1\n", "`runtime.library` must be text in quotes"),
        (b"[runtime]\ndevice = 1\n", "`runtime.device` must be text in quotes"),
    ])
}

#[test]
fn a_number_outside_its_range_is_refused_with_the_range() -> Tested {
    assert_refused(&[
        (b"[engine]\nidle_minutes = 0\n", "`engine.idle_minutes` is 0: give a number from 1 to 1440"),
        (b"[engine]\nidle_minutes = 1441\n", "`engine.idle_minutes` is 1441: give a number from 1 to 1440"),
        (b"[engine]\nidle_minutes = -1\n", "`engine.idle_minutes` is -1: give a number from 1 to 1440"),
        (b"[reading]\nseconds_a_file = 0\n", "`reading.seconds_a_file` is 0: give a number from 1 to 3600"),
        (b"[reading]\nseconds_a_file = 3601\n", "`reading.seconds_a_file` is 3601: give a number from 1 to 3600"),
        (b"[reading]\nmemory_mib = 63\n", "`reading.memory_mib` is 63: give a number from 64 to 65536"),
        (b"[reading]\nmemory_mib = 65537\n", "`reading.memory_mib` is 65537: give a number from 64 to 65536"),
        (b"[reading]\nmemory_mib = -64\n", "`reading.memory_mib` is -64: give a number from 64 to 65536"),
    ])
}

#[test]
fn a_number_at_an_end_of_its_range_is_taken() -> Tested {
    let rig = Rig::new()?;
    let least = "[engine]\nidle_minutes = 1\n[reading]\nseconds_a_file = 1\nmemory_mib = 64\n";
    let most = "[engine]\nidle_minutes = 1440\n[reading]\nseconds_a_file = 3600\nmemory_mib = 65536\n";
    let mut held = Vec::new();
    for written in [least, most] {
        rig.home.put(CONFIG, written.as_bytes())?;
        let Config { tuning, .. } = rig.home.read()?;
        let (idle, patience) = (tuning.engine_idle.as_secs(), tuning.file_patience.as_secs());
        held.push((idle, patience, tuning.convert_memory >> 20));
    }
    assert_eq!(held, [(60, 1, 64), (86_400, 3600, 65_536)]);
    Ok(())
}

#[test]
fn an_empty_text_or_an_agent_that_is_none_is_refused() -> Tested {
    assert_refused(&[
        (b"[model]\npackage = \"\"\n", "`model.package` must not be empty"),
        (b"[agent]\naddress = \"\"\n", "`agent.address` must not be empty"),
        (b"[agent]\ncertificate = \"\"\n", "`agent.certificate` must not be empty"),
        (b"[agent]\naddress = \"nowhere\"\n", "`agent.address` `redacted` names no agent: write it as token@host:port"),
    ])
}

#[test]
fn a_device_that_names_no_route_is_refused_with_the_way_to_find_the_right_one() -> Tested {
    let advice = "give tensorrt, rtx or cpu, or take the line out and run `sift setup`, which finds what this machine \
                  runs";
    for word in ["auto", "gpu", "quantum", "CPU"] {
        let written = format!("[runtime]\ndevice = \"{word}\"\n");
        assert_refused(&[(written.as_bytes(), &format!("`runtime.device` is `{word}`: {advice}"))])?;
    }
    Ok(())
}

#[test]
fn a_collection_that_mixes_or_lacks_what_it_holds_is_refused() -> Tested {
    assert_refused(&[
        (
            b"[collections.a]\nfolder = \"x\"\nremote = \"h:1\"\n",
            "`collections.a` holds `folder` and `remote`: give folder, or remote and token",
        ),
        (b"[collections.a]\nremote = \"h:1\"\n", "`collections.a` lacks `token`: give folder, or remote and token"),
        (b"[collections.a]\ntoken = \"t\"\n", "`collections.a` lacks `remote`: give folder, or remote and token"),
        (b"[collections.a]\n", "`collections.a` lacks `remote`: give folder, or remote and token"),
        (
            b"[collections.a]\ncolour = \"x\"\n",
            "`collections.a.colour` is no setting: a collection holds folder and dimensions, or remote, token, \
             collection and certificate",
        ),
        (
            b"[collections.a]\nfolder = \"x\"\ndimensions = \"many\"\n",
            "`collections.a.dimensions` must be a whole number from 1 to 65535",
        ),
        (
            b"[collections.a]\nfolder = \"x\"\ndimensions = 0\n",
            "`collections.a.dimensions` must be a whole number from 1 to 65535",
        ),
        (
            b"[collections.a]\nfolder = \"x\"\ndimensions = 65536\n",
            "`collections.a.dimensions` must be a whole number from 1 to 65535",
        ),
        (
            b"[collections.a]\nremote = \"h:1\"\ntoken = \"t\"\ndimensions = 512\n",
            "`collections.a` holds `remote` and `dimensions`: a collection another sift serves keeps what that sift \
             keeps",
        ),
        (b"[collections.a]\nfolder = 1\n", "`collections.a.folder` must be text in quotes"),
        (b"[collections.a]\nfolder = \"\"\n", "`collections.a.folder` must not be empty"),
        (b"[collections]\na = \"x\"\n", "`collections.a` must be a section of its own"),
    ])
}

#[test]
fn a_collection_name_that_cannot_be_one_is_refused() -> Tested {
    let rule = "cannot name a collection: use up to 64 lower-case letters, digits, - and _, starting with a letter or \
                digit";
    assert_refused(&[
        (b"[collections.\"Bad Name\"]\nfolder = \"x\"\n", &format!("`Bad Name` {rule}")),
        (b"[collections.a]\nremote = \"h:1\"\ntoken = \"t\"\ncollection = \"Up\"\n", &format!("`Up` {rule}")),
    ])
}

#[test]
fn text_that_is_no_toml_or_no_utf8_is_refused_naming_the_place() -> Tested {
    assert_refused(&[
        (
            b"[model]\npackage = \n",
            "is not a sift configuration: line 2: string values must be quoted, expected literal string",
        ),
        (b"[engine]\nidle_minutes = 1\nidle_minutes = 2\n", "is not a sift configuration: line 3: duplicate key"),
        (b"[model]\n\n[model]\n", "is not a sift configuration: line 3: duplicate key"),
        (b"[model]\n\xff", "is not text in UTF-8: invalid utf-8 sequence of 1 bytes from index 8"),
    ])
}

#[test]
fn a_certificate_that_vouches_for_no_agent_is_refused() -> Tested {
    let alone = "`agent.certificate` stands without `agent.address`: it vouches for that agent, and there is none";
    assert_refused(&[(b"[agent]\ncertificate = \"agent.pem\"\n", alone)])
}
