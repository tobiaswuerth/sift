use std::fs;
use std::path::{Path, PathBuf};
use std::process::Stdio;

use serde_json::json;
use sift_testkit::papers::{Papers, Subject, issued};

use crate::rig::{Sandbox, Tested, at, command, hinted, hits, json, quiet, refused, sandbox, sift, text};
use crate::serving::{ANY_PORT, serve};

const HOST: &str = "127.0.0.1";
const FAR_AHEAD: u64 = 4_102_444_800;
const OTHER_KEY: &str = "holds a key that does not belong to the certificate: give the two that were made together";
const GOES_ON: &str = "the network door goes on showing the certificate it read before";

struct Laid {
    certificate: PathBuf,
    key: PathBuf,
}

fn papers(seed: u8) -> Papers {
    issued(&Subject { seed, host: HOST, begins: 0, ends: FAR_AHEAD })
}

fn laid(kit: &Sandbox, name: &str, papers: &Papers) -> Result<Laid, std::io::Error> {
    let folder = kit.root.join("tls");
    fs::create_dir_all(&folder)?;
    let laid = Laid { certificate: folder.join(format!("{name}.pem")), key: folder.join(format!("{name}.key")) };
    fs::write(&laid.certificate, &papers.certificate)?;
    fs::write(&laid.key, &papers.key)?;
    Ok(laid)
}

fn opened(home: &Path, address: &str, laid: &Laid) -> Result<std::process::Output, std::io::Error> {
    sift(home, &["door", address, "--certificate", &text(&laid.certificate), "--key", &text(&laid.key)])
}

#[test]
fn a_door_given_a_certificate_and_its_key_keeps_both_and_says_that_it_speaks_tls() -> Tested {
    let kit = sandbox()?;
    let laid = laid(&kit, "door", &papers(1))?;
    let told = json(&opened(&kit.home, "0.0.0.0:7461", &laid)?)?;
    assert_eq!(at(&told, "/listen"), json!("0.0.0.0:7461"));
    assert_eq!(at(&told, "/speaks"), json!("TLS"));
    let listed = json(&sift(&kit.home, &["config"])?)?;
    let held = |key: &str| {
        let all = listed.get("settings").and_then(serde_json::Value::as_array).cloned().unwrap_or_default();
        all.iter().find(|one| at(one, "/key") == json!(key)).map(|one| at(one, "/value"))
    };
    assert_eq!(held("door.certificate"), Some(json!(text(&laid.certificate))));
    assert_eq!(held("door.key"), Some(json!(text(&laid.key))));
    Ok(())
}

#[test]
fn a_door_on_this_machine_without_a_certificate_says_that_it_speaks_plain_http() -> Tested {
    let kit = sandbox()?;
    let told = json(&sift(&kit.home, &["door", "127.0.0.1:7461"])?)?;
    assert_eq!(at(&told, "/speaks"), json!("plain HTTP"));
    assert_eq!(at(&json(&sift(&kit.home, &["door", "--off"])?)?, "/speaks"), json!(null));
    Ok(())
}

#[test]
fn a_door_other_machines_reach_is_refused_without_a_certificate_and_nothing_is_written() -> Tested {
    let kit = sandbox()?;
    let said = "sift: `door.listen` is `0.0.0.0:7461`, an address other machines reach, and a door on a network \
                speaks TLS: give it a certificate and its key with `sift door 0.0.0.0:7461 --certificate FILE --key \
                FILE`, or listen on 127.0.0.1";
    assert_eq!(refused(&sift(&kit.home, &["door", "0.0.0.0:7461"])?), (Some(1), hinted(said, &kit.home)));
    assert!(!kit.home.join("sift.toml").exists());
    Ok(())
}

#[test]
fn a_door_whose_key_belongs_to_another_certificate_is_refused_when_it_is_set() -> Tested {
    let kit = sandbox()?;
    let mixed = Laid { key: laid(&kit, "other", &papers(2))?.key, ..laid(&kit, "door", &papers(1))? };
    let said = format!("sift: `door.key`: {} {OTHER_KEY}", mixed.key.display());
    assert_eq!(refused(&opened(&kit.home, "127.0.0.1:7461", &mixed)?), (Some(1), said));
    assert!(!kit.home.join("sift.toml").exists());
    Ok(())
}

#[test]
fn a_certificate_without_its_key_is_refused_by_the_command_line() -> Tested {
    let kit = sandbox()?;
    let laid = laid(&kit, "door", &papers(1))?;
    let alone = sift(&kit.home, &["door", "127.0.0.1:7461", "--certificate", &text(&laid.certificate)])?;
    assert_eq!(alone.status.code(), Some(2));
    let unplaced = sift(&kit.home, &["door", "--certificate", &text(&laid.certificate), "--key", &text(&laid.key)])?;
    assert_eq!(unplaced.status.code(), Some(2));
    Ok(())
}

#[test]
fn a_remote_collection_added_with_a_certificate_keeps_it_and_one_that_holds_none_is_refused() -> Tested {
    let kit = sandbox()?;
    let laid = laid(&kit, "far", &papers(1))?;
    let far = ["add", "far", "--remote", "sift.example:7461", "--token", "t"];
    let empty = kit.root.join("empty.pem");
    fs::write(&empty, "no certificate")?;
    let said = format!(
        "sift: the certificate named for sift.example:7461: {} holds no certificate in PEM: give the certificate \
         that vouches for the other side's",
        empty.display()
    );
    assert_eq!(
        refused(&sift(&kit.home, &[far.as_slice(), &["--certificate", &text(&empty)]].concat())?),
        (Some(1), said)
    );
    json(&sift(&kit.home, &[far.as_slice(), &["--certificate", &text(&laid.certificate)]].concat())?)?;
    let written = fs::read_to_string(kit.home.join("sift.toml"))?;
    let kept: Vec<&str> = written.lines().filter(|line| line.starts_with("certificate = ")).collect();
    assert!(matches!(kept.as_slice(), [line] if line.contains("far.pem")), "{written}");
    let local = sift(&kit.home, &["add", "notes", &text(&kit.notes), "--certificate", &text(&laid.certificate)])?;
    assert_eq!(local.status.code(), Some(2));
    Ok(())
}

#[test]
fn a_second_home_searches_through_a_tls_door_whose_certificate_it_names() -> Tested {
    let kit = sandbox()?;
    let laid = laid(&kit, "door", &papers(1))?;
    sift(&kit.home, &["add", "notes", &text(&kit.notes)])?;
    sift(&kit.home, &["sync", "--wait", "words"])?;
    quiet(&kit.home)?;
    json(&opened(&kit.home, ANY_PORT, &laid)?)?;
    let granted = json(&sift(&kit.home, &["token", "add", "reader", "--collection", "notes"])?)?;
    let token = at(&granted, "/token").as_str().ok_or("token")?.to_owned();
    let serving = serve(&kit.home)?;
    let other = tempfile::tempdir()?;
    let (trusting, plain) = (other.path().join("trusting"), other.path().join("plain"));
    let far = ["add", "papers", "--remote", &serving.network, "--token", &token, "--as", "notes"];
    json(&sift(&trusting, &[far.as_slice(), &["--certificate", &text(&laid.certificate)]].concat())?)?;
    let found = json(&sift(&trusting, &["search", "amber", "--in", "papers"])?)?;
    assert!(hits(&found).iter().any(|at| at.contains("harbor.md")), "{found}");
    json(&sift(&plain, &far)?)?;
    let unfound = json(&sift(&plain, &["search", "amber", "--in", "papers"])?)?;
    assert_eq!(hits(&unfound), Vec::<String>::new());
    assert!(
        at(&unfound, "/partial").as_str().is_some_and(|note| note.contains("this door speaks TLS only")),
        "{unfound}"
    );
    quiet(&trusting)?;
    quiet(&plain)?;
    Ok(())
}

#[test]
fn status_tells_a_door_certificate_that_has_ended_and_one_that_has_not_begun_from_one_that_is_sound() -> Tested {
    let kit = sandbox()?;
    let past = issued(&Subject { seed: 1, host: HOST, begins: 0, ends: 1_000_000_000 });
    let ahead = issued(&Subject { seed: 1, host: HOST, begins: 4_000_000_000, ends: 4_102_444_800 });
    let mut told = Vec::new();
    for (name, papers) in [("past", past), ("ahead", ahead), ("sound", papers(1))] {
        json(&opened(&kit.home, "127.0.0.1:0", &laid(&kit, name, &papers)?)?)?;
        let status = json(&sift(&kit.home, &["status"])?)?;
        let state = at(&status, "/certificate/state").as_str().unwrap_or_default().to_owned();
        let state = state.split_once(',').map(|(first, _)| first.to_owned()).unwrap_or(state);
        let written = |place| at(&status, place).as_str().unwrap_or_default().to_owned();
        told.push(format!("{} to {}: {state}", written("/certificate/begins"), written("/certificate/ends")));
        quiet(&kit.home)?;
    }
    let wanted = [
        "1970-01-01 00:00:00 UTC to 2001-09-09 01:46:40 UTC: has ended",
        "2096-10-02 07:06:40 UTC to 2100-01-01 00:00:00 UTC: is not valid yet",
        "1970-01-01 00:00:00 UTC to 2100-01-01 00:00:00 UTC: sound",
    ];
    assert_eq!(told, wanted);
    Ok(())
}

#[test]
fn a_replacement_that_does_not_fit_is_told_once_by_the_serving_engine() -> Tested {
    let kit = sandbox()?;
    let laid = laid(&kit, "door", &papers(1))?;
    json(&opened(&kit.home, ANY_PORT, &laid)?)?;
    let served = command(Some(&kit.home), &["serve", "--idle", "300"]);
    let serving = { served }.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn()?;
    crate::rig::waited(|| kit.home.join("door.json").is_file());
    let fresh = laid.key.with_extension("fresh");
    fs::write(&fresh, papers(2).key)?;
    fs::rename(&fresh, &laid.key)?;
    assert_eq!(at(&json(&sift(&kit.home, &["stop"])?)?, "/stopping"), json!(true));
    let said = String::from_utf8(serving.wait_with_output()?.stderr)?;
    let told = format!("sift: `door.key`: {} {OTHER_KEY}; {GOES_ON}", laid.key.display());
    assert_eq!(said.lines().filter(|line| line.starts_with("sift: `door.key`")).collect::<Vec<_>>(), [told]);
    Ok(())
}
