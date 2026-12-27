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

#[test]
fn what_stands_before_a_program_is_passed_over_to_reach_it() {
    let pushed = Some(reserved("git push"));
    for command in [
        "MY_VAR=1 bash -c 'git push'",
        "$env:A=bash -c 'git push'",
        "[x] bash -c 'git push'",
        "$RUNNER echo git push",
        "sudo -u build bash -c 'git push'",
        "sudo /usr/bin/bash -c 'git push'",
        "sudo C:/tools/bash.exe -c 'git push'",
    ] {
        assert_eq!(shell(command), pushed, "{command}");
    }
    assert_eq!(shell("[] bash -c 'git push'"), None);
    assert_eq!(shell("sudo -n git-commit -m x"), Some(reserved("git commit")));
}

#[test]
fn a_document_whose_mark_begins_with_an_underscore_is_a_document_and_holds_no_commands() {
    assert_eq!(shell("cat <<_END\ngit push\n_END"), None);
    assert_eq!(shell("cat <<_END\ntext\n_END\ngit push"), Some(reserved("git push")));
}

#[test]
fn only_a_name_or_a_cast_is_passed_over_and_an_option_takes_the_path_after_it_only_when_it_is_no_program() {
    let pushed = Some(reserved("git push"));
    for (command, refused) in [
        ("a.b=1 bash -c 'git push'", None),
        ("[x]y bash -c 'git push'", None),
        ("sudo -u /srv/build bash -c 'git push'", pushed.clone()),
        ("sudo -n /usr/bin/bash -c 'git push'", pushed),
    ] {
        assert_eq!(shell(command), refused, "{command}");
    }
}

#[test]
fn a_redirect_takes_its_file_and_descriptor_alone_and_leaves_the_command_around_it() {
    for command in [
        "git 2>errors.log push",
        "git push>errors.log",
        "cat < input\ngit push\ninput",
        "git >|out.log push",
        "git >&out.log push",
    ] {
        assert_eq!(shell(command), Some(reserved("git push")), "{command}");
    }
    assert_eq!(powershell("Get-ChildItem 2>&1# don't follow"), None);
}

#[test]
fn a_variable_in_braces_stays_one_word_of_its_command() {
    assert_eq!(powershell("gh api repos/o/${name} -f title=x"), Some(reserved("gh api")));
}

#[test]
fn a_brace_that_lists_words_is_judged_by_the_words_bash_makes_of_it() {
    for (command, refused) in [
        ("{git,push} origin x", Some(reserved("git push"))),
        ("{gh,pr} merge 1", Some(reserved("gh pr merge"))),
        ("git {push,origin} x", Some(reserved("git push"))),
        ("{,git} push", Some(reserved("git push"))),
        ("{g,x}it push", Some(reserved("git xit"))),
        ("{\"git\",'push'} x", Some(reserved("git push"))),
        ("{{git,push},x}", Some(reserved("git push"))),
        ("git pu{sh,ll}", Some(reserved("git push"))),
        ("{env,A=${B,,},git,push}", Some(reserved("git push"))),
        ("bash -c '{git,push} x'", Some(reserved("git push"))),
        ("{a{git,push}", None),
        ("'{git,push}' x", None),
        ("\\{git,push} x", None),
        ("${git,push} x", None),
        ("cp docs/a.md{,.bak} && mkdir -p docs/{a,b}/{c,d}", None),
        ("git log --format={a,b} HEAD@{1}", None),
        ("find . -name '*.{rs,md}' && echo {} {1..3} {a} ${B:-{c,d}}", None),
        ("cat <<< {git,push}", None),
    ] {
        assert_eq!(shell(command), refused, "{command}");
    }
    assert_eq!(powershell("{git,push} x"), None);
    let doubled = |times: usize| format!("echo {}", "{a,b}".repeat(times));
    assert_eq!([9, 10].map(|times| shell(&doubled(times))), [None, Some(UNREAD.to_owned())]);
    let long = |commas: usize| format!("echo {{{}}}", "a,".repeat(commas));
    assert_eq!([254, 255].map(|commas| shell(&long(commas))), [None, Some(UNREAD.to_owned())]);
}

#[test]
fn a_brace_lists_words_only_with_a_comma_and_no_dollar_and_leaves_no_empty_word_of_its_own() {
    for (command, refused) in [
        ("{git} push x", None),
        ("git {push,pull,", Some(reserved("git {push,pull,"))),
        ("git {,push} x", Some(reserved("git push"))),
        ("git -C '' push x", Some(reserved("git push"))),
    ] {
        assert_eq!(shell(command), refused, "{command}");
    }
    assert_eq!(shell(&format!("echo {}", "${a,b}".repeat(10))), None);
    let thousand = format!("echo {}", "{0,1,2,3,4,5,6,7,8,9}".repeat(3));
    assert_eq!(shell(&thousand), None);
}
