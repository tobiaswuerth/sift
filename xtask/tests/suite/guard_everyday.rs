use crate::guard::{ROOT, assert_answers, free, kept, shell};
use crate::guard_forms::powershell;

#[test]
fn the_text_that_sed_inserts_runs_on_while_a_line_ends_in_a_backslash() {
    let rows = [
        ("sed -i '10a\\\n    let x = 1;' crates/store/src/a.rs", free()),
        ("sed -i '10i\\\n} else {\\\n    enum A {}' crates/store/src/a.rs", free()),
        ("sed -i '10a\\    let x = 1;' crates/store/src/a.rs", free()),
        ("sed -i '3c\\\nnew text\\\nw proof/seal' crates/store/src/a.rs", free()),
        ("sed -i '10a\\\ntext\nw proof/seal' crates/store/src/a.rs", free()),
        ("sed -i '10a\\\n    let x = 1;' proof/seal", free()),
    ];
    assert_answers(shell, &rows);
}

#[test]
fn a_search_that_reads_a_pipe_adds_no_folder_of_its_own() {
    let rows = [
        ("rg -l foo crates | grep -v tests | xargs sed -i 's/foo/bar/g'", free()),
        ("find crates -name '*.new' | grep store | xargs rm", free()),
        ("sed -i s/a/b/ $(rg -l foo crates | grep -v tests)", free()),
        ("rg -l foo crates | rg -v tests | xargs sed -i s/a/b/", free()),
        ("rg -l foo | grep -v tests | xargs sed -i s/a/b/", free()),
        ("ls docs | grep -rl foo | xargs sed -i s/a/b/", free()),
        ("ls docs | grep --recursive -l foo | xargs sed -i s/a/b/", free()),
    ];
    assert_answers(shell, &rows);
}

#[test]
fn what_an_option_of_a_search_takes_is_no_folder_and_a_pattern_without_one_is_the_whole_folder() {
    let rows = [
        ("rg -l foo -t rust | xargs sed -i 's/foo/bar/g'", free()),
        ("rg -l foo -g '*.rs' | xargs sed -i 's/foo/bar/g'", free()),
        ("grep -rl foo --include='*.rs' | xargs sed -i 's/foo/bar/g'", free()),
        ("grep -rl foo --include '*.rs' | xargs sed -i s/a/b/", free()),
        ("rg -l -e foo | xargs sed -i s/a/b/", free()),
        ("git grep -l foo -- '*.rs' | xargs sed -i 's/foo/bar/g'", free()),
        ("git ls-files '*.rs' | xargs sed -i 's/foo/bar/g'", free()),
        ("git ls-files ':(glob)docs/**' | xargs sed -i s/a/b/", free()),
        ("grep -rl foo docs --include='*.md' | xargs sed -i 's/foo/bar/'", free()),
        ("rg -l foo docs -g '*.md' | xargs sed -i s/a/b/", free()),
        ("rg -l -e foo docs | xargs sed -i s/a/b/", free()),
        ("grep -rl -e foo -e bar crates | xargs sed -i s/a/b/", free()),
        ("git ls-files 'docs/*.md' | xargs sed -i s/a/b/", free()),
    ];
    assert_answers(shell, &rows);
}

fn python(body: &str) -> String {
    format!("python - <<'EOF'\nimport glob, os, pathlib, subprocess\n{body}\nEOF")
}

#[test]
fn a_script_that_walks_is_held_to_the_places_it_names() {
    let rows = [
        ("[print(p) for p in pathlib.Path('.').rglob('*.rs') if 'write' in p.read_text()]", free()),
        ("for top, dirs, files in os.walk('.'):\n    dirs.remove('target')\n    print(files)", free()),
        ("for p in pathlib.Path('.').rglob('*.rs'):\n    print(p)", free()),
        (
            "base = pathlib.Path('crates/core/src')\nfor p in base.glob('*.rs'):\n    name = \
             p.name.split('.')[0]\n    p.write_text(p.read_text().replace('old', name))",
            free(),
        ),
        (
            "found = [str(p) for p in pathlib.Path('.').rglob('*.rs')]\nopen('target/long.txt', \
             'w').write(str(len(found)))",
            free(),
        ),
        ("for p in pathlib.Path('crates/store').rglob('*.rs'):\n    p.write_text('')", free()),
        ("for f in glob.glob('docs/**/*.md', recursive=True):\n    open(f, 'w').write('')", free()),
        ("for p in pathlib.Path('proof/ledger').rglob('*.txt'):\n    p.write_text('')", free()),
        ("for top, folders, files in os.walk('xtask'):\n    [os.remove(os.path.join(top, f)) for f in files]", free()),
    ];
    for (body, answer) in rows {
        assert_eq!(shell(&python(body)).unwrap_or_default(), answer, "{body}");
    }
}

#[test]
fn what_a_script_walks_from_the_folder_it_stands_in_is_beyond_the_guard() {
    let rows = [
        "for p in pathlib.Path('.').rglob('*.rs'):\n    p.write_text(p.read_text().replace('foo', 'bar'))",
        "for f in glob.glob('**/*.rs', recursive=True):\n    open(f, 'w').write('')",
        "for top, folders, files in os.walk('.'):\n    [open(os.path.join(top, f), 'w') for f in files]",
    ];
    for body in rows {
        assert_eq!(shell(&python(body)).unwrap_or_default(), free(), "{body}");
    }
}

#[test]
fn a_script_in_a_worktree_of_its_own_is_judged_by_the_places_it_names_and_not_by_the_signs_in_its_texts() {
    let own = "p = pathlib.Path('crates/sync/tests/suite/a.rs')";
    let root = format!("{ROOT}/.claude/worktrees/agent-1");
    let rows = [
        (
            format!("{own}\np.write_text(p.read_text().replace('Rig {{ room, .. }}', 'Rig {{ room, held, .. }}'))"),
            free(),
        ),
        (format!("{own}\np.write_text(p.read_text().replace('&names[..]', '&names[1..]'))"), free()),
        (format!("{own}\nname = p.name.split('.')[0]\np.write_text(name)"), free()),
        (format!("{own}\np.write_text(p.read_text().replace('Vec<T>', 'Vec<T>: Clone'))"), free()),
        (format!("{own}\np.write_text(f\"{{p.name}}: {{len(p.read_text())}}\")"), free()),
        (format!("{own}\nprint('changed :', p.write_text('done)...'))"), free()),
        (format!("base = pathlib.Path('{root}')\n(base / 'crates/core/src/a.rs').write_text('')"), free()),
        (format!("os.chdir('{root}')\npathlib.Path('crates/core/src/a.rs').write_text('')"), free()),
        (format!("base = pathlib.Path('{root}')\n(base / 'xtask/src/lib.rs').write_text('')"), free()),
        ("pathlib.Path('xtask/src/lib.rs').write_text('.. ')".to_owned(), free()),
        ("pathlib.Path('../../settings.local.json').write_text('')".to_owned(), free()),
        ("pathlib.Path('../agent-2/docs/a.md').write_text('')".to_owned(), free()),
    ];
    for (body, answer) in rows {
        let command = format!("cd .claude/worktrees/agent-1 && {}", python(&body));
        assert_eq!(shell(&command).unwrap_or_default(), answer, "{body}");
    }
}

#[test]
fn a_program_that_a_script_starts_from_a_list_is_read_word_by_word() {
    let rows = [
        (python("subprocess.run(['rg', '-n', 'fn open(', 'crates'])"), free()),
        (python("subprocess.run(['grep', '-n', \"it's\", 'docs/a.md'], check=True)"), free()),
        (python("subprocess.run(('sed', '-i', 's/a/b/', 'proof/seal'))"), free()),
        (python("subprocess.run(['git', 'commit', '-m', 'fn open('])"), kept("git commit")),
        (python("subprocess.run('git commit -m x', shell=True)"), kept("git commit")),
        (python("subprocess.run('rg -n open crates', shell=True)"), free()),
    ];
    for (command, answer) in rows {
        assert_eq!(shell(&command).unwrap_or_default(), answer, "{command}");
    }
}

#[test]
fn a_word_of_a_started_program_that_is_no_string_is_read_as_one_that_nobody_knows() {
    let git =
        "def git(*words):\n    return subprocess.run(['git', *words], capture_output=True, encoding='utf-8').stdout";
    let gate = "xtask gate with mutants or linux, or with no step named, which runs them too (name the steps you want)";
    let rows = [
        ("subprocess.run(['git', '-C', root, 'show', 'HEAD:docs/scope.md'])", free()),
        ("subprocess.run(['git', '-C', str(root / 'sub'), 'log', '-n', str(5)], text=True)", free()),
        ("subprocess.run(['git', '-C', root, 'log', '--oneline'], encoding='utf-8')\nprint('done')", free()),
        ("subprocess.run(['git', *words])\nopen('a.md', encoding='utf-8')", free()),
        ("subprocess.run(['git', 'branch'])\nprint('done')", free()),
        ("subprocess.run(['git', 'branch'], encoding='utf-8')", free()),
        ("subprocess.run(['git'] + words, encoding='utf-8')", free()),
        ("subprocess.run(['git', '-C', root, 'push'])", kept("git push")),
        ("subprocess.run(['git', '-C', root, 'commit', '-m', text])", kept("git commit")),
        ("subprocess.run(['git', '-C', str(root / 'sub'), 'push'])", kept("git push")),
        ("subprocess.run(['git', *options, 'push'])", kept("git push")),
        ("subprocess.run(['git', 'status' if dry else word, 'push'])", kept("git push")),
        ("subprocess.run(['git', word or 'status', 'push'])", kept("git push")),
        ("subprocess.run(['git', '-C', 'a # b', 'push'])", kept("git push")),
        ("subprocess.run(['git', '-C', root] + ['push'])", kept("git push")),
        ("subprocess.run([\n    'git',  # don't (ask\n    'push'  # now\n])", kept("git push")),
        ("subprocess.run([f'git', '-C', f'{root}', r\"push\"])", kept("git push")),
        ("subprocess.run(['cargo', 'xtask', 'gate', step])", free()),
        ("subprocess.run(['cargo', 'xtask', 'gate', *steps], check=True)", free()),
        ("subprocess.run(['cargo', 'xtask', 'gate', step, 'mutants'])", kept(gate)),
        ("subprocess.run(['cargo', 'xtask', 'gate'])", kept(gate)),
        ("subprocess.run(['cargo', *options, 'xtask', 'gate'])", kept(gate)),
        ("subprocess.run(['cargo', 'xtask', *options, 'seal'])", kept("xtask seal")),
        ("subprocess.run(['bash', *options, '-c', 'git push'])", kept("git push")),
        ("subprocess.run(['git', 'remote', *options])", free()),
        ("subprocess.run(['cargo', 'xtask', 'gate', 'structure'], encoding='utf-8')", free()),
        ("command = ['git', 'push']\nsubprocess.run(['git', 'status'])\nsubprocess.run(command)", kept("git push")),
        ("tool = 'git'\nsubprocess.run([tool, 'push'])", kept("git push")),
    ];
    for (body, answer) in rows {
        assert_eq!(shell(&python(body)).unwrap_or_default(), answer, "{body}");
    }
    assert_eq!(shell(&python(&format!("{git}\nprint(git('show', 'HEAD:docs/scope.md'))"))), None);
    let node = |words: &str| format!("node - <<'EOF'\nrequire('child_process').execFileSync('git', {words});\nEOF");
    assert_eq!(shell(&node("['-C', root, 'push']")), Some(kept("git push")));
    assert_eq!(shell(&node("['-C', root, 'branch'], { encoding: 'utf8' }")), None);
}

#[test]
fn a_script_that_cannot_be_read_is_judged_by_its_words_as_names_and_not_by_its_patterns() {
    let rows = [
        ("perl -0pi -e \"s/fn write<'a>\\(.*?\\)/x/s\" crates/store/src/a.rs", free()),
        (
            "python - <<'EOF'\nx = 'never closed\nimport glob, os\n[os.remove(f) for f in glob.glob('proof/ledger/*.txt')]\nEOF",
            free(),
        ),
    ];
    assert_answers(shell, &rows);
}

#[test]
fn what_tee_object_keeps_in_a_variable_is_written_to_no_file() {
    let rows = [
        ("cargo xtask gate structure 2>&1 | Tee-Object -Variable out | Select-Object -Last 20", free()),
        ("git log --oneline | Tee-Object -Variable out", free()),
        ("Get-ChildItem | Tee-Object -Variable seen", free()),
        ("Get-ChildItem | Tee-Object", free()),
        ("Get-ChildItem | Clear-Content", free()),
    ];
    assert_answers(powershell, &rows);
}

#[test]
fn what_the_last_reads_found_refused_wrongly_passes() {
    let rust = "p = pathlib.Path('crates/sync/src/a.rs')\nt = p.read_text()\np.write_text(t.replace(";
    for body in [
        "print(sum(p.read_text().count('fn ') for p in pathlib.Path('.').rglob('*.rs')))",
        "print([p for p in pathlib.Path('.').rglob('*.rs') if '.copy()' in p.read_text()])",
        "print([p for p in pathlib.Path('.').rglob('*.rs') if 'remove' in p.read_text()])",
        "for name in ['loops', 'room']:\n    lines = open(name).readlines()\n    lines[10:12] = ['held']\n    print(f'{name}: {len(lines)}')",
        "changed = subprocess.run(['git', 'diff', '--name-only'], text=True).stdout.split()\nprint(changed)",
        &format!("{rust}'Rig {{ room, .. }}', 'Rig {{ held, .. }}'))"),
        &format!("{rust}'&names[..]', '&names[1..]'))"),
        &format!("{rust}'done)...', 'done'))"),
        &format!("{rust}'../..', 'b'))"),
        &format!("{rust}'a :', 'b'))"),
    ] {
        assert_eq!(shell(&python(body)), None, "{body}");
        assert_eq!(powershell(&format!("@'\nimport pathlib\n{body}\n'@ | python -")), None, "{body}");
    }
    for command in [
        "find . -name '*.new' -delete",
        "touch .",
        "patch -p1 < docs/mine.patch",
        "patch -p1 <<'EOF'\n--- a/crates/a.rs\n+++ b/crates/a.rs\n-let Foo { .. } = one;\nEOF",
        "awk '{ if (length($0) > 120) print FILENAME \":\" FNR }' crates/sync/src/*.rs",
        "node -e \"const fs=require('fs');fs.writeFileSync('a.rs', fs.readFileSync('a.rs','utf8').replace('Foo { .. }','Foo { a, .. }'))\"",
        "node - <<'EOF'\nconst file = './crates/a.rs';\nrequire('fs').writeFileSync(file, 'Looked { lost, .. }');\nEOF",
        "python -c \"print('write a .. b')\"",
        "python -c \"import os; os.chdir('crates'); open('a.rs','w').write('x')\"",
        "rg -l old | xargs rustfmt",
        "sed 's/a/b/' docs/a.md > docs/b.md",
        "cp docs/{a..c}.md target/",
    ] {
        assert_eq!(shell(command), None, "{command}");
    }
}
