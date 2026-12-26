use crate::guard::{assert_answers, free, kept, shell};

#[test]
fn git_in_its_reading_forms_passes_and_in_its_writing_ones_does_not() {
    let rows = [
        ("git tag -n5", free()),
        ("git tag -n5 v1", free()),
        ("git tag -l 'v*'", free()),
        ("git tag --sort -creatordate", free()),
        ("git branch --sort -committerdate", free()),
        ("git branch -a --sort=-committerdate", free()),
        ("git branch --format '%(refname)'", free()),
        ("git ls-remote origin", free()),
        ("git ls-remote --exit-code origin main", free()),
        ("git tag v1", kept("git tag")),
        ("git branch -D x", kept("git branch")),
        ("git branch --sort -committerdate new", kept("git branch")),
    ];
    assert_answers(shell, &rows);
}

#[test]
fn cargo_runs_no_alias_given_on_its_line_and_no_verb_of_vet_that_writes() {
    let rows = [
        ("cargo --config 'alias.s=\"run -p xtask --\"' s seal", kept("cargo --config with an alias")),
        ("cargo --config=alias.s=\"x\" s", kept("cargo --config with an alias")),
        ("cargo vet certify serde 1.0.0", kept("cargo vet certify")),
        ("cargo vet prune", kept("cargo vet prune")),
        ("cargo --config net.retry=3 check", free()),
        ("cargo vet", free()),
        ("cargo vet check", free()),
        ("cargo vet suggest", free()),
        ("cargo vet --locked", free()),
        ("timeout 60 ./sift-model pack models/patch", free()),
    ];
    assert_answers(shell, &rows);
}
