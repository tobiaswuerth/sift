use xtask::duplicates;

use crate::source;

fn body(names: [&str; 3]) -> String {
    let [total, item, limit] = names;
    format!(
        "fn summed(items: &[u64]) -> u64 {{
    let mut {total} = 0;
    for {item} in items {{
        if *{item} > {limit} {{
            {total} += {item} * 2;
        }} else {{
            {total} -= 1;
        }}
    }}
    #[inline]
    use std::fmt;
    let checked = {total}.max(3);
    checked + 1
}}
"
    )
}

#[test]
fn logic_written_twice_is_named_once_for_each_pair_of_files() {
    let first = body(["total", "item", "LIMIT"]);
    let renamed = body(["sum", "value", "MOST"]);
    let repetitive = "    writer.number(one);\n".repeat(30);
    let sources = [
        source("crates/one/src/a.rs", &first),
        source("crates/one/src/b.rs", &format!("fn before() {{}}\n{renamed}{renamed}")),
        source("crates/one/src/c.rs", &repetitive),
        source("crates/one/tests/d.rs", &first),
        source("crates/two/src/e.rs", &format!("{first}\n\nfn between() {{ let kept = 1; }}\n{first}")),
    ];
    let advice = "move the shared logic into one function";
    let expected = [
        format!("crates/one/src/b.rs:2 repeats crates/one/src/a.rs:1: {advice}"),
        format!("crates/two/src/e.rs:1 repeats crates/one/src/a.rs:1: {advice}"),
    ];
    assert_eq!(duplicates::faults(&sources), expected);
    assert_eq!(duplicates::WINDOW, 8);
}

#[test]
fn a_repeat_inside_one_file_counts_only_when_the_copies_are_a_window_apart() {
    let first = body(["total", "item", "LIMIT"]);
    let same = [source("crates/one/src/a.rs", &format!("{first}{first}"))];
    assert_eq!(
        duplicates::faults(&same),
        ["crates/one/src/a.rs:15 repeats crates/one/src/a.rs:1: move the shared logic into one function"]
    );
    let overlapping = [source("crates/one/src/a.rs", &"let x = a + b;\n".repeat(3))];
    assert_eq!(duplicates::faults(&overlapping), Vec::<String>::new());
}

#[test]
fn code_with_few_distinct_shapes_or_too_short_is_no_repeat() {
    let short = "fn short() {\n    let a = 1;\n    let b = 2;\n}\n";
    let sources = [source("crates/one/src/a.rs", short), source("crates/two/src/a.rs", short)];
    assert_eq!(duplicates::faults(&sources), Vec::<String>::new());
    assert_eq!(duplicates::faults(&[]), Vec::<String>::new());
}

#[test]
fn a_function_that_repeats_another_under_other_names_is_named_and_short_or_trait_ones_are_not() {
    let first = "fn summed(items: &[u64]) -> u64 {\n    let total = items.len();\n    let most = total.max(3);\n    most + 1\n}\n";
    let renamed =
        "fn counted(values: &[u64]) -> u64 {\n    let all = values.len();\n    let cap = all.max(3);\n    cap + 1\n}\n";
    let short = "fn one() -> u8 {\n    1\n}\nfn two() -> u8 {\n    2\n}\n";
    let given = format!("impl Shown for A {{\n{first}}}\nimpl Shown for B {{\n{first}}}\n");
    let sources = [
        source("crates/one/src/a.rs", first),
        source("crates/one/src/b.rs", &format!("{short}{renamed}")),
        source("crates/one/src/c.rs", &given),
        source("crates/one/tests/suite/main.rs", first),
    ];
    let trees = xtask::syntax::parse(&sources);
    let twin = format!("crates/one/src/b.rs:7 counted repeats crates/one/src/a.rs:1 summed: {}", duplicates::TWIN);
    assert_eq!(duplicates::twins(&trees.parsed), [twin]);
    assert_eq!(duplicates::LEAST_STATEMENTS, 3);
}

fn walked(keywords: [&str; 3], operators: [&str; 2], spacer: &str) -> String {
    let [first, second, last] = keywords;
    let [less, more] = operators;
    format!(
        "fn walked() {{
    let first = load(one);
    {first} first {more} 2 {{
        store(first, 10);
    }}{spacer}
    let second = load(two);
    {second} second {less} 3 {{
        shift(second, 20);
    }}
    let third = load(three);
    {last} third;
}}
"
    )
}

#[test]
fn keywords_numbers_and_operators_tell_code_apart_and_blank_use_and_attribute_lines_do_not() {
    let keywords = ["if", "while", "return"];
    let operators = ["<", ">"];
    let plain = walked(keywords, operators, "");
    let sources = [
        source("crates/one/src/a.rs", &plain),
        source("crates/one/src/b.rs", &plain),
        source("crates/one/src/c.rs", &walked(["while", "if", "return"], operators, "")),
        source("crates/one/src/d.rs", &walked(keywords, [">", "<"], "")),
        source("crates/one/src/f.rs", &walked(keywords, operators, "\n\n    use std::fmt;\n    #[inline]")),
    ];
    let advice = "move the shared logic into one function";
    let expected = [
        format!("crates/one/src/b.rs:1 repeats crates/one/src/a.rs:1: {advice}"),
        format!("crates/one/src/f.rs:1 repeats crates/one/src/a.rs:1: {advice}"),
    ];
    assert_eq!(duplicates::faults(&sources), expected);
}

fn told(lines: &[&str]) -> usize {
    let text = lines.join("\n");
    duplicates::faults(&[source("crates/one/src/a.rs", &text), source("crates/one/src/b.rs", &text)]).len()
}

#[test]
fn eight_lines_of_six_shapes_are_a_repeat_and_one_line_or_one_shape_less_is_none() {
    let shapes = ["let a = 1;", "a += 2;", "f(a);", "if a > 3 {", "return a;", "while b {", "a.g();", "h[a] = 4;"];
    assert_eq!(told(&shapes), 1);
    assert_eq!(told(shapes.get(..7).unwrap_or_default()), 0);
    let [one, two, three, four, five, six, ..] = shapes;
    assert_eq!(told(&[one, two, three, four, five, six, one, two]), 1);
    assert_eq!(told(&[one, two, three, four, five, one, two, three]), 0);
}

#[test]
fn a_function_of_three_statements_is_a_twin_and_one_of_two_is_none() {
    let twins = |body: &str| {
        let sources = [
            source("crates/one/src/a.rs", &format!("fn one(a: u8) {{ {body} }}")),
            source("crates/one/src/b.rs", &format!("fn two(b: u8) {{ {} }}", body.replace('a', "b"))),
        ];
        duplicates::twins(&xtask::syntax::parse(&sources).parsed).len()
    };
    assert_eq!([twins("f(a); g(a); h(a)"), twins("f(a); g(a)")], [1, 0]);
}

#[test]
fn twins_are_twins_whatever_their_visibility_and_their_line_breaks() {
    let first = "fn summed(items: &[u64]) -> u64 {\n    let total = items.len();\n    let most = total.max(3);\n    most + 1\n}\n";
    let open = "pub(crate) fn counted(\n    values: &[u64],\n) -> u64 {\n    let all = values.len();\n    let cap = \
                all.max(3);\n    cap + 1\n}\n";
    let other = "pub fn told(values: &[u64]) -> u64 {\n    let all = values.len();\n    let cap = all.max(4);\n    cap + 1\n}\n";
    let sources = [source("crates/one/src/a.rs", first), source("crates/one/src/b.rs", &format!("{open}{other}"))];
    let trees = xtask::syntax::parse(&sources);
    let twin = format!("crates/one/src/b.rs:1 counted repeats crates/one/src/a.rs:1 summed: {}", duplicates::TWIN);
    assert_eq!(duplicates::twins(&trees.parsed), [twin]);
}
