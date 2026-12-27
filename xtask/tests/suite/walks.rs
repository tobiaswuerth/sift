use std::path::PathBuf;

use serde_json::json;
use xtask::grounds::Grounds;
use xtask::guard::{self, UNREAD};

use crate::guard::reserved;

const HERE: &str = "/work/one";

pub(super) fn grounds() -> Grounds {
    Grounds { trees: vec![PathBuf::from(HERE)], temp: PathBuf::from("/temp") }
}

pub(super) fn ran_by(tool: &str, command: &str) -> Option<String> {
    let call = json!({"tool_name": tool, "tool_input": {"command": command}, "agent_id": "agent-1", "cwd": HERE});
    guard::refusal(&grounds(), &call.to_string())
}

fn assert_reserved_by(tool: &str, rows: &[(&str, &str)]) {
    for (command, what) in rows {
        assert_eq!(ran_by(tool, command), Some(reserved(what)), "{command}");
    }
}

fn assert_free_by(tool: &str, commands: &[&str]) {
    for command in commands {
        assert_eq!(ran_by(tool, command), None, "{command}");
    }
}

#[test]
fn a_program_is_known_by_its_name_whatever_leads_to_it() {
    assert_reserved_by(
        "Bash",
        &[
            ("/bin/git push", "git push"),
            ("\\git push", "git push"),
            ("'g'it push", "git push"),
            ("/tools/python.exe -c \"import os; os.system('git push')\"", "git push"),
            ("/tools/python3.12 -c \"import os; os.popen('git push')\"", "git push"),
            ("timeout 5 git push", "git push"),
            ("sudo -u other nice -n 10 git push", "git push"),
            ("env A=1 nohup git push", "git push"),
            ("if true; then git push; fi", "git push"),
            ("! git push", "git push"),
            ("(cd docs; ls) && { git push; }", "git push"),
            ("echo $(git push)", "git push"),
            ("echo \"`git push`\"", "git push"),
            ("git <<EOF push\nx\nEOF", "git push"),
            ("echo \"now $(git push)\"", "git push"),
            ("diff <(git push) docs/a.md", "git push"),
            ("git $'push'", "git push"),
            ("echo $'it\\'s'; git push", "git push"),
        ],
    );
}

#[test]
fn what_a_command_would_write_is_not_judged_before_it_runs() {
    assert_free_by(
        "Bash",
        &[
            "unlink proof/seal",
            "find proof -name '*.txt' -delete",
            "find proof -type f -exec rm {} \\;",
            "find docs -name x -exec cp {} proof/x \\;",
            "find proof -type f | xargs rm -f",
            "echo proof/seal | xargs -I{} rm {}",
            "grep -rl x proof | xargs sed -i s/a/b/",
            "sort -o proof/seal x",
            "sed -n 'w proof/seal' x",
            "sed 's/a/b/w proof/seal' x",
            "sed -i.bak s/a/b/ proof/seal",
            "awk -i inplace '{print}' proof/seal",
            "awk '{print > \"proof/seal\"}' x",
            "dd if=x of=proof/seal",
            "ln notes.md proof/seal",
            "chmod +x hooks/pre-commit",
            "wget https://example.com/AGENTS.md",
            "curl -O https://example.com/AGENTS.md?raw",
            "unzip a.zip -d proof",
            "tar cf proof/a.tar docs",
            "echo x >& proof/seal",
            "echo x &> proof/seal",
            "echo x >| proof/seal",
            "echo x | tee >(cat > proof/seal)",
            "rustfmt xtask/src/lib.rs",
        ],
    );
}

#[test]
fn what_a_command_of_powershell_would_write_is_not_judged_before_it_runs() {
    assert_free_by(
        "PowerShell",
        &[
            "Set-Item proof/seal x",
            "[IO.StreamWriter]::new('proof/seal')",
            "[System.IO.File]::Delete('proof/seal')",
            "[IO.File]::Copy('a', 'proof/seal')",
            "[IO.File]::Move('proof/seal', 'a')",
            "[IO.File]::Open('proof/seal', 'Create')",
            "$null = New-Item proof/x",
            "[void](New-Item proof/x)",
            "$all = @(Remove-Item proof/seal)",
            "Get-ChildItem proof | Where-Object { $_.Length -gt 1 } | Remove-Item",
            "Get-ChildItem docs | ForEach-Object { ri proof/seal }",
            "'proof/seal' | Remove-Item",
            "Rename-Item notes.md AGENTS.md",
            "Rename-Item notes.md -NewName AGENTS.md",
            "New-Item -Path . -Name AGENTS.md",
            "Expand-Archive a.zip proof",
            "Compress-Archive docs -DestinationPath proof/a.zip",
            "Start-Process rm -ArgumentList '-rf proof'",
            "Start-Process ls -RedirectStandardOutput proof/x",
        ],
    );
}

#[test]
fn a_command_over_the_whole_tree_is_not_judged_before_it_runs() {
    assert_free_by(
        "Bash",
        &[
            "rm -rf .",
            "rm -rf /work/one",
            "rm -rf /work/one/",
            "rm -rf *",
            "rm -rf ./*",
            "rm -rf ..",
            "mv /work/one docs",
            "chmod -R u+w .",
            "find . -name '*.new' -delete",
            "rm -rf .claude/worktrees/agent-1",
            "rm -rf .claude/worktrees",
            "rm -rf .claude/worktrees/agent-1/*",
            "cp -r /temp/claude/s/1/scratchpad/proof .",
            "cp -r /temp/claude/s/1/scratchpad/. .",
            "cp -r /temp/claude/s/1/scratchpad/* .",
            "rsync -a /temp/claude/s/1/scratchpad/ .",
            "rsync -a --delete docs .",
            "mv docs/AGENTS.md .",
            "tar xf a.tar",
            "unzip a.zip",
        ],
    );
    assert_free_by("PowerShell", &["Copy-Item docs/AGENTS.md", "robocopy docs . /MIR"]);
    assert_free_by(
        "Bash",
        &[
            "mkdir -p .",
            "cp docs/notes.md .",
            "cp notes.md .claude/worktrees/agent-1/",
            "mv docs/a.md docs/b.md .",
            "cp -r xtask docs",
            "rm -rf target",
            "tar xf a.tar -C target/out",
            "rsync -a xtask/ target/copy",
        ],
    );
}

#[test]
fn a_shell_or_an_interpreter_is_followed_into_the_script_it_is_handed() {
    assert_reserved_by(
        "Bash",
        &[
            ("bash -lc \"git push\"", "git push"),
            ("bash -o pipefail -c 'git push'", "git push"),
            ("bash --norc -c 'git push'", "git push"),
            ("python -c\"import os; os.system('git push')\"", "git push"),
            ("bash <<EOF\ngit push\nEOF", "git push"),
            ("cat <<'EOF' | sh\ngit push\nEOF", "git push"),
            ("bash <<< 'git push'", "git push"),
            ("echo 'git push' | bash", "git push"),
            ("eval \"git push\"", "git push"),
            ("cmd /c \"git push\"", "git push"),
            ("powershell -NoProfile git push", "git push"),
            ("powershell -ExecutionPolicy Bypass -Command \"git push\"", "git push"),
            ("python - <<EOF\nimport os\nos.system('git push')\nEOF", "git push"),
            ("node -e \"require('child_process').execSync('git push')\"", "git push"),
            ("perl -e 'system \"git push\"'", "git push"),
        ],
    );
    assert_reserved_by(
        "PowerShell",
        &[("iex 'git push'", "git push"), ("@'\nimport os\nos.system('git push')\n'@ | python -", "git push")],
    );
    assert_eq!(ran_by("Bash", "powershell -enc abcd"), Some(UNREAD.to_owned()));
    assert_free_by(
        "Bash",
        &[
            "python -c \"print(open('xtask/src/lib.rs').read())\"",
            "python -c \"import sys; sys.stdout.write(open('xtask/src/lib.rs', 'r').read())\"",
            "python tools/count.py xtask",
            "python - <<EOF\nprint(open('proof/seal').read())\nEOF",
            "node -p \"require('fs').readFileSync('proof/seal')\"",
            "bash docs/run.sh proof",
            "powershell -File docs/run.ps1 proof",
            "awk '$3 > 5 {print}' proof/seal",
        ],
    );
    assert_free_by(
        "PowerShell",
        &["[IO.File]::ReadAllText('proof/seal')", "[Console]::WriteLine('xtask')", "[math]::Max(1, 2)"],
    );
}

#[test]
fn a_command_that_writes_elsewhere_is_not_judged_before_it_runs() {
    assert_free_by(
        "Bash",
        &[
            "bash <<EOF\nrm -rf /tmp/out\nEOF",
            "find /tmp/out -delete",
            "find /tmp/out -type f | xargs rm",
            "timeout 5 rm /tmp/out",
            "eval \"rm /tmp/out\"",
            "curl -o /tmp/out https://example.com",
            "tar xf a.tar -C /tmp/out",
            "ls # it's here\nrm /tmp/out",
            "echo \"a \\\" b\"; rm /tmp/out",
            "rm ~/out",
        ],
    );
    assert_free_by(
        "PowerShell",
        &[
            "Remove-Item -Path:/tmp/out",
            "Remove-Item docs/new,/tmp/out",
            "Expand-Archive a.zip -DestinationPath /tmp/out",
            "Get-Process | Export-Csv /tmp/out",
            "iwr https://example.com -OutFile /tmp/out",
            "[IO.File]::WriteAllText('/tmp/out', 'x')",
            "Get-ChildItem /tmp/out | Remove-Item -Recurse",
            "Copy-Item (Join-Path a b) /tmp/out",
            "Write-Output \"a `\" b\"; ri /tmp/out",
        ],
    );
}

#[test]
fn sound_reading_passes_wherever_it_stands_and_whatever_it_names() {
    assert_free_by(
        "Bash",
        &[
            "cd xtask/tests/suite; grep -n fn a.rs 2>/dev/null",
            "cd xtask && grep -n fn src/lib.rs > /dev/null 2>&1",
            "cat xtask/src/lib.rs; mkdir -p /temp/claude/s/1/scratchpad/out",
            "cat proof/seal | tee docs/copy.txt",
            "cp -r xtask/src /temp/claude/s/1/scratchpad/",
            "grep -rn \"git commit\" docs",
            "grep -rn 'rm proof/seal' docs",
            "echo 'git commit' > docs/new.md",
            "rg -n 'a > proof/seal' xtask",
            "find xtask -name '*.rs' -exec grep -l fn {} +",
            "find . -name '*.rs' | xargs wc -l",
            "grep -rl xtask crates | xargs sed -i s/a/b/",
            "sed -n '/foo/,/bar/p' xtask/src/lib.rs",
            "sed -E '/usr/d' xtask/src/lib.rs",
            "tar tf target/a.tar",
            "unzip -l a.zip",
            "wc -l < proof/seal",
            "cat <<'EOF' > docs/new.md\nit's rm proof/seal\nEOF",
            "for tool in git cargo; do which $tool; done",
            "curl -s https://example.com/AGENTS.md",
            "echo a#b; ls -la proof",
            "case $a in x) ls;; esac",
            "",
        ],
    );
    assert_free_by(
        "PowerShell",
        &[
            "Get-Content proof/seal 2>$null",
            "ls `",
            "ri 'pro''of/seal'",
            "Get-ChildItem xtask -Recurse | Where-Object { $_.Name -like '*.rs' } | Select-Object -First 3",
            "Get-ChildItem docs -Filter *.new | Remove-Item",
            "$a = @{ Path = 'proof' }; Get-Item proof",
            "@'\nit's \"here\"\n'@ | Set-Content docs/new.md",
        ],
    );
}

#[test]
fn a_command_that_cannot_be_read_to_its_end_is_refused() {
    let deep = format!("{}ls", "eval ".repeat(40));
    let bracketed = format!("{}ls", "(".repeat(50_000));
    let nested = format!("find {}", "x -exec find ".repeat(5_000));
    for command in ["echo 'open", "echo \"open", "echo $(ls", deep.as_str(), &bracketed, &nested] {
        assert_eq!(ran_by("Bash", command), Some(UNREAD.to_owned()), "{}", command.get(..12).unwrap_or(command));
    }
}

#[test]
fn the_text_of_a_here_document_around_its_substitutions_is_not_taken_for_a_command() {
    assert_free_by("Bash", &["cat <<EOF > docs/new.md\nGIT_DIR=elsewhere\nEOF\ngit status"]);
}
