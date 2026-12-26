use xtask::audits::{NO_SENTENCE, Reviewed};
use xtask::census::{Dependency, Origin};
use xtask::exemptions::{self, FEWER, MORE, UNTOLD, judged};

const SAID: &str = "Not built on any platform that sift supports: a dependency of another crate on macOS.";
const TOLD: &str = "Too large to read whole. Read: its build script, which starts no program. Not read: the C sources that it compiles.";

fn exempted(name: &str, notes: &str) -> Reviewed {
    Reviewed { name: name.to_owned(), version: "1.0.0".to_owned(), notes: notes.to_owned() }
}

fn plain(name: &str) -> Dependency {
    let version = "1.0.0".to_owned();
    Dependency {
        name: name.to_owned(),
        version,
        folder: name.into(),
        origin: Origin::Registry,
        script: false,
        compiled: false,
    }
}

fn scripted(name: &str) -> Dependency {
    Dependency { script: true, ..plain(name) }
}

fn derived(name: &str) -> Dependency {
    Dependency { compiled: true, ..plain(name) }
}

fn of(name: &str, said: &str) -> String {
    format!("exemptions.{name} 1.0.0 {said}")
}

#[test]
fn as_many_exemptions_as_recorded_pass_one_more_fails_and_one_fewer_asks_for_the_lower_record() {
    let two = [exempted("one", SAID), exempted("two", SAID)];
    let crates = [plain("one"), plain("two")];
    assert_eq!(judged(&two, &crates, 2), Vec::<String>::new());
    assert_eq!(judged(&two, &crates, 1), [format!("2 crates are exempted and 1 is recorded: {MORE}")]);
    assert_eq!(judged(&two, &crates, 3), [format!("2 crates are exempted and 3 is recorded: {FEWER}")]);
}

#[test]
fn an_exemption_without_a_note_of_a_sentence_fails() {
    let crates = [plain("one")];
    let said = |notes: &str| judged(&[exempted("one", notes)], &crates, 1);
    assert_eq!(said(SAID), Vec::<String>::new());
    let refused = [of("one", NO_SENTENCE)];
    assert_eq!(said(""), refused);
    assert_eq!(said("Too large."), refused);
    assert_eq!(said("One two three four five."), refused);
    assert_eq!(said("One two three four five six."), Vec::<String>::new());
    assert_eq!(said("One two three four five six"), refused);
}

#[test]
fn a_crate_that_runs_code_while_building_is_exempted_only_with_what_was_read_of_it_and_what_not() {
    let script = [scripted("one")];
    let compiled = [derived("one")];
    let said = |notes: &str, crates: &[Dependency]| judged(&[exempted("one", notes)], crates, 1);
    assert_eq!(said(TOLD, &script), Vec::<String>::new());
    assert_eq!(said(SAID, &script), [of("one", &format!("has a build script {UNTOLD}"))]);
    assert_eq!(said(TOLD, &compiled), [of("one", &format!("is a macro {UNTOLD}"))]);
    assert_eq!(said(&TOLD.replace("build script", "macro"), &compiled), Vec::<String>::new());
    let one_sided = [of("one", &format!("has a build script {UNTOLD}"))];
    assert_eq!(said(&TOLD.replace("Not read: the C sources that it compiles.", ""), &script), one_sided);
    assert_eq!(said(&TOLD.replace("Read: its", "Its"), &script), one_sided);
    assert_eq!(said("Read: the build script. Not read: nothing.", &script), Vec::<String>::new());
    assert_eq!(said("Its build script. Read: Not read: nothing at all.", &script), one_sided);
    assert_eq!(said("Not read: the C sources. Read: its build script.", &script), one_sided);
    assert_eq!(
        said("The build script is small enough. Read: Not read:", &script),
        [of("one", NO_SENTENCE), of("one", &format!("has a build script {UNTOLD}"))]
    );
}

#[test]
fn an_exemption_is_judged_by_the_facts_of_its_own_version() {
    let other = Dependency { version: "2.0.0".to_owned(), ..scripted("one") };
    let entry = [exempted("one", SAID)];
    assert_eq!(judged(&entry, &[other, plain("one")], 1), Vec::<String>::new());
    let gone = judged(&entry, &[plain("two")], 1);
    assert_eq!(gone, [of("one", exemptions::DEPARTED)]);
}
