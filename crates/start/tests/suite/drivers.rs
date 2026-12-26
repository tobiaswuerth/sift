use std::path::PathBuf;

use sift_start::probers;

use crate::Tested;

fn asked(system: Option<PathBuf>) -> Vec<(PathBuf, bool)> {
    probers(system).into_iter().map(|prober| (prober.program, prober.hosted)).collect()
}

#[test]
fn a_gpu_is_asked_for_in_the_folder_the_system_names_and_a_hosted_linux_asks_its_host_first() -> Tested {
    let system = std::path::absolute("made-up-system")?;
    if cfg!(windows) {
        let own = (system.join("System32").join("nvidia-smi.exe"), false);
        assert_eq!(asked(Some(system)), [own]);
        assert_eq!(asked(Some(PathBuf::from("made-up-system"))), []);
        assert_eq!(asked(None), []);
    } else {
        let hosted = (PathBuf::from("/usr/lib/wsl/lib/nvidia-smi"), true);
        let own = (PathBuf::from("/usr/bin/nvidia-smi"), false);
        assert_eq!(asked(Some(system)), [hosted.clone(), own.clone()]);
        assert_eq!(asked(None), [hosted, own]);
    }
    Ok(())
}
