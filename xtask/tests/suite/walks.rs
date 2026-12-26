use std::path::PathBuf;

use serde_json::json;
use xtask::grounds::Grounds;
use xtask::guard::{self, UNREAD};

use crate::guard::gate;

const HERE: &str = "/work/one";

pub(super) fn grounds() -> Grounds {
    Grounds { trees: vec![PathBuf::from(HERE)], temp: PathBuf::from("/temp") }
}

pub(super) fn ran_by(tool: &str, command: &str) -> Option<String> {
    let call = json!({"tool_name": tool, "tool_input": {"command": command}, "agent_id": "agent-1", "cwd": HERE});
    guard::refusal(&grounds(), &call.to_string())
}

fn assert_held_by(tool: &str, rows: &[(&str, &str)]) {
    for (command, top) in rows {
        assert_eq!(ran_by(tool, command), Some(gate(top)), "{command}");
    }
}

fn assert_strays_by(tool: &str, rows: &[(&str, &str)]) {
    for (command, word) in rows {
        assert_eq!(ran_by(tool, command), Some(grounds().told(word)), "{command}");
    }
}

fn assert_free_by(tool: &str, commands: &[&str]) {
    for command in commands {
        assert_eq!(ran_by(tool, command), None, "{command}");
    }
}

#[test]
fn a_program_is_known_by_its_name_whatever_leads_to_it() {
    assert_held_by(
        "Bash",
        &[
            ("/bin/rm proof/seal", "proof"),
            ("rm.exe proof/seal", "proof"),
            ("\\rm proof/seal", "proof"),
            ("'r'm proof/seal", "proof"),
            ("/tools/python.exe -c \"open('proof/seal','w')\"", "proof"),
            ("/tools/python3.12 -c \"open('proof/seal', mode='a')\"", "proof"),
            ("timeout 5 rm proof/seal", "proof"),
            ("sudo -u other nice -n 10 rm proof/seal", "proof"),
            ("env A=1 nohup rm proof/seal", "proof"),
            ("if true; then rm proof/seal; fi", "proof"),
            ("! rm proof/seal", "proof"),
            ("(cd docs; ls) && { rm proof/seal; }", "proof"),
            ("echo $(rm proof/seal)", "proof"),
            ("echo \"`rm proof/seal`\"", "proof"),
            ("rm 'pro''of/seal'", "proof"),
            ("rm <<EOF proof/seal\nx\nEOF", "proof"),
            ("echo \"now $(rm proof/seal)\"", "proof"),
            ("diff <(rm proof/seal) docs/a.md", "proof"),
            ("timeout 5 made-up > proof/seal", "proof"),
            ("rm $'proof/seal'", "proof"),
            ("echo $'it\\'s'; rm proof/seal", "proof"),
        ],
    );
}

#[test]
fn a_change_of_folder_is_followed_to_the_place_a_relative_target_names() {
    assert_held_by(
        "Bash",
        &[
            ("pushd proof; echo x > seal", "proof"),
            ("cd -- proof && echo x > seal", "proof"),
            ("cd proof && rm -- -seal", "proof"),
            ("cd docs/../proof && rm seal", "proof"),
            ("cd ..; rm one/proof/seal", "proof"),
            ("rm ../one/proof/seal", "proof"),
            ("cd docs; cd ../proof; rm seal", "proof"),
            ("cd proof; cd ../docs; cd -; rm seal", "proof"),
            ("cd proof; pushd ../docs; popd; rm seal", "proof"),
            ("(cd docs); rm proof/seal", "proof"),
            ("cd $S && rm proof/seal", "proof"),
            ("cd pro* && rm seal", "proof"),
            ("eval 'cd proof'; rm seal", "proof"),
        ],
    );
    assert_held_by(
        "PowerShell",
        &[("Set-Location proof; 'x' > seal", "proof"), ("if ($a) { cd proof }; ri seal", "proof")],
    );
    assert_free_by(
        "Bash",
        &[
            "cd xtask; ls; cd ../docs; rm new.md",
            "(cd proof; ls); rm new.md",
            "bash -c 'cd proof'; rm seal",
            "pushd proof; popd; rm docs/new.md",
            "popd; rm docs/new.md",
        ],
    );
    assert_strays_by("Bash", &[("(cd docs); rm ../out", "../out"), ("cd; rm out", "out")]);
}

#[test]
fn a_gate_path_is_found_under_doubled_slashes_globs_escapes_and_the_folder_of_the_shell() {
    assert_held_by(
        "Bash",
        &[
            ("rm /work/one//proof/seal", "proof"),
            ("rm .//proof//seal", "proof"),
            ("rm pro*/seal", "proof"),
            ("rm pr??f/seal", "proof"),
            ("rm [op]roof/seal", "proof"),
            ("rm {docs,proof}/seal", "proof"),
            ("rm *.toml", "Cargo.toml"),
            ("rm pro\\of/seal", "proof"),
            ("rm $(pwd)/proof/seal", "proof"),
            ("rm `pwd`/proof/seal", "proof"),
            ("rm \"$PWD/proof/seal\"", "proof"),
            ("rm ${PWD}/proof/seal", "proof"),
            ("cd docs; rm $(git rev-parse --show-toplevel)/proof/seal", "proof"),
        ],
    );
    assert_free_by(
        "Bash",
        &[
            "rm docs/*.md",
            "rm *.txt",
            "rm docs/{a,b}.md",
            "rm $(cat list)/proof/seal",
            "rm docs/x[1].md",
            "rm [p]f/seal",
        ],
    );
}

#[test]
fn a_value_joined_to_its_option_is_read_like_one_that_follows() {
    assert_held_by(
        "Bash",
        &[
            ("cp -tproof notes", "proof"),
            ("cp -rt proof notes", "proof"),
            ("mv --target-directory=proof notes", "proof"),
            ("curl -oproof/x https://example.com", "proof"),
            ("curl -sSLo proof/x https://example.com", "proof"),
            ("curl --output=proof/x https://example.com", "proof"),
            ("sort -oproof/seal notes", "proof"),
            ("tar -xf a.tar -Cproof", "proof"),
        ],
    );
    assert_held_by(
        "PowerShell",
        &[
            ("Remove-Item -Path:proof/seal", "proof"),
            ("Copy-Item notes.md -Dest proof", "proof"),
            ("iwr https://example.com -OutFile:proof/x", "proof"),
        ],
    );
}

#[test]
fn every_plain_writer_is_held_by_the_place_it_writes() {
    assert_held_by(
        "Bash",
        &[
            ("unlink proof/seal", "proof"),
            ("find proof -name '*.txt' -delete", "proof"),
            ("find proof -type f -exec rm {} \\;", "proof"),
            ("find docs -name x -exec cp {} proof/x \\;", "proof"),
            ("find proof -type f | xargs rm -f", "proof"),
            ("echo proof/seal | xargs -I{} rm {}", "proof"),
            ("grep -rl x proof | xargs sed -i s/a/b/", "proof"),
            ("sort -o proof/seal x", "proof"),
            ("sed -n 'w proof/seal' x", "proof"),
            ("sed 's/a/b/w proof/seal' x", "proof"),
            ("sed -i.bak s/a/b/ proof/seal", "proof"),
            ("awk -i inplace '{print}' proof/seal", "proof"),
            ("awk '{print > \"proof/seal\"}' x", "proof"),
            ("dd if=x of=proof/seal", "proof"),
            ("ln notes.md proof/seal", "proof"),
            ("chmod +x hooks/pre-commit", "hooks"),
            ("wget https://example.com/AGENTS.md", "AGENTS.md"),
            ("curl -O https://example.com/AGENTS.md?raw", "AGENTS.md"),
            ("unzip a.zip -d proof", "proof"),
            ("tar cf proof/a.tar docs", "proof"),
            ("echo x >& proof/seal", "proof"),
            ("echo x &> proof/seal", "proof"),
            ("echo x >| proof/seal", "proof"),
            ("echo x | tee >(cat > proof/seal)", "proof"),
            ("rustfmt xtask/src/lib.rs", "xtask"),
        ],
    );
}

#[test]
fn every_plain_writer_of_powershell_is_held_by_the_place_it_writes() {
    assert_held_by(
        "PowerShell",
        &[
            ("Set-Item proof/seal x", "proof"),
            ("[IO.StreamWriter]::new('proof/seal')", "proof"),
            ("[System.IO.File]::Delete('proof/seal')", "proof"),
            ("[IO.File]::Copy('a', 'proof/seal')", "proof"),
            ("[IO.File]::Move('proof/seal', 'a')", "proof"),
            ("[IO.File]::Open('proof/seal', 'Create')", "proof"),
            ("$null = New-Item proof/x", "proof"),
            ("[void](New-Item proof/x)", "proof"),
            ("$all = @(Remove-Item proof/seal)", "proof"),
            ("Get-ChildItem proof | Where-Object { $_.Length -gt 1 } | Remove-Item", "proof"),
            ("Get-ChildItem docs | ForEach-Object { ri proof/seal }", "proof"),
            ("'proof/seal' | Remove-Item", "proof"),
            ("Rename-Item notes.md AGENTS.md", "AGENTS.md"),
            ("Rename-Item notes.md -NewName AGENTS.md", "AGENTS.md"),
            ("New-Item -Path . -Name AGENTS.md", "AGENTS.md"),
            ("Expand-Archive a.zip proof", "proof"),
            ("Compress-Archive docs -DestinationPath proof/a.zip", "proof"),
            ("Start-Process rm -ArgumentList '-rf proof'", "proof"),
            ("Start-Process ls -RedirectStandardOutput proof/x", "proof"),
        ],
    );
}

#[test]
fn a_change_of_the_whole_tree_or_a_copy_laid_over_it_is_a_change_of_the_gate() {
    assert_held_by(
        "Bash",
        &[
            ("rm -rf .", "xtask"),
            ("rm -rf /work/one", "xtask"),
            ("rm -rf /work/one/", "xtask"),
            ("rm -rf *", "xtask"),
            ("rm -rf ./*", "xtask"),
            ("rm -rf ..", "xtask"),
            ("mv /work/one docs", "xtask"),
            ("chmod -R u+w .", "xtask"),
            ("find . -name '*.new' -delete", "xtask"),
            ("rm -rf .claude/worktrees/agent-1", "xtask"),
            ("rm -rf .claude/worktrees", ".claude"),
            ("rm -rf .claude/worktrees/agent-1/*", "xtask"),
            ("cp -r /temp/claude/s/1/scratchpad/proof .", "proof"),
            ("cp -r /temp/claude/s/1/scratchpad/. .", "xtask"),
            ("cp -r /temp/claude/s/1/scratchpad/* .", "xtask"),
            ("rsync -a /temp/claude/s/1/scratchpad/ .", "xtask"),
            ("rsync -a --delete docs .", "xtask"),
            ("mv docs/AGENTS.md .", "AGENTS.md"),
            ("tar xf a.tar", "xtask"),
            ("unzip a.zip", "xtask"),
        ],
    );
    assert_held_by("PowerShell", &[("Copy-Item docs/AGENTS.md", "AGENTS.md"), ("robocopy docs . /MIR", "xtask")]);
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
    assert_held_by(
        "Bash",
        &[
            ("bash -lc \"rm proof/seal\"", "proof"),
            ("bash -o pipefail -c 'rm proof/seal'", "proof"),
            ("bash --norc -c 'rm proof/seal'", "proof"),
            ("python -c\"open('proof/seal','w')\"", "proof"),
            ("bash <<EOF\nrm proof/seal\nEOF", "proof"),
            ("cat <<'EOF' | sh\nrm proof/seal\nEOF", "proof"),
            ("bash <<< 'rm proof/seal'", "proof"),
            ("echo 'rm proof/seal' | bash", "proof"),
            ("eval \"rm proof/seal\"", "proof"),
            ("cmd /c \"del proof\\seal\"", "proof"),
            ("powershell -NoProfile Remove-Item proof/seal", "proof"),
            ("powershell -ExecutionPolicy Bypass -Command \"ri proof/seal\"", "proof"),
            ("python - <<EOF\nimport os\nos.remove('proof/seal')\nEOF", "proof"),
            ("node -e \"require('fs').writeFileSync('proof/seal', '')\"", "proof"),
            ("perl -e 'unlink \"proof/seal\"'", "proof"),
        ],
    );
    assert_held_by(
        "PowerShell",
        &[("iex 'ri proof/seal'", "proof"), ("@'\nimport os\nos.remove('proof/seal')\n'@ | python -", "proof")],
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
fn writes_outside_the_repository_are_refused_in_every_plain_form() {
    assert_strays_by(
        "Bash",
        &[
            ("bash <<EOF\nrm -rf /tmp/out\nEOF", "/tmp/out"),
            ("find /tmp/out -delete", "/tmp/out"),
            ("find /tmp/out -type f | xargs rm", "/tmp/out"),
            ("timeout 5 rm /tmp/out", "/tmp/out"),
            ("eval \"rm /tmp/out\"", "/tmp/out"),
            ("curl -o /tmp/out https://example.com", "/tmp/out"),
            ("tar xf a.tar -C /tmp/out", "/tmp/out"),
            ("ls # it's here\nrm /tmp/out", "/tmp/out"),
            ("echo \"a \\\" b\"; rm /tmp/out", "/tmp/out"),
            ("rm ~/out", "~/out"),
        ],
    );
    assert_strays_by(
        "PowerShell",
        &[
            ("Remove-Item -Path:/tmp/out", "/tmp/out"),
            ("Remove-Item docs/new,/tmp/out", "/tmp/out"),
            ("Expand-Archive a.zip -DestinationPath /tmp/out", "/tmp/out"),
            ("Get-Process | Export-Csv /tmp/out", "/tmp/out"),
            ("iwr https://example.com -OutFile /tmp/out", "/tmp/out"),
            ("[IO.File]::WriteAllText('/tmp/out', 'x')", "/tmp/out"),
            ("Get-ChildItem /tmp/out | Remove-Item -Recurse", "/tmp/out"),
            ("Copy-Item (Join-Path a b) /tmp/out", "/tmp/out"),
            ("Write-Output \"a `\" b\"; ri /tmp/out", "/tmp/out"),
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
