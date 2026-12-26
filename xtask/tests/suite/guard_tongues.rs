use crate::guard::{assert_answers, free, held, kept};
use crate::guard_forms::powershell;

#[test]
fn a_brace_or_an_assignment_glued_to_a_word_hides_no_command_of_powershell() {
    let rows = [
        ("try{git commit -m x}catch{}", kept("git commit")),
        ("try{ Remove-Item proof/ledger/core.txt }catch{}", held("proof")),
        ("if($a){ls}else{ri proof/seal}", held("proof")),
        ("Get-ChildItem docs | ForEach-Object{ri proof/seal}", held("proof")),
        ("function f{ri proof/seal}; f", held("proof")),
        ("$out=git push", kept("git push")),
        ("$x=Remove-Item proof/seal", held("proof")),
        ("$x+=ri proof/seal", held("proof")),
        ("[string]$x = ri proof/seal", held("proof")),
        ("$x=(ri proof/seal)", held("proof")),
        ("$h=@{}; git push", kept("git push")),
        ("$a = @{ x = 1 }\ngit commit -m x", kept("git commit")),
        ("& { git push }", kept("git push")),
        (". { ri proof/seal }", held("proof")),
        ("Copy-Item notes.md `\n  proof/seal", held("proof")),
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
        ("Set-Content proof/seal 'x'", held("proof")),
        ("Set-Content docs/a.md,proof/seal 'x'", held("proof")),
        ("Add-Content proof/seal 'docs/a.md'", held("proof")),
        ("Set-Content -Value 'docs/a.md' proof/seal", held("proof")),
        ("'x' | Set-Content proof/seal", held("proof")),
        ("Set-Content -LiteralPath proof/seal -Value x", held("proof")),
        ("Out-File proof/x -InputObject 'x'", held("proof")),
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
        ("[IO.File]::SetLastWriteTime('proof/seal', $now)", held("proof")),
        ("[IO.File]::WriteAllText('proof/seal', 'x')", held("proof")),
        ("$w = New-Object IO.StreamWriter proof/seal", held("proof")),
        ("New-Object IO.StreamWriter('proof/seal')", held("proof")),
        ("New-Object System.IO.StreamWriter 'proof/seal'", held("proof")),
        ("[IO.StreamWriter]::new('proof/seal')", held("proof")),
        ("New-Object IO.FileStream proof/seal, Create", held("proof")),
    ];
    assert_answers(powershell, &rows);
}

#[test]
fn an_option_of_powershell_is_known_in_any_case_and_behind_any_dash() {
    let rows = [
        ("Compress-Archive -CompressionLevel Optimal docs proof/a.zip", held("proof")),
        ("Export-Csv -Delimiter ';' proof/x.csv", held("proof")),
        ("Export-Csv -delimiter ';' proof/x.csv", held("proof")),
        ("Out-File -Width 200 proof/x", held("proof")),
        ("Copy-Item -destination proof docs/a.md", held("proof")),
        ("Copy-Item -Dest proof docs/a.md", held("proof")),
        ("Copy-Item –Destination proof docs/a.md", held("proof")),
        ("Copy-Item —Destination proof docs/a.md", held("proof")),
        ("Compress-Archive -CompressionLevel Optimal docs target/a.zip", free()),
        ("Export-Csv -DELIMITER ';' docs/x.csv", free()),
    ];
    assert_answers(powershell, &rows);
}

#[test]
fn the_next_spelling_beside_a_mended_one_is_read_too() {
    let rows = [
        ("Remove-Item<#x#>proof/seal", held("proof")),
        ("(cd proof); ri seal", held("proof")),
        ("Start-Process -FilePath powershell -ArgumentList '-Command ri proof/seal'", held("proof")),
        ("Start-Process git -ArgumentList 'push'", kept("git push")),
        ("Start-Process -WorkingDirectory docs -FilePath git -ArgumentList 'push'", kept("git push")),
        ("'ri proof/seal' | powershell -NoProfile -Command -", held("proof")),
        ("ls<#x#>docs", free()),
        ("(cd docs); ri seal", free()),
        ("Start-Process -FilePath notepad docs/a.md", free()),
    ];
    assert_answers(powershell, &rows);
    let by_provider = format!("Remove-Item FileSystem::{}/proof/seal", crate::guard::ROOT);
    assert_answers(powershell, &[(by_provider.as_str(), held("proof"))]);
}
