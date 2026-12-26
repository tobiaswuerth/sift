use std::fs;
use std::time::Duration;

use tempfile::tempdir;
use xtask::steps::{Check, Step};
use xtask::times::{Timings, clear, limit, slow, tests, timely, timings};

use crate::steps::{OWN_FOLDER, cargo, passed};
use crate::{Tested, fail, failure, put};

const RUNNER: &str = ".config/nextest.toml";
const REPORT: &str = "target/nextest/default/times.xml";
const TEN: &str = "[profile.default]\nslow-timeout = { period = \"10s\", terminate-after = 1 }\n";
const UNTIMED: &str =
    "the run did not tell the time of each test: `[profile.default.junit]` of .config/nextest.toml names the file";
const LIMITLESS: &str = ".config/nextest.toml gives no test a limit in whole seconds: name it as `period = \"10s\"`";

fn case(name: &str, seconds: &str) -> String {
    format!(
        "        <testcase name=\"{name}\" classname=\"sift-one::suite\" timestamp=\"2026-01-01T10:00:00.000+01:00\" time=\"{seconds}\""
    )
}

fn told(cases: &[String]) -> String {
    let suite = "    <testsuite name=\"sift-one::suite\" tests=\"9\" time=\"99.000\">";
    format!(
        "<testsuites name=\"nextest-run\" time=\"99.000\">\n{suite}\n{}\n    </testsuite>\n</testsuites>\n",
        cases.join("\n")
    )
}

fn slowly(name: &str, took: &str) -> String {
    format!(
        "sift-one::suite {name} took {took} of its 10 seconds: slow, which is said and fails nothing: shorten it, or \
         split it by its cases, before a release"
    )
}

#[test]
fn a_test_that_takes_more_than_half_of_its_limit_is_named_with_its_time_the_slowest_first() {
    let report = told(&[
        format!("{}/>", case("doors::a_quick_one", "0.016")),
        format!("{}/>", case("doors::exactly_half", "5.000")),
        format!("{}/>", case("doors::just_above_half", "5.001")),
        format!(
            "{}>\n            <system-out>time=\"9.000\"</system-out>\n        </testcase>",
            case("doors::b_slow", "8.250")
        ),
        format!("{}/>", case("doors::a_slow", "8.250")),
    ]);
    let expected =
        [slowly("doors::a_slow", "8.2"), slowly("doors::b_slow", "8.2"), slowly("doors::just_above_half", "5.0")];
    assert_eq!(slow(&report, Duration::from_secs(10)), Some(expected.to_vec()));
}

#[test]
fn a_run_that_does_not_tell_the_time_of_each_test_gives_no_list() {
    let quick = format!("{}/>", case("doors::a_quick_one", "0.016"));
    let beside = |seconds: &str| told(&[quick.clone(), format!("{}/>", case("doors::another", seconds))]);
    let nameless = told(&[quick.replace(" name=", " title=")]);
    for report in [String::new(), told(&[]), beside("soon"), beside("-1"), nameless] {
        assert_eq!(slow(&report, Duration::from_secs(10)), None, "{report}");
    }
}

#[test]
fn the_limit_is_the_one_the_runner_ends_a_test_at() {
    assert_eq!(limit(TEN), Some(Duration::from_secs(10)));
    for unnamed in ["", "[profile.default]\nslow-timeout = \"10s\"\n", &TEN.replace("10s", "1m"), "[profile"] {
        assert_eq!(limit(unnamed), None, "{unnamed}");
    }
}

#[test]
fn the_times_of_a_run_before_are_cleared_and_what_cannot_be_read_is_named() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    clear(root)?;
    let (runner, report) = (root.join(RUNNER), root.join(REPORT));
    let unread = |path: &std::path::Path| format!("{} cannot be read: {}", path.display(), failure(fs::read(path)));
    assert_eq!(timings(root), faulty(&[unread(&runner), unread(&report)]));
    put(root, REPORT, &told(&[format!("{}/>", case("doors::a", "6.000"))]))?;
    assert_eq!(timings(root), faulty(&[unread(&runner)]));
    put(root, RUNNER, "[profile.default]\n")?;
    assert_eq!(timings(root), faulty(&[LIMITLESS.to_owned()]));
    put(root, RUNNER, TEN)?;
    assert_eq!(timings(root), Timings { faults: Vec::new(), slow: vec![slowly("doors::a", "6.0")] });
    put(root, REPORT, &told(&[]))?;
    assert_eq!(timings(root), faulty(&[UNTIMED.to_owned()]));
    clear(root)?;
    assert_eq!(timings(root), faulty(&[unread(&report)]));
    fs::create_dir(&report)?;
    let refused = failure(fs::remove_file(&report));
    assert_eq!(clear(root).map_err(|error| error.to_string()), Err(refused));
    Ok(())
}

#[test]
fn the_tests_of_a_run_are_told_by_program_and_name_and_a_run_that_names_none_says_so() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    let report = root.join(REPORT);
    let unread = format!("{} cannot be read: {}", report.display(), failure(fs::read(&report)));
    assert_eq!(failure(tests(root)), unread);
    put(root, REPORT, &told(&[]))?;
    assert_eq!(failure(tests(root)), UNTIMED);
    put(
        root,
        REPORT,
        &told(&[format!("{}/>", case("doors::b", "0.100")), format!("{}/>", case("doors::a", "9.000"))]),
    )?;
    assert_eq!(tests(root)?, ["sift-one::suite doors::b", "sift-one::suite doors::a"]);
    Ok(())
}

fn faulty(faults: &[String]) -> Timings {
    Timings { faults: faults.to_vec(), slow: Vec::new() }
}

#[test]
fn a_slow_test_is_said_and_fails_nothing_and_a_run_without_times_fails() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    put(root, RUNNER, TEN)?;
    put(root, REPORT, &told(&[format!("{}/>", case("doors::a", "9.000"))]))?;
    let mut said = Vec::new();
    let green = timely(root, &mut |line| said.push(line.to_owned()));
    assert_eq!((green, said), (true, vec![slowly("doors::a", "9.0")]));
    put(root, REPORT, &told(&[]))?;
    let mut refused = Vec::new();
    let untimed = timely(root, &mut |line| refused.push(line.to_owned()));
    assert_eq!((untimed, refused), (false, vec![UNTIMED.to_owned()]));
    Ok(())
}

#[test]
fn a_coverage_step_that_ran_is_judged_by_its_own_times_and_not_by_those_of_a_run_before() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    let report = root.join(REPORT);
    put(root, RUNNER, TEN)?;
    put(root, REPORT, &told(&[format!("{}/>", case("doors::a", "9.000"))]))?;
    let step = Step { name: "tests", check: Check::Tests(cargo(&["llvm-cov", "--version"], OWN_FOLDER)) };
    let judged = passed(&step, root);
    let unread = format!("{} cannot be read: {}", report.display(), failure(fs::read(&report)));
    assert_eq!(judged, fail(&[unread.as_str()]));
    fs::create_dir(&report)?;
    let said = format!("the times of an earlier run cannot be removed: {}", failure(fs::remove_file(&report)));
    assert_eq!(passed(&step, root), fail(&[said.as_str()]));
    Ok(())
}
