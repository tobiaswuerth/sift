use crate::guard::{assert_answers, free, kept, shell, unread};
use crate::guard_forms::powershell;

#[test]
fn what_the_shell_runs_inside_a_text_it_expands_is_read() {
    let rows = [
        ("cat > docs/new.md <<EOF\nAfterwards run `cargo xtask seal`.\nEOF", kept("xtask seal")),
        ("cat > docs/new.md <<EOF\nNow `git commit -am x` lands it.\nEOF", kept("git commit")),
        ("cat > docs/new.md <<EOF\n$(git push)\nEOF", kept("git push")),
        ("cat > docs/new.md <<'EOF'\nAfterwards run `cargo xtask seal`.\nEOF", free()),
        ("cat > docs/new.md <<\"EOF\"\n$(git push)\nEOF", free()),
        ("cat > docs/new.md <<EOF\nplain text with a $name and `date`\nEOF", free()),
    ];
    assert_answers(shell, &rows);
}

#[test]
fn what_powershell_runs_inside_a_here_string_in_double_quotes_is_read() {
    let rows = [
        ("@\"\n$(git push)\n\"@ | Set-Content docs/a.md", kept("git push")),
        ("@\"\nplain $name text\n\"@ | Set-Content docs/a.md", free()),
        ("@\"\na tick keeps `$(git push) as text\n\"@ | Set-Content docs/a.md", free()),
        ("@'\n$(git push)\n'@ | Set-Content docs/a.md", free()),
    ];
    assert_answers(powershell, &rows);
}

#[test]
fn a_here_document_ends_at_its_mark_alone_on_a_line() {
    let rows = [
        ("cat > docs/new.md <<'EOF'\n  EOF\ngit push\nEOF", free()),
        ("cat > docs/new.md <<'EOF'\nit's\n  EOF\n# that's all\nEOF\ngit push", kept("git push")),
        ("cat > docs/new.md <<-'EOF'\n\ttext\n\tEOF\ngit push", kept("git push")),
        ("cat > docs/new.md <<'EOF'\ntext\nEOF\r\ngit push", kept("git push")),
        ("cat > docs/new.md <<'EOF'\ntext\nEOF\nls docs", free()),
    ];
    assert_answers(shell, &rows);
}

#[test]
fn code_handed_over_through_a_substitution_a_pipe_or_a_dash_is_read() {
    let rows = [
        ("python -c \"$(cat <<'EOF'\nopen('proof/seal','w')\nEOF\n)\"", free()),
        ("bash -c \"$(cat <<'EOF'\ngit push\nEOF\n)\"", kept("git push")),
        ("eval \"$(echo git push)\"", kept("git push")),
        ("echo 'git push' | powershell -NoProfile -Command -", kept("git push")),
        ("cat <<EOF | bash\ngit push\nEOF", kept("git push")),
        ("cat <<'EOF' | sh\ngit push\nEOF", kept("git push")),
        ("echo 'git push' | bash", kept("git push")),
        ("eval \"$(echo ls docs)\"", free()),
        ("echo 'ls docs' | powershell -NoProfile -Command -", free()),
        ("echo ls | bash", free()),
    ];
    assert_answers(shell, &rows);
}

#[test]
fn a_tick_continues_a_line_in_powershell_and_opens_a_substitution_in_bash() {
    let rows = [
        ("A=`ls`\ngit push\nB=`date`\necho $A $B", kept("git push")),
        ("A=`ls`\ngit commit -m x\nB=`date`", kept("git commit")),
        ("D=`date +%s`\necho $D", free()),
        ("Copy-Item notes.md `\n  proof/seal", unread()),
    ];
    assert_answers(shell, &rows);
}

#[test]
fn a_command_is_found_behind_a_program_nobody_knows_a_broken_line_and_a_text_without_a_command() {
    let rows = [
        ("sudo chronic git push", kept("git push")),
        ("git \\\n  push", kept("git push")),
        ("<<EOF | bash\ngit push\nEOF", kept("git push")),
        ("echo $(echo $(git push))", kept("git push")),
        ("bash -c \"$(ls $(pwd))\"", unread()),
        ("sudo chronic", free()),
        ("ls docs\\\\new && git push", kept("git push")),
        ("echo 1 << 2", free()),
        ("echo $(echo $(ls docs))", free()),
    ];
    assert_answers(shell, &rows);
}

#[test]
fn a_shell_takes_its_script_by_the_options_of_its_own_kind() {
    let rows = [
        ("echo 'git push' | sh -f", kept("git push")),
        ("eval 'echo `git push`'", kept("git push")),
        ("pwsh -wor echo -c 'git push'", kept("git push")),
        ("pwsh -i 'git push'", kept("git push")),
    ];
    assert_answers(shell, &rows);
}
