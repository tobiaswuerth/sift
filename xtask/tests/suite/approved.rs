use xtask::approved::{self, APPROVED, Approved};
use xtask::layers::Package;

fn package(name: &str, needs: &[&str], borrowed: &[&str]) -> Package {
    let own = |names: &[&str]| names.iter().map(|need| (*need).to_owned()).collect();
    Package { name: name.to_owned(), needs: own(needs), borrowed: own(borrowed) }
}

const TABLE: &[Approved] = &[
    Approved { name: "blake3", users: &["sift-core"] },
    Approved { name: "anywhere", users: &["*"] },
    Approved { name: "pair", users: &["one", "two"] },
];

fn refused(package: &str, need: &str) -> String {
    let advice = "the owner approves a dependency, and the reviewer lists it in xtask/src/approved.rs";
    format!("{package} depends on {need}, which is not approved for it: {advice}")
}

#[test]
fn a_dependency_is_approved_for_its_users_and_for_everyone_when_listed_for_any() {
    let packages = [
        package("sift-core", &["blake3", "anywhere"], &[]),
        package("one", &["pair", "sift-core"], &["anywhere"]),
        package("two", &["pair"], &["pair"]),
        package("sift-store", &["anywhere"], &[]),
    ];
    assert_eq!(approved::faults(&packages, TABLE), Vec::<String>::new());
}

#[test]
fn an_unlisted_dependency_or_one_for_the_wrong_user_is_named_for_needs_and_dev_dependencies() {
    let packages = [
        package("sift-store", &["blake3", "mystery"], &["pair", "other-tool"]),
        package("three", &["pair"], &[]),
        package("sift-core", &["sift-store"], &["blake3"]),
    ];
    let expected = [
        refused("sift-store", "blake3"),
        refused("sift-store", "mystery"),
        refused("sift-store", "pair"),
        refused("sift-store", "other-tool"),
        refused("three", "pair"),
    ];
    assert_eq!(approved::faults(&packages, TABLE), expected);
}

#[test]
fn the_real_list_allows_a_test_helper_everywhere_and_a_parser_only_for_the_tool() {
    let packages = [
        package("sift-core", &["blake3"], &["tempfile"]),
        package("xtask", &["syn", "serde_json"], &["tempfile"]),
        package("sift-store", &["syn"], &[]),
    ];
    assert_eq!(approved::faults(&packages, APPROVED), [refused("sift-store", "syn")]);
    assert_eq!(approved::faults(&[], APPROVED), Vec::<String>::new());
}
