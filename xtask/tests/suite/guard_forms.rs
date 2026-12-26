use serde_json::json;
use xtask::guard::UNREAD;

use crate::guard::{gate, reserved, said, shell};

pub(super) fn powershell(command: &str) -> Option<String> {
    said("PowerShell", &json!({"command": command}))
}

#[test]
fn a_block_remark_of_powershell_hides_no_command_behind_it() {
    for (command, refused) in [
        ("<# tidy up #> Remove-Item proof/ledger/core.txt", Some(gate("proof"))),
        ("<# x #> git commit -m x", Some(reserved("git commit"))),
        ("<#\n several\n lines #>\nRemove-Item proof/seal", Some(gate("proof"))),
        ("ls <# a remark #> docs", None),
        ("<# never closed Remove-Item proof/seal", None),
    ] {
        assert_eq!(powershell(command), refused, "{command}");
    }
}

#[test]
fn an_editor_in_place_is_judged_by_its_files_however_its_script_is_given() {
    for (command, top) in [
        ("sed -i 's/a/b/' proof/ledger/core.txt", "proof"),
        ("sed -i 's/a/b/' docs/a.md xtask/src/lib.rs", "xtask"),
        ("sed -i --expression='s/a/b/' proof/seal", "proof"),
        ("sed -i -es/a/b/ proof/seal", "proof"),
        ("perl -pi -e's/a/b/' proof/seal", "proof"),
        ("gawk -i inplace '{ print }' proof/seal", "proof"),
    ] {
        assert_eq!(shell(command), Some(gate(top)), "{command}");
    }
    for command in ["sed -i 's/a/b/' docs/a.md", "sed 's/a/b/' proof/seal", "awk -i other.awk '{ print }' docs/a.md"] {
        assert_eq!(shell(command), None, "{command}");
    }
}

#[test]
fn a_writer_is_judged_by_every_path_it_names_and_by_none_that_is_its_value() {
    for (command, top) in [
        ("Set-Content -Value 'a','b' -Path proof/seal", "proof"),
        ("Clear-Content docs/a.md, proof/seal", "proof"),
        ("Set-Content docs/a.md,proof/seal x", "proof"),
        ("Set-Content -Confirm:$false -Path proof/seal -Value x", "proof"),
    ] {
        assert_eq!(powershell(command), Some(gate(top)), "{command}");
    }
    for (command, top) in [
        ("zip proof/a.zip docs/a.md", "proof"),
        ("patch -i a.diff xtask/src/lib.rs", "xtask"),
        ("install -d proof/x", "proof"),
        ("chmod --reference=a hooks/pre-commit", "hooks"),
        ("chmod +x hooks/pre-commit", "hooks"),
        ("wsl rm -rf proof", "proof"),
    ] {
        assert_eq!(shell(command), Some(gate(top)), "{command}");
    }
    let whole = xtask::seal::SEALED.first().copied().unwrap_or_default();
    assert_eq!(shell("patch -p1 < docs/x.patch"), Some(gate(whole)));
    for command in ["Set-Content docs/a.md -Value 'proof/seal'", "Add-Content -Path docs/a.md -Value x -Confirm:$false"]
    {
        assert_eq!(powershell(command), None, "{command}");
    }
    for command in [
        "zip docs/a.zip proof/seal",
        "patch docs/a.md a.diff",
        "install -d docs/x",
        "chmod +x docs/run.sh",
        "wsl ls proof",
    ] {
        assert_eq!(shell(command), None, "{command}");
    }
}

#[test]
fn a_script_is_judged_by_the_places_it_quotes_and_by_what_it_starts() {
    for (script, refused) in [
        ("import json,pathlib; json.dump({}, pathlib.Path('proof/x').open('w'))", Some(gate("proof"))),
        ("import pathlib; pathlib.Path('a').replace('proof/seal')", Some(gate("proof"))),
        ("import subprocess\nsubprocess.run(['git', 'commit', '-m', 'x'])", Some(reserved("git commit"))),
        ("value = a * b\nopen('docs/out.md', 'w').write(str(value))", None),
        ("# proof and xtask are only read here\nopen('docs/b.md', 'w').write(open('docs/a.md').read())", None),
        ("text = 'the git folder'\nopen('docs/a.md', 'w').write(text)", None),
        ("import re\nopen('docs/a.md', 'w').write(re.sub('.*', '', 'x'))", None),
    ] {
        assert_eq!(shell(&format!("python - <<'EOF'\n{script}\nEOF")), refused, "{script}");
    }
    assert_eq!(shell("awk '$1 > 0 { s += $1 * 2 } END { print s }' docs/a.txt"), None);
    assert_eq!(shell("awk '{ print > \"proof/x\" }' docs/a.txt"), Some(gate("proof")));
}

#[test]
fn a_spelling_that_the_guard_cannot_follow_is_refused_unread_and_one_it_can_is_followed() {
    for command in ["rm pro{o..o}f/seal", "rm $'\\x70roof/seal'", "rm $'\\160roof/seal'", "pwsh -ec AAAA"] {
        assert_eq!(shell(command), Some(UNREAD.to_owned()), "{command}");
    }
    assert_eq!(shell("echo $'a\\tb' > docs/a.md"), None);
    assert_eq!(shell("powershell -NoProfile -Exec Bypass -Command \"ri proof/seal\""), Some(gate("proof")));
    for command in ["Remove-Item \u{201c}proof/seal\u{201d}", "$e = @'\n'@\nRemove-Item proof/seal\n$f = @'\nx\n'@"] {
        assert_eq!(powershell(command), Some(gate("proof")), "{command}");
    }
    assert_eq!(powershell("$e = @'\n'@\nRemove-Item docs/a.md\n$f = @'\nrm proof/seal\n'@"), None);
}

#[test]
fn the_gate_tool_writes_no_ledger_for_a_sub_agent_and_a_reading_call_passes() {
    let ledger = reserved("xtask gate with a step that writes the ledger");
    for (command, refused) in [
        ("cargo xtask gate mutants", Some(ledger.clone())),
        ("cargo xtask gate", Some(ledger.clone())),
        ("cargo xtask gate tests linux", Some(ledger)),
        ("cargo xtask mutants windows", Some(reserved("xtask mutants"))),
        ("cargo xtask gate structure layout", None),
        ("gh api -X GET search/issues -f q=x", None),
        ("gh api --method GET repos/o/r/issues", None),
        ("gh api -XGET repos/o/r/issues -f state=open", None),
        ("gh api --method=get repos/o/r/issues", None),
        ("gh api repos/o/r", None),
        ("gh api -X POST repos/o/r/issues -f title=x", Some(reserved("gh api"))),
        ("gh api repos/o/r/issues -f title=x", Some(reserved("gh api"))),
        ("gh api -X GET repos/o/r --input body.json", Some(reserved("gh api"))),
        ("gh api -X GET repos/o/r -H X-HTTP-Method-Override:DELETE", Some(reserved("gh api"))),
        ("git reflog -n 5", None),
        ("git reflog HEAD", None),
        ("git reflog expire --all", Some(reserved("git reflog"))),
    ] {
        assert_eq!(shell(command), refused, "{command}");
    }
}
