#[cfg(unix)]
use std::path::Path;
#[cfg(unix)]
use std::process::{Command, Stdio};

#[cfg(unix)]
use crate::Tested;
#[cfg(unix)]
use crate::orphans::{child_arguments, told};

#[cfg(unix)]
const LOUD: &str = "telemetry::loud_starter";
#[cfg(unix)]
const LOUD_FLAG: &str = "--loud";

#[cfg(unix)]
#[test]
fn loud_starter() -> Tested {
    if !told(LOUD_FLAG) {
        assert!(!told(LOUD_FLAG));
        return Ok(());
    }
    let arguments = ["-c", "printf '%s' \"$ORT_DISABLE_TELEMETRY\""].map(Into::into);
    let worker = sift_start::spawn(Path::new("/bin/sh"), &arguments, None)?;
    assert_eq!(String::from_utf8(worker.wait_with_output()?.stdout)?, "1");
    Ok(())
}

#[cfg(unix)]
#[test]
fn a_worker_is_started_with_the_telemetry_of_the_model_runtime_turned_off() -> Tested {
    let mut starter = Command::new(std::env::current_exe()?);
    starter.args(child_arguments(LOUD, LOUD_FLAG)).env("ORT_DISABLE_TELEMETRY", "0");
    let ended = starter.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).output()?;
    assert!(ended.status.success(), "{}{}", String::from_utf8(ended.stdout)?, String::from_utf8(ended.stderr)?);
    Ok(())
}
