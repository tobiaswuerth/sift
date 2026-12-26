use xtask::approved::{self, APPROVED, Approvals, Approved, idle};
use xtask::layers::{ORDER, Package, SUPPORT};

fn package(name: &str, needs: &[&str], borrowed: &[&str]) -> Package {
    let own = |names: &[&str]| names.iter().map(|need| (*need).to_owned()).collect();
    Package { name: name.to_owned(), needs: own(needs), borrowed: own(borrowed) }
}

const TABLE: &Approvals<'static> = &Approvals {
    shipped: &[
        Approved { name: "blake3", users: &["sift-core"] },
        Approved { name: "anywhere", users: &["*"] },
        Approved { name: "pair", users: &["one", "two"] },
    ],
    tested: &[Approved { name: "judge", users: &["sift-core"] }, Approved { name: "helper", users: &["*"] }],
};

fn refused(package: &str, need: &str) -> String {
    let advice = "the owner approves a dependency, and the reviewer lists it in xtask/src/approved.rs";
    format!("{package} depends on {need}, which is not approved for it: {advice}")
}

fn beyond_tests(package: &str, need: &str) -> String {
    let advice = "keep it among the dev-dependencies, or the owner approves it for what is shipped";
    format!("{package} depends on {need}, which is approved for its tests alone: {advice}")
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
fn what_is_approved_for_tests_alone_may_not_move_into_what_is_shipped() {
    let packages =
        [package("sift-core", &[], &["judge", "helper", "blake3"]), package("sift-store", &["helper"], &["judge"])];
    let expected = [beyond_tests("sift-store", "helper"), refused("sift-store", "judge")];
    assert_eq!(approved::faults(&packages, TABLE), expected);
    let moved = [package("sift-core", &["judge"], &[])];
    assert_eq!(approved::faults(&moved, TABLE), [beyond_tests("sift-core", "judge")]);
    let shipped = [package("sift-index", &["ruzstd"], &[])];
    assert_eq!(approved::faults(&shipped, APPROVED), [beyond_tests("sift-index", "ruzstd")]);
}

#[test]
fn a_crate_from_elsewhere_that_borrows_the_name_of_the_workspace_is_a_foreign_one() {
    let packages = [package("sift-testkit", &["sift-core"], &["sift-anything"]), package("sift-core", &[], &[])];
    assert_eq!(approved::faults(&packages, TABLE), [refused("sift-testkit", "sift-anything")]);
}

#[test]
fn an_approval_that_its_user_does_not_need_is_named_and_one_for_everyone_is_not() {
    let of = |user: &str, need: &str, list: &str| {
        format!(
            "{user} is approved for {need} in the list {list} of xtask/src/approved.rs and does not need it: take it off"
        )
    };
    let needed =
        [package("sift-core", &["blake3"], &["judge"]), package("one", &["pair"], &[]), package("two", &["pair"], &[])];
    assert_eq!(idle(&needed, TABLE), Vec::<String>::new());
    let idling = [
        package("sift-core", &[], &["blake3"]),
        package("one", &["pair"], &[]),
        package("two", &[], &[]),
        package("three", &[], &[]),
    ];
    let expected =
        [of("sift-core", "blake3", "SHIPPED"), of("two", "pair", "SHIPPED"), of("sift-core", "judge", "TESTED")];
    assert_eq!(idle(&idling, TABLE), expected);
    assert_eq!(idle(&[], TABLE), Vec::<String>::new());
}

#[test]
fn the_real_lists_name_crates_of_the_workspace_and_each_dependency_once() {
    for list in [APPROVED.shipped, APPROVED.tested] {
        let users = list.iter().flat_map(|approved| approved.users).copied();
        let known = |user: &&str| ORDER.contains(user) || [SUPPORT, "xtask", "*"].contains(user);
        assert_eq!(users.filter(|user| !known(user)).collect::<Vec<&str>>(), Vec::<&str>::new());
        let mut names: Vec<&str> = list.iter().map(|approved| approved.name).collect();
        names.sort_unstable();
        let twice: Vec<&[&str]> = names.windows(2).filter(|pair| pair.first() == pair.last()).collect();
        assert_eq!(twice, Vec::<&[&str]>::new());
    }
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

#[test]
fn in_a_whole_workspace_an_approval_for_a_name_that_is_no_member_and_one_for_everyone_that_nobody_needs_are_named() {
    let said = |who: &str, need: &str, list: &str| {
        format!(
            "{who} is approved for {need} in the list {list} of xtask/src/approved.rs and does not need it: take it off"
        )
    };
    let mut whole: Vec<Package> = ORDER.iter().map(|layer| package(layer, &[], &[])).collect();
    let expected = [
        said("sift-core", "blake3", "SHIPPED"),
        said("every crate", "anywhere", "SHIPPED"),
        said("one, no member of the workspace,", "pair", "SHIPPED"),
        said("two, no member of the workspace,", "pair", "SHIPPED"),
        said("sift-core", "judge", "TESTED"),
        said("every crate", "helper", "TESTED"),
    ];
    assert_eq!(idle(&whole, TABLE), expected);
    whole.push(package("one", &["pair", "anywhere"], &["helper"]));
    let fewer = [expected[0].clone(), expected[3].clone(), expected[4].clone()];
    assert_eq!(idle(&whole, TABLE), fewer);
}
