use crate::guard::{assert_answers, free, held, kept, shell, unread};
use crate::guard_forms::powershell;

#[test]
fn what_the_shell_runs_inside_a_text_it_expands_is_read() {
    let rows = [
        ("cat > docs/new.md <<EOF\nAfterwards run `cargo xtask seal`.\nEOF", kept("xtask seal")),
        ("cat > docs/new.md <<EOF\nNow `git commit -am x` lands it.\nEOF", kept("git commit")),
        ("cat > docs/new.md <<EOF\n$(rm proof/seal)\nEOF", held("proof")),
        ("cat > docs/new.md <<'EOF'\nAfterwards run `cargo xtask seal`.\nEOF", free()),
        ("cat > docs/new.md <<\"EOF\"\n$(rm proof/seal)\nEOF", free()),
        ("cat > docs/new.md <<EOF\nplain text with a $name and `date`\nEOF", free()),
    ];
    assert_answers(shell, &rows);
}

#[test]
fn what_powershell_runs_inside_a_here_string_in_double_quotes_is_read() {
    let rows = [
        ("@\"\n$(Remove-Item proof/seal)\n\"@ | Set-Content docs/a.md", held("proof")),
        ("@\"\nplain $name text\n\"@ | Set-Content docs/a.md", free()),
        ("@\"\na tick keeps `$(Remove-Item proof/seal) as text\n\"@ | Set-Content docs/a.md", free()),
        ("@'\n$(Remove-Item proof/seal)\n'@ | Set-Content docs/a.md", free()),
    ];
    assert_answers(powershell, &rows);
}

#[test]
fn a_here_document_ends_at_its_mark_alone_on_a_line() {
    let rows = [
        ("cat > docs/new.md <<'EOF'\n  EOF\nrm proof/seal\nEOF", free()),
        ("cat > docs/new.md <<'EOF'\nit's\n  EOF\n# that's all\nEOF\nrm proof/seal", held("proof")),
        ("cat > docs/new.md <<-'EOF'\n\ttext\n\tEOF\nrm proof/seal", held("proof")),
        ("cat > docs/new.md <<'EOF'\ntext\nEOF\r\nrm proof/seal", held("proof")),
        ("cat > docs/new.md <<'EOF'\ntext\nEOF\nls docs", free()),
    ];
    assert_answers(shell, &rows);
}

#[test]
fn code_handed_over_through_a_substitution_a_pipe_or_a_dash_is_read() {
    let rows = [
        ("python -c \"$(cat <<'EOF'\nopen('proof/seal','w')\nEOF\n)\"", held("proof")),
        ("bash -c \"$(cat <<'EOF'\ngit push\nEOF\n)\"", kept("git push")),
        ("eval \"$(echo rm proof/seal)\"", held("proof")),
        ("echo 'ri proof/seal' | powershell -NoProfile -Command -", held("proof")),
        ("cat <<EOF | bash\nrm proof/seal\nEOF", held("proof")),
        ("cat <<'EOF' | sh\ngit push\nEOF", kept("git push")),
        ("echo 'rm proof/seal' | bash", held("proof")),
        ("eval \"$(echo ls docs)\"", free()),
        ("echo 'ls docs' | powershell -NoProfile -Command -", free()),
        ("echo ls | bash", free()),
    ];
    assert_answers(shell, &rows);
}

#[test]
fn a_tick_continues_a_line_in_powershell_and_opens_a_substitution_in_bash() {
    let rows = [
        ("A=`ls`\nrm proof/seal\nB=`date`\necho $A $B", held("proof")),
        ("A=`ls`\ngit commit -m x\nB=`date`", kept("git commit")),
        ("D=`date +%s`\necho $D", free()),
        ("Copy-Item notes.md `\n  proof/seal", unread()),
    ];
    assert_answers(shell, &rows);
}
