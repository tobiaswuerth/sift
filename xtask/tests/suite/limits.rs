use std::fs;

use crate::{Tested, real_root};

const CLIPPY: &str = r#"
too-many-lines-threshold = 50
too-many-arguments-threshold = 5
cognitive-complexity-threshold = 15
excessive-nesting-threshold = 4
max-fn-params-bools = 0
max-struct-bools = 2
min-ident-chars-threshold = 1
allow-renamed-params-for = ["core::fmt::Debug", "core::fmt::Display", "syn::visit::Visit", ".."]
"#;
const RUNNER: &str = r#"
[profile.default]
fail-fast = false
slow-timeout = { period = "10s", terminate-after = 1 }
leak-timeout = { period = "2s", result = "fail" }
junit = { path = "times.xml" }

[[profile.default.overrides]]
filter = 'package(sift-infer) | (package(sift-engine) & test(/meaning|syncs/)) | (package(sift-sync) & test(/merge_crash|killed/))'
test-group = 'heavy'

[[profile.default.overrides]]
filter = 'package(xtask) & test(/^(commits|guard_after|guard_events|guard_worktrees|hooked|leaving|pushes|pushes_many)::/)'
test-group = 'spawning'

[[profile.default.overrides]]
filter = 'test(/^heavy::/)'
test-group = 'long'

[[profile.default.overrides]]
filter = 'package(sift-cli) & test(/^reading::a_real_worker/)'
threads-required = 'num-test-threads'

[profile.mutants]
fail-fast = true

[test-groups.heavy]
max-threads = 4

[test-groups.spawning]
max-threads = 3

[test-groups.long]
max-threads = 6
"#;
const GROUPS: [&str; 3] = ["all", "nursery", "pedantic"];
const LINTS: &str = "\
    allow_attributes arithmetic_side_effects allow_attributes_without_reason as_conversions \
    assertions_on_result_states clone_on_ref_ptr cognitive_complexity dbg_macro error_impl_error \
    excessive_nesting exit expect_used format_push_string get_unwrap host_endian_bytes \
    if_then_some_else_none indexing_slicing infinite_loop iter_over_hash_type let_underscore_must_use \
    map_err_ignore mem_forget min_ident_chars missing_asserts_for_indexing multiple_inherent_impl \
    mutex_atomic panic partial_pub_fields print_stderr print_stdout pub_without_shorthand \
    redundant_type_annotations renamed_function_params rest_pat_in_fully_bound_structs same_name_method \
    semicolon_outside_block shadow_unrelated str_to_string string_slice todo try_err unimplemented \
    unreachable unwrap_in_result unwrap_used verbose_file_reads wildcard_enum_match_arm";
const OFF: [&str; 5] = [
    "missing_errors_doc",
    "missing_panics_doc",
    "redundant_pub_crate",
    "significant_drop_tightening",
    "unused_result_ok",
];
const COMPILER: &str = r#"
unsafe_code = "deny"
unreachable_pub = "deny"
elided_lifetimes_in_paths = "deny"
let_underscore_drop = "deny"
redundant_lifetimes = "deny"
single_use_lifetimes = "deny"
trivial_casts = "deny"
unexpected_cfgs = { level = "deny", check-cfg = ["cfg(mail_parser_checked_str)"] }
unit_bindings = "deny"
unused_lifetimes = "deny"
warnings = { level = "deny", priority = -1 }
"#;

fn held(path: &str) -> Result<toml::Value, Box<dyn std::error::Error>> {
    Ok(toml::from_str(&fs::read_to_string(real_root().join(path))?)?)
}

#[test]
fn the_limits_that_clippy_measures_are_the_ones_the_documents_name() -> Tested {
    assert_eq!(held("clippy.toml")?, toml::from_str::<toml::Value>(CLIPPY)?);
    Ok(())
}

#[test]
fn a_test_has_ten_seconds_a_leak_fails_it_and_nothing_is_run_again() -> Tested {
    assert_eq!(held(".config/nextest.toml")?, toml::from_str::<toml::Value>(RUNNER)?);
    Ok(())
}

#[test]
fn every_word_by_which_the_runner_finds_its_heavy_tests_names_a_file_or_a_test_of_that_crate() -> Tested {
    for (krate, words) in
        [("engine", ["meaning", "syncs"]), ("sync", ["merge_crash", "killed"]), ("cli", ["reading", "a_real_worker"])]
    {
        let suite = format!("crates/{krate}/tests/suite");
        let mut names = String::new();
        for path in xtask::files::walked(real_root(), &suite)? {
            let text = fs::read_to_string(real_root().join(&path))?;
            let tests = text.lines().filter_map(|line| line.strip_prefix("fn ")).collect::<Vec<&str>>().join("\n");
            names.extend([path.as_str(), "\n", tests.as_str(), "\n"]);
        }
        let unmet: Vec<&str> = words.into_iter().filter(|word| !names.contains(word)).collect();
        assert_eq!(unmet, Vec::<&str>::new(), "{krate}");
    }
    Ok(())
}

#[test]
fn the_lints_that_are_on_and_the_five_that_are_off_are_the_ones_agreed() -> Tested {
    let root = held("Cargo.toml")?;
    let lints = root.get("workspace").and_then(|workspace| workspace.get("lints")).ok_or("the workspace has lints")?;
    assert_eq!(lints.get("rust"), Some(&toml::from_str::<toml::Value>(COMPILER)?));
    let on = LINTS.split(' ').map(|name| format!("{name} = \"deny\"\n"));
    let whole = GROUPS.iter().map(|name| format!("{name} = {{ level = \"deny\", priority = -1 }}\n"));
    let off = OFF.iter().map(|name| format!("{name} = \"allow\"\n"));
    let agreed: String = whole.chain(on).chain(off).collect();
    assert_eq!(lints.get("clippy"), Some(&toml::from_str::<toml::Value>(&agreed)?));
    Ok(())
}
