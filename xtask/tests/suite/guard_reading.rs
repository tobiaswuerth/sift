use xtask::shell::{ShellStep, steps};
use xtask::signs::Tongue;

use crate::guard::{assert_answers, free, kept, shell, unread};
use crate::guard_forms::powershell;

fn shape(text: &str, tongue: Tongue) -> Option<Vec<String>> {
    let told = |step: &ShellStep| match step {
        ShellStep::Enter => "enter".to_owned(),
        ShellStep::Leave => "leave".to_owned(),
        ShellStep::Command(spoken) => spoken.words.join(" | "),
    };
    steps(text, tongue).map(|steps| steps.iter().map(told).collect())
}

#[test]
fn what_a_bracket_or_a_redirect_holds_reaches_the_command_around_it_only_where_the_shell_hands_it_on() {
    let rows = [
        ("bash -c \"$(cat notes.txt <<'EOF'\nls\nEOF\n)\"", unread()),
        ("git >$(echo out.log) push", kept("git push")),
        ("(echo git) push", free()),
        ("echo(\ngit push)", free()),
        ("{git push", free()),
        ("{ git push; }", kept("git push")),
    ];
    assert_answers(shell, &rows);
}

#[test]
fn powershell_reads_a_group_a_variable_in_braces_and_a_quote_before_a_line_end_as_its_own() {
    let rows = [
        ("git (echo push)", kept("git push")),
        ("ls ${git push}", free()),
        ("ls \"\n\"; git push\n\"@\"", kept("git push")),
    ];
    assert_answers(powershell, &rows);
}

#[test]
fn a_comma_parts_words_except_in_a_list_of_powershell_or_of_braces() {
    for (text, tongue, words) in [
        ("a,b c", Tongue::Posix, &["a | b | c"][..]),
        ("{a,b}", Tongue::Posix, &["a | b"]),
        ("{a, b}", Tongue::Posix, &["{a, | b}"]),
        ("a, b c", Tongue::PowerShell, &["a,b | c"]),
        (",a", Tongue::PowerShell, &["a"]),
        ("(a,b)", Tongue::PowerShell, &["a,b"]),
        ("f(a,b)", Tongue::PowerShell, &["f | a | b"]),
    ] {
        let expected: Vec<String> = words.iter().map(|word| (*word).to_owned()).collect();
        assert_eq!(shape(text, tongue), Some(expected), "{text}");
    }
}

#[test]
fn only_a_bracket_of_bash_that_runs_its_own_shell_is_entered_and_left_and_a_lone_brace_is_no_word() {
    for (text, tongue, told) in [
        ("(ls)", Tongue::Posix, &["enter", "ls", "leave"][..]),
        ("{ ls; }", Tongue::Posix, &["ls"]),
        ("x=(a)", Tongue::Posix, &["x= | a"]),
        ("(ls)", Tongue::PowerShell, &["ls"]),
        ("$x=(ls)", Tongue::PowerShell, &["ls", "$x= | $(0-1)"]),
    ] {
        let expected: Vec<String> = told.iter().map(|step| (*step).to_owned()).collect();
        assert_eq!(shape(text, tongue), Some(expected), "{text}");
    }
}
