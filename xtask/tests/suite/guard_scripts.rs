use crate::guard::{assert_answers, free, kept, shell};

#[test]
fn the_strings_of_a_script_are_read_by_the_mark_that_opened_them() {
    let rows = [
        (
            "python - <<'EOF'\n# don't touch the rest\nimport pathlib\npathlib.Path('proof/ledger/core.txt').write_text('')\nEOF",
            free(),
        ),
        ("python - <<'EOF'\nprint(\"it's\")\nopen('proof/seal', 'w').write('')\nEOF", free()),
        ("python -c \"import glob,os; [os.remove(f) for f in glob.glob('proof/ledger/*.txt')]\"", free()),
        ("python - <<'EOF'\nimport shutil\nshutil.copy('docs/a.md', 'proof/seal')\nEOF", free()),
        ("python -c \"import shutil; shutil.rmtree('proof')\"", free()),
        ("node -e \"require('fs').writeFileSync('proof/seal', '')\"", free()),
        ("python -c \"open('proof/seal', 'a').write('x')\"", free()),
        ("python -c \"import glob,os; [os.remove(f) for f in glob.glob('docs/*.txt')]\"", free()),
        (
            "python - <<'EOF'\n# don't touch the rest\nimport pathlib\npathlib.Path('docs/a.md').write_text('')\nEOF",
            free(),
        ),
    ];
    assert_answers(shell, &rows);
}

#[test]
fn a_script_whose_strings_or_brackets_never_close_is_judged_by_all_its_words() {
    let rows = [
        ("python - <<'EOF'\nx = 'never closed\nopen('proof/seal', 'w')\nEOF", free()),
        ("python - <<'EOF'\nx = \"\"\"never closed\nopen('proof/seal', 'w')\nEOF", free()),
        (
            "python - <<'EOF'\nx = 'never closed\nimport subprocess\nsubprocess.run(['git', 'commit'])\nEOF",
            kept("git commit"),
        ),
        ("python - <<'EOF'\nimport subprocess\nsubprocess.run([\"git\", \"push\"\nEOF", kept("git push")),
        ("python - <<'EOF'\nx = 'never closed\nprint(1)\nEOF", free()),
    ];
    assert_answers(shell, &rows);
}

#[test]
fn a_program_that_a_script_starts_is_seen_across_its_lines() {
    let rows = [
        (
            "python - <<'EOF'\nimport subprocess\nsubprocess.run(\n    [\"git\", \"commit\", \"-m\", \"x\"],\n    check=True,\n)\nEOF",
            kept("git commit"),
        ),
        (
            "python - <<'EOF'\nimport subprocess\ncommand = ['git', 'push']\nsubprocess.run(command)\nEOF",
            kept("git push"),
        ),
        (
            "python - <<'EOF'\nimport subprocess\nsubprocess.run(\n    [\"cargo\", \"xtask\", \"seal\"],\n)\nEOF",
            kept("xtask seal"),
        ),
        ("python -c \"import os; os.system('rm -rf proof')\"", free()),
        ("node -e \"require('child_process').execSync('git push')\"", kept("git push")),
        ("ruby -e 'puts `git push`'", kept("git push")),
        ("perl -e 'print `git commit -m x`'", kept("git commit")),
        (
            "python - <<'EOF'\nimport subprocess\nsubprocess.run(\n    [\"git\", \"status\"],\n    check=True,\n)\nEOF",
            free(),
        ),
        ("python -c \"import os; os.system('ls docs')\"", free()),
        ("python - <<'EOF'\nopen('docs/a.md', 'w').write('Use `git commit` to land it')\nEOF", free()),
        ("python - <<'EOF'\nprint('the operating system git folder')\nEOF", free()),
    ];
    assert_answers(shell, &rows);
}

#[test]
fn an_option_of_an_interpreter_that_takes_a_value_hides_no_script() {
    let rows = [
        ("python -X utf8 - <<'EOF'\nopen('proof/ledger/core.txt','w')\nEOF", free()),
        ("python -W ignore - <<'EOF'\nimport subprocess\nsubprocess.run(['git','commit'])\nEOF", kept("git commit")),
        ("php -r 'unlink(\"proof/seal\");'", free()),
        ("perl -p -e 'unlink \"proof/seal\"' x", free()),
        ("ruby -r json -e 'File.write(\"proof/seal\", \"\")'", free()),
        ("node -r ts-node/register -e \"require('fs').rmSync('proof/seal')\"", free()),
        ("python -X utf8 - <<'EOF'\nopen('docs/a.md','w')\nEOF", free()),
        ("python -X utf8 docs/run.py", free()),
        ("python -m json.tool docs/a.json", free()),
        ("python -m pip --version", free()),
    ];
    assert_answers(shell, &rows);
}

#[test]
fn a_script_that_only_reads_the_gate_passes() {
    let rows = [
        ("python -c \"print(open('xtask/src/lib.rs').read().replace('\\t', ' '))\"", free()),
        ("python -c \"import sys; sys.stderr.write(open('xtask/src/lib.rs').read())\"", free()),
        ("python -c \"open('docs/b.md','w').write(open('xtask/src/lib.rs').read())\"", free()),
        ("python -c \"x = [1]; x.remove(1); y = x.copy()\"", free()),
        ("python -c \"print(open('proof/seal').read())\"", free()),
        ("python -c \"from pathlib import Path; print(Path('proof/seal').read_text())\"", free()),
        ("node -e \"console.log(require('fs').readFileSync('proof/seal', 'utf8'))\"", free()),
        ("python -c \"import os; os.replace('docs/a.md', 'proof/seal')\"", free()),
        ("python -c \"from pathlib import Path; Path('proof/seal').replace('docs/a')\"", free()),
    ];
    assert_answers(shell, &rows);
}

#[test]
fn a_cluster_that_ends_in_the_letter_of_the_script_takes_the_script() {
    let rows = [
        ("perl -i -ne '/foo/ or print' docs/a.md", free()),
        ("sed -i -Ee '/^#/d' docs/a.md", free()),
        ("perl -i -pe 's/a/b/' docs/a.md", free()),
        ("perl -ne 'print' docs/a.md", free()),
        ("perl -pe 's/a/b/' proof/seal", free()),
        ("perl -i -ne '/foo/ or print' proof/seal", free()),
        ("sed -i -Ee '/^#/d' hooks/pre-commit", free()),
        ("perl -i.bak -pe 's/a/b/' proof/seal", free()),
    ];
    assert_answers(shell, &rows);
}

#[test]
fn only_a_tripled_or_a_backtick_string_runs_on_over_lines_and_an_escaped_quote_ends_none() {
    let rows = [
        ("python - <<'EOF'\nimport os\nos.system('ls')\nnote = \"\"\"\ngit push\n\"\"\"\nEOF", free()),
        ("node - <<'EOF'\nrequire('child_process').execSync('ls')\nconst note = `\ngit push\n`\nEOF", free()),
        ("python - <<'EOF'\nimport os\nos.system('ls')\nnote = 'git push\nmore'\nEOF", kept("git push")),
        ("python - <<'EOF'\nimport os\nos.system('ls')\nprint('git push isn\\'t run')\nEOF", free()),
    ];
    assert_answers(shell, &rows);
}

#[test]
fn a_string_that_no_part_of_a_script_runs_is_no_command() {
    let rows = [
        ("ruby -e \"puts 'git push'\"", free()),
        ("node - <<'EOF'\nconsole.log(`git push`)\nEOF", free()),
        ("python - <<'EOF'\nsteps = ['git', 'push']\nprint(steps)\nEOF", free()),
    ];
    assert_answers(shell, &rows);
}

#[test]
fn an_interpreter_reads_its_input_only_when_no_file_or_module_is_named_as_its_script() {
    let rows = [
        ("python doc \"import os; os.system('git push')\"", free()),
        ("python docs/run.py <<'EOF'\nimport os\nos.system('git push')\nEOF", free()),
        ("python -m json.tool <<'EOF'\nimport os\nos.system('git push')\nEOF", free()),
        ("python - docs/a.md <<'EOF'\nimport os\nos.system('git push')\nEOF", kept("git push")),
    ];
    assert_answers(shell, &rows);
}
