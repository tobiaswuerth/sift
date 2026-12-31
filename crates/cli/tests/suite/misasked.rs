use std::fs;
use std::io::PipeWriter;

use serde_json::json;

use crate::rig::{Sandbox, Tested, at, command, hits, json, led, refused, sandbox, sift, text};

fn assert_refused_and_nothing_changed(kit: &Sandbox, arguments: &[&str]) -> Tested {
    let before = fs::read_to_string(kit.home.join("sift.toml")).ok();
    assert_eq!(sift(&kit.home, arguments)?.status.code(), Some(2), "{arguments:?}");
    assert_eq!(fs::read_to_string(kit.home.join("sift.toml")).ok(), before, "{arguments:?}");
    Ok(())
}

#[test]
fn a_command_that_would_clear_a_setting_wants_to_be_told_so() -> Tested {
    let kit = sandbox()?;
    let given = "secret@127.0.0.1:7777";
    for arguments in [
        ["reader"].as_slice(),
        &["reader", "--worker", given],
        &["door"],
        &["door", "127.0.0.1:7461", "--off"],
        &["add", "notes", "notes", "--as", "other"],
        &["add", "notes", "notes", "--token", "t"],
    ] {
        assert_refused_and_nothing_changed(&kit, arguments)?;
    }
    Ok(())
}

#[test]
fn a_remote_collection_with_a_value_the_settings_cannot_hold_is_refused_and_the_home_stays_usable() -> Tested {
    let kit = sandbox()?;
    let far = ["add", "far", "--remote", "127.0.0.1:7461"];
    let refusal = |more: &[&str]| -> Result<String, Box<dyn std::error::Error>> {
        let (code, said) = refused(&sift(&kit.home, &[far.as_slice(), more].concat())?);
        assert_eq!(code, Some(1), "{said}");
        Ok(said)
    };
    assert_eq!(
        refusal(&["--token", ""])?,
        "sift: `--token` is empty: give the token that the other sift printed when it was made"
    );
    let named = refusal(&["--token", "t", "--as", "two words"])?;
    assert!(named.starts_with("sift: `two words` cannot name a collection"), "{named}");
    assert_eq!(at(&json(&sift(&kit.home, &["collections"])?)?, "/collections"), json!([]));
    Ok(())
}

#[test]
fn an_address_is_a_host_and_a_port_and_nothing_around_them() -> Tested {
    let kit = sandbox()?;
    for address in
        ["http://sift.example:7461", "sift example:7461", "a:b:7461", "sift.example:7461/x", "::1:7461", ":7461"]
    {
        let (code, said) = refused(&sift(&kit.home, &["add", "far", "--remote", address, "--token", "t"])?);
        let wanted = format!("sift: `{address}` is no address: write HOST:PORT, as 127.0.0.1:7461");
        assert!(said.starts_with(&wanted), "{said}");
        assert_eq!(code, Some(1));
    }
    let (_, hidden) = refused(&sift(&kit.home, &["add", "far", "--remote", "s3cret@far:7461", "--token", "t"])?);
    assert!(hidden.starts_with("sift: `redacted@far:7461` is no address: ") && !hidden.contains("s3cret"), "{hidden}");
    let (_, portless) = refused(&sift(&kit.home, &["add", "far", "--remote", "sift.example:0", "--token", "t"])?);
    assert!(portless.starts_with("sift: `sift.example:0` names the port 0, at which nobody answers: "), "{portless}");
    for address in ["sift.example:7461", "[2001:db8::1]:7461"] {
        let name = if address.starts_with('[') { "numbered" } else { "named" };
        let added = json(&sift(&kit.home, &["add", name, "--remote", address, "--token", "t"])?)?;
        assert_eq!(at(&added, "/source"), json!(format!("{name} at {address}")));
        assert_eq!(at(&added, "/next"), json!(format!("{} collections", led(&kit.home))));
    }
    Ok(())
}

#[test]
fn a_word_to_leave_out_is_written_as_the_help_says() -> Tested {
    let kit = sandbox()?;
    fs::write(kit.notes.join("island.md"), "# Island\n\namber reef -- a shoal\n")?;
    sift(&kit.home, &["add", "notes", &text(&kit.notes)])?;
    sift(&kit.home, &["sync"])?;
    let found = |arguments: &[&str]| -> Result<Vec<String>, Box<dyn std::error::Error>> {
        let found = hits(&json(&sift(&kit.home, &[["search"].as_slice(), arguments].concat())?)?);
        Ok(found.iter().map(|at| at.split(':').next().unwrap_or_default().to_owned()).collect())
    };
    let mut both = found(&["amber"])?;
    both.sort_unstable();
    assert_eq!(both, ["notes/harbor.md", "notes/island.md"]);
    for without in [
        ["amber -harbor"].as_slice(),
        &["--compact", "--", "amber", "-harbor"],
        &["--", "-harbor amber"],
        &["nothing", "--also", "-harbor amber"],
    ] {
        assert_eq!(found(without)?, ["notes/island.md"], "{without:?}");
    }
    let read = json(&sift(&kit.home, &["read", "notes/island.md", "--find", "-- a shoal"])?)?;
    assert_eq!(at(&read, "/documents/0/text"), json!("3: amber reef -- a shoal"));
    Ok(())
}

fn unread() -> std::io::Result<PipeWriter> {
    let (reader, writer) = std::io::pipe()?;
    drop(reader);
    Ok(writer)
}

#[test]
fn an_answer_whose_reader_went_away_ends_the_program_quietly() -> Tested {
    let kit = sandbox()?;
    let asked = command(Some(&kit.home), &["collections"]).stdout(unread()?).output()?;
    assert_eq!((asked.stderr.as_slice(), asked.status.code()), (b"".as_slice(), Some(0)));
    Ok(())
}

#[test]
fn a_token_whose_text_nobody_could_read_is_no_success() -> Tested {
    let kit = sandbox()?;
    sift(&kit.home, &["add", "notes", &text(&kit.notes)])?;
    let minted = command(Some(&kit.home), &["token", "add", "ci", "notes"]).stdout(unread()?).output()?;
    let (code, said) = refused(&minted);
    let untold = "sift: the token was made, and its text, which is shown once only, could not be written: withdraw it and \
                  make another (";
    assert!(said.starts_with(untold), "{said}");
    assert_eq!(code, Some(1));
    Ok(())
}

#[cfg(unix)]
#[test]
fn a_folder_whose_name_is_no_text_is_refused_and_the_settings_stay() -> Tested {
    use std::os::unix::ffi::OsStringExt;
    let kit = sandbox()?;
    let folder = kit.root.join(std::ffi::OsString::from_vec(b"notes-\xff".to_vec()));
    fs::create_dir(&folder)?;
    let added = command(Some(&kit.home), &["add", "notes"]).arg(&folder).output()?;
    let said = "sift: the name of the folder is no Unicode, and sift could not write it down: give another folder";
    assert_eq!(refused(&added), (Some(1), said.to_owned()));
    assert_eq!(at(&json(&sift(&kit.home, &["collections"])?)?, "/collections"), json!([]));
    Ok(())
}

#[test]
fn a_reason_shows_no_sign_that_could_steer_the_terminal() -> Tested {
    let kit = sandbox()?;
    let steering = "clear\u{1b}[2J\rme\u{9b}2J\r\nnext\tpart";
    let (code, said) = refused(&sift(&kit.home, &["add", "far", "--remote", steering, "--token", "t"])?);
    assert_eq!(code, Some(1));
    assert!(said.starts_with("sift: `clear\u{fffd}[2J\u{fffd}me\u{fffd}2J\nnext\tpart` is no address: "), "{said:?}");
    Ok(())
}

#[test]
fn a_command_or_a_flag_that_sift_no_longer_has_is_refused_by_its_name_and_nothing_changes() -> Tested {
    let kit = sandbox()?;
    for (arguments, gone) in [
        (["model", "folder"].as_slice(), "subcommand 'model'"),
        (&["model", "--none"], "subcommand 'model'"),
        (&["ranker", "folder"], "subcommand 'ranker'"),
        (&["ranker", "--none"], "subcommand 'ranker'"),
        (&["config"], "subcommand 'config'"),
        (&["token", "remove", "reader"], "subcommand 'remove'"),
        (&["reader", "--none"], "argument '--none'"),
        (&["reader", "folder", "--builder", "trtexec"], "argument '--builder'"),
        (&["sync", "--wait", "words"], "argument '--wait'"),
        (&["search", "amber", "--timed"], "argument '--timed'"),
        (&["add", "notes", "folder", "--dimensions", "512"], "argument '--dimensions'"),
        (&["setup", "--defaults"], "argument '--defaults'"),
        (&["setup", "--check"], "argument '--check'"),
        (&["agent", "--packages", "folder"], "argument '--packages'"),
        (&["token", "add", "reader", "--collection", "notes"], "argument '--collection'"),
        (&["token", "add", "reader", "--in", "notes"], "argument '--in'"),
        (&["token", "add", "reader", "--collections", "notes"], "argument '--collections'"),
    ] {
        assert_refused_and_nothing_changed(&kit, arguments)?;
        let (_, said) = refused(&sift(&kit.home, arguments)?);
        let kind = if gone.starts_with("subcommand") { "unrecognized" } else { "unexpected" };
        assert!(said.contains(&format!("{kind} {gone}")), "{arguments:?}: {said}");
    }
    Ok(())
}
