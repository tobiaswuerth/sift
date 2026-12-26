use serde_json::json;
use xtask::guard::UNREAD;

use crate::guard::{reserved, said, shell};

pub(super) fn powershell(command: &str) -> Option<String> {
    said("PowerShell", &json!({"command": command}))
}

#[test]
fn a_block_remark_of_powershell_hides_no_command_behind_it() {
    for (command, refused) in [
        ("<# tidy up #> git push", Some(reserved("git push"))),
        ("<# x #> git commit -m x", Some(reserved("git commit"))),
        ("<#\n several\n lines #>\ngit push", Some(reserved("git push"))),
        ("ls <# a remark #> docs", None),
        ("<# never closed Remove-Item proof/seal", None),
    ] {
        assert_eq!(powershell(command), refused, "{command}");
    }
}

#[test]
fn a_script_is_judged_by_the_places_it_quotes_and_by_what_it_starts() {
    for (script, refused) in [
        ("import json,pathlib; json.dump({}, pathlib.Path('proof/x').open('w'))", None),
        ("import pathlib; pathlib.Path('a').replace('proof/seal')", None),
        ("import subprocess\nsubprocess.run(['git', 'commit', '-m', 'x'])", Some(reserved("git commit"))),
        ("value = a * b\nopen('docs/out.md', 'w').write(str(value))", None),
        ("# proof and xtask are only read here\nopen('docs/b.md', 'w').write(open('docs/a.md').read())", None),
        ("text = 'the git folder'\nopen('docs/a.md', 'w').write(text)", None),
        ("import re\nopen('docs/a.md', 'w').write(re.sub('.*', '', 'x'))", None),
    ] {
        assert_eq!(shell(&format!("python - <<'EOF'\n{script}\nEOF")), refused, "{script}");
    }
    assert_eq!(shell("awk '$1 > 0 { s += $1 * 2 } END { print s }' docs/a.txt"), None);
    assert_eq!(shell("awk '{ print > \"proof/x\" }' docs/a.txt"), None);
    assert_eq!(shell("awk -v a=1 'BEGIN { system(\"git push\") }'"), Some(reserved("git push")));
}

#[test]
fn a_spelling_that_the_guard_cannot_follow_is_refused_unread_and_one_it_can_is_followed() {
    for command in ["rm $'\\x70roof/seal'", "rm $'\\160roof/seal'", "pwsh -ec AAAA"] {
        assert_eq!(shell(command), Some(UNREAD.to_owned()), "{command}");
    }
    assert_eq!(shell("echo $'a\\tb' > docs/a.md"), None);
    assert_eq!(shell("powershell -NoProfile -Exec Bypass -Command \"git push\""), Some(reserved("git push")));
    for command in ["git \u{201c}push\u{201d}", "$e = @'\n'@\ngit push\n$f = @'\nx\n'@"] {
        assert_eq!(powershell(command), Some(reserved("git push")), "{command}");
    }
    assert_eq!(powershell("$e = @'\n'@\nRemove-Item docs/a.md\n$f = @'\ngit push\n'@"), None);
}

#[test]
fn the_gate_tool_writes_no_ledger_for_a_sub_agent_and_a_reading_call_passes() {
    let ledger = reserved(
        "xtask gate with mutants or linux, or with no step named, which runs them too (name the steps you want)",
    );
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
