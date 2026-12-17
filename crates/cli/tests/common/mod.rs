use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;

pub(crate) fn binary() -> PathBuf {
    let packaged = std::env::var("SIFT_PACKAGED").ok().map(|path| {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        root.join(format!("{path}{}", std::env::consts::EXE_SUFFIX))
    });
    packaged.unwrap_or_else(|| PathBuf::from(env!("CARGO_BIN_EXE_sift")))
}

pub(crate) fn sift(store: &Path, arguments: &[&str]) -> Result<Output, std::io::Error> {
    Command::new(binary()).arg("--store").arg(store).args(arguments).output()
}

pub(crate) fn shown(output: &Output, pointers: &[&str]) -> Result<Vec<Value>, serde_json::Error> {
    let value: Value = serde_json::from_slice(&output.stdout)?;
    Ok(pointers.iter().map(|pointer| value.pointer(pointer).cloned().unwrap_or(Value::Null)).collect())
}
