use crate::guard::{assert_answers, free, held, shell};
use crate::guard_forms::powershell;

#[test]
fn a_search_or_a_list_that_names_no_folder_stands_for_the_folder_of_the_shell() {
    let rows = [
        ("git grep -l foo | xargs sed -i 's/foo/bar/'", held("xtask")),
        ("rg -l foo | xargs sed -i 's/foo/bar/'", held("xtask")),
        ("grep -rl foo | xargs sed -i 's/foo/bar/'", held("xtask")),
        ("git ls-files | xargs sed -i 's/foo/bar/'", held("xtask")),
        ("fd -e rs | xargs sed -i 's/a/b/'", held("xtask")),
        ("sed -i 's/foo/bar/' $(git grep -l foo)", held("xtask")),
        ("sed -i 's/foo/bar/' $(rg -l foo)", held("xtask")),
        ("rm $(ls)", held("xtask")),
        ("git grep -l foo proof | xargs sed -i s/a/b/", held("proof")),
        ("sed -i s/a/b/ $(git ls-files xtask)", held("xtask")),
        ("git grep -l foo docs | xargs sed -i 's/foo/bar/'", free()),
        ("git grep -l foo -- docs crates | xargs sed -i s/a/b/", free()),
        ("git ls-files -z docs | xargs -0 sed -i s/a/b/", free()),
        ("rg -l foo docs | xargs sed -i 's/foo/bar/'", free()),
        ("grep -rl foo docs crates | xargs sed -i 's/foo/bar/'", free()),
        ("sed -i 's/foo/bar/' $(git grep -l foo docs)", free()),
        ("sed -i s/a/b/ $(rg -l foo docs)", free()),
        ("rm $(git ls-files docs)", free()),
        ("git grep -l foo | xargs wc -l", free()),
        ("rg -l foo | wc -l", free()),
    ];
    assert_answers(shell, &rows);
}

#[test]
fn a_git_lister_names_its_folders_only_in_the_forms_the_guard_knows() {
    let rows = [
        ("git grep -l -e a -e b | xargs sed -i s/a/b/", held("xtask")),
        ("git -C docs grep -l foo x | xargs sed -i s/a/b/", held("xtask")),
        ("git diff --name-only | xargs sed -i s/a/b/", held("xtask")),
        ("git grep -li foo docs | xargs sed -i s/a/b/", held("xtask")),
        ("git grep -l -i --cached foo docs | xargs sed -i s/a/b/", free()),
        ("git ls-files --others --exclude-standard docs | xargs rm", free()),
        ("git ls-files --others --exclude-standard | xargs rm", held("xtask")),
    ];
    assert_answers(shell, &rows);
}

#[test]
fn the_mark_that_xargs_and_find_fill_is_read_wherever_it_stands() {
    let rows = [
        ("echo proof/seal | xargs -I % rm %", held("proof")),
        ("echo proof/seal | xargs -I F rm F", held("proof")),
        ("echo proof/seal | xargs --replace=@ rm @", held("proof")),
        ("echo proof/seal | xargs -i rm {}", held("proof")),
        ("echo proof/seal | xargs --replace rm {}", held("proof")),
        ("find proof -type f -exec sh -c 'rm {}' \\;", held("proof")),
        ("ls proof/* | xargs -I{} sh -c 'rm {}'", held("proof")),
        ("echo docs/a.md | xargs -I % rm %", free()),
        ("find docs -type f -exec sh -c 'rm {}' \\;", free()),
    ];
    assert_answers(shell, &rows);
}

#[test]
fn a_lister_that_feeds_a_writer_of_powershell_stands_for_its_whole_folder() {
    let rows = [
        ("Get-ChildItem | Remove-Item", held("xtask")),
        ("ls | Clear-Content", held("xtask")),
        ("Get-ChildItem proof/ledger | Clear-Content", held("proof")),
        ("Get-Item proof/seal | Set-Content -Value x", held("proof")),
        ("Get-Item proof/seal | Rename-Item -NewName x", held("proof")),
        ("Get-ChildItem docs | Remove-Item", free()),
        ("ls docs | Set-Content -Value x", free()),
        ("Get-Item docs/a.md | Set-Content -Value x", free()),
        ("ls docs | Set-Content -Path proof/seal", held("proof")),
    ];
    assert_answers(powershell, &rows);
}

#[test]
fn a_path_joined_in_brackets_is_read_as_the_path_it_makes() {
    let rows = [
        ("Remove-Item (Join-Path . proof/seal)", held("proof")),
        ("Remove-Item (Join-Path docs a.md)", free()),
        ("Get-Content (Join-Path . proof/seal)", free()),
    ];
    assert_answers(powershell, &rows);
}
