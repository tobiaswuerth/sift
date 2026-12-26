use crate::guard::{assert_answers, free, kept};
use crate::guard_forms::powershell;

#[test]
fn a_brace_or_an_assignment_glued_to_a_word_hides_no_command_of_powershell() {
    let rows = [
        ("try{git commit -m x}catch{}", kept("git commit")),
        ("try{ git push }catch{}", kept("git push")),
        ("if($a){ls}else{git push}", kept("git push")),
        ("Get-ChildItem docs | ForEach-Object{git push}", kept("git push")),
        ("function f{git push}; f", kept("git push")),
        ("$out=git push", kept("git push")),
        ("$x=git push", kept("git push")),
        ("$x+=git push", kept("git push")),
        ("[string]$x = git push", kept("git push")),
        ("$x=(git push)", kept("git push")),
        ("$h=@{}; git push", kept("git push")),
        ("$a = @{ x = 1 }\ngit commit -m x", kept("git commit")),
        ("& { git push }", kept("git push")),
        (". { git push }", kept("git push")),
        ("Copy-Item notes.md `\n  proof/seal", free()),
        ("$x=git status", free()),
        ("try{ls docs}catch{}", free()),
        ("${name}=1; ls", free()),
        ("@{a=1}; ls docs", free()),
        ("$x = @{ path = 'docs' }; ls", free()),
        ("$out=ls docs", free()),
    ];
    assert_answers(powershell, &rows);
}

#[test]
fn a_text_given_to_a_content_writer_by_position_is_no_path() {
    let rows = [
        ("Set-Content docs/a.js '// generated'", free()),
        ("Set-Content target/x.txt 'x: 1'", free()),
        ("Add-Content docs/a.md 'proof/ledger holds the hashes'", free()),
        ("Set-Content crates/one/src/a.rs 'let one = Shape { ..Shape::default() };'", free()),
        ("Set-Content docs/a.md 'x' -NoNewline", free()),
        ("Set-Content -Path docs/a.md -Value 'proof/seal'", free()),
        ("Set-Content proof/seal 'x'", free()),
        ("Set-Content docs/a.md,proof/seal 'x'", free()),
        ("Add-Content proof/seal 'docs/a.md'", free()),
        ("Set-Content -Value 'docs/a.md' proof/seal", free()),
        ("'x' | Set-Content proof/seal", free()),
        ("Set-Content -LiteralPath proof/seal -Value x", free()),
        ("Out-File proof/x -InputObject 'x'", free()),
    ];
    assert_answers(powershell, &rows);
}

#[test]
fn a_git_variable_set_in_powershell_counts_however_it_is_set() {
    let rows = [
        ("$env:GIT_EXTERNAL_DIFF = './p.cmd'; git diff", kept("git environment")),
        ("Set-Item Env:GIT_EXTERNAL_DIFF ./p.cmd; git diff", kept("git environment")),
        ("si env:GIT_EXTERNAL_DIFF p; git diff", kept("git environment")),
        ("$env:GIT_DIR = 'x'; git log", kept("git environment")),
        ("New-Item Env:GIT_DIR -Value x; git log", kept("git environment")),
        ("[Environment]::SetEnvironmentVariable('GIT_DIR', 'x'); git log", kept("git environment")),
        ("$env:GIT_PAGER = 'cat'; git log", free()),
        ("$env:GIT_PAGER='cat'; git log", free()),
        ("Set-Item Env:GIT_PAGER cat; git log", free()),
        ("$env:PAGER = 'cat'; git log", free()),
        ("$env:git_dir = '..'; git status", kept("git environment")),
        ("$env:Git_Work_Tree='..'; git status", kept("git environment")),
        ("[Environment]::SetEnvironmentVariable('git_dir', 'x'); git log", kept("git environment")),
        ("bash -c 'ls'; $env:git_dir = '..'; git status", kept("git environment")),
        ("$env:git_pager = 'cat'; git log", free()),
        ("$env:GIT_ROOT = git rev-parse --show-toplevel; git -C $env:GIT_ROOT log", free()),
        ("$git_dir = git rev-parse --git-dir; git status", free()),
    ];
    assert_answers(powershell, &rows);
}

#[test]
fn a_method_that_only_asks_is_no_write_and_an_object_made_to_write_is_one() {
    let rows = [
        ("[IO.File]::GetLastWriteTime('proof/seal')", free()),
        ("[IO.File]::GetLastWriteTimeUtc('proof/seal')", free()),
        ("[IO.Directory]::GetLastWriteTime('proof')", free()),
        ("New-Object IO.StreamReader proof/seal", free()),
        ("New-Object Text.StringBuilder", free()),
        ("$r = New-Object IO.StreamReader docs/a.md", free()),
        ("New-Object IO.StreamWriter docs/a.md", free()),
        ("[IO.File]::SetLastWriteTime('proof/seal', $now)", free()),
        ("[IO.File]::WriteAllText('proof/seal', 'x')", free()),
        ("$w = New-Object IO.StreamWriter proof/seal", free()),
        ("New-Object IO.StreamWriter('proof/seal')", free()),
        ("New-Object System.IO.StreamWriter 'proof/seal'", free()),
        ("[IO.StreamWriter]::new('proof/seal')", free()),
        ("New-Object IO.FileStream proof/seal, Create", free()),
    ];
    assert_answers(powershell, &rows);
}

#[test]
fn an_option_of_powershell_is_known_in_any_case_and_behind_any_dash() {
    let rows = [
        ("Compress-Archive -CompressionLevel Optimal docs proof/a.zip", free()),
        ("Export-Csv -Delimiter ';' proof/x.csv", free()),
        ("Export-Csv -delimiter ';' proof/x.csv", free()),
        ("Out-File -Width 200 proof/x", free()),
        ("Copy-Item -destination proof docs/a.md", free()),
        ("Copy-Item -Dest proof docs/a.md", free()),
        ("Copy-Item –Destination proof docs/a.md", free()),
        ("Copy-Item —Destination proof docs/a.md", free()),
        ("Compress-Archive -CompressionLevel Optimal docs target/a.zip", free()),
        ("Export-Csv -DELIMITER ';' docs/x.csv", free()),
    ];
    assert_answers(powershell, &rows);
}

#[test]
fn the_next_spelling_beside_a_mended_one_is_read_too() {
    let rows = [
        ("Remove-Item<#x#>proof/seal", free()),
        ("(cd proof); ri seal", free()),
        ("Start-Process -FilePath powershell -ArgumentList '-Command git push'", kept("git push")),
        ("Start-Process git -ArgumentList 'push'", kept("git push")),
        ("Start-Process -WorkingDirectory docs -FilePath git -ArgumentList 'push'", kept("git push")),
        ("'git push' | powershell -NoProfile -Command -", kept("git push")),
        ("ls<#x#>docs", free()),
        ("(cd docs); ri seal", free()),
        ("Start-Process -FilePath notepad docs/a.md", free()),
    ];
    assert_answers(powershell, &rows);
    let by_provider = format!("Remove-Item FileSystem::{}/proof/seal", crate::guard::ROOT);
    assert_answers(powershell, &[(by_provider.as_str(), free())]);
}
