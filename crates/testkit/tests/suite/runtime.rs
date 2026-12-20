use sift_testkit::runtime::open_from;

#[test]
fn a_missing_runtime_library_names_the_environment_variable() {
    let error = open_from(None).err().map(|refusal| refusal.to_string());
    assert_eq!(error.as_deref(), Some("ORT_DYLIB_PATH names no runtime: run `cargo xtask gate tools`"));
}

#[test]
fn a_runtime_library_that_cannot_load_names_the_path_and_cause() -> Result<(), Box<dyn std::error::Error>> {
    let folder = tempfile::tempdir()?;
    let missing = folder.path().join("absent-library.so");
    let error = open_from(Some(missing.clone())).err().map(|refusal| refusal.to_string());
    let Some(said) = error else { return Err("the absent library opened".into()) };
    assert!(said.starts_with(&format!("the runtime library {} cannot be loaded: ", missing.display())), "{said}");
    Ok(())
}
