use std::path::Path;

use xtask::attendance::attended;

fn seen(records: &[&str]) -> Vec<String> {
    attended(&records.join("\n"), Path::new("/work")).into_iter().collect()
}

#[test]
fn a_test_whose_function_ran_is_named_as_the_runner_names_it() {
    let found = seen(&[
        "SF:/work/crates/one/tests/suite/doors.rs",
        "FN:3,_RNvNtCs9_5suite5doorss_5opens",
        "FNDA:1,_RNvNtCs9_5suite5doorss_5opens",
        "FNDA:2,_RNvNtNtCs9_5suite5doorss1a_5inner11_2_is_enough",
        "end_of_record",
        "SF:/work/xtask/tests/suite/main.rs",
        "FNDA:9223372036854775807,_RNvCs9_5suites_6stands",
        "end_of_record",
        "SF:/work/crates/two/tests/walls.rs",
        "FNDA:1,_RNvCs9_5walls5holds",
    ]);
    let named = [
        "sift-one::suite doors::inner::2_is_enough",
        "sift-one::suite doors::opens",
        "sift-two::walls holds",
        "xtask::suite stands",
    ];
    assert_eq!(found, named);
}

#[test]
fn a_function_that_did_not_run_or_is_no_test_of_the_repository_is_not_named() {
    let found = seen(&[
        "FNDA:1,_RNvCs9_5suite5early",
        "SF:/work/crates/one/tests/suite/doors.rs",
        "FNDA:0,_RNvNtCs9_5suite5doorss_5never",
        "FNDA:18446744073709551615,_RNvNtCs9_5suite5doorss_5below",
        "FNDA:many,_RNvNtCs9_5suite5doorss_5words",
        "FNDA:1",
        "FNDA:1,_RNCNvNtCs9_5suite5doorss_5opens0B5_",
        "FNDA:1,_RNvNtCs9_5suite5doorss_5open",
        "FNDA:1,_RNvNtCs9_5suite5doorss",
        "FNDA:1,_RNvNtCs9_5suite5doorss_99999999999999999999999x",
        "FNDA:1,_RNvNtCs9_4core5doorss_5opens",
        "DA:3,1",
        "SF:/work/crates/one/src/doors.rs",
        "FNDA:1,_RNvNtCs9_5suite5doorss_5opens",
        "SF:/elsewhere/crates/one/tests/suite/doors.rs",
        "FNDA:1,_RNvNtCs9_5suite5doorss_5opens",
    ]);
    assert_eq!(found, Vec::<String>::new());
}
