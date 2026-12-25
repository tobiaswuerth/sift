use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use sift_core::held::locked;
use sift_infer::room::GpuAsked;
use sift_start::Prober;
use sift_store::clock::SystemClock;
use sift_testkit::programs::standing_in;

use crate::Tested;

const UNSAID: &str = "it names no free memory of the GPU that the runtime takes";
const UNSEEN: &str = "`CUDA_VISIBLE_DEVICES` shows the runtime no GPU";

fn told(asked: &GpuAsked) -> Result<u64, String> {
    asked.free(&SystemClock::default()).map_err(|fault| fault.to_string())
}

fn prober(program: &Path) -> Prober {
    Prober { program: program.to_owned(), hosted: false }
}

#[test]
fn the_first_program_that_answers_is_believed_and_else_the_last_says_why() -> Tested {
    let folder = tempfile::tempdir()?;
    let good = standing_in(folder.path(), "good", "3072, GPU-1a2b", 0)?;
    let failing = standing_in(folder.path(), "failing", "3072, GPU-1a2b", 9)?;
    let mute = standing_in(folder.path(), "mute", "No devices were found", 0)?;
    let gone = folder.path().join("gone");
    let asked = |programs: &[&PathBuf]| {
        let drivers = programs.iter().map(|program| prober(program)).collect();
        told(&GpuAsked { drivers, visible: None, ordered: false })
    };
    assert_eq!(asked(&[&gone, &failing, &good, &mute]), Ok(3 << 30));
    assert_eq!(asked(&[&mute, &good]), Err(UNSAID.to_owned()));
    assert_eq!(asked(&[&gone, &failing]), Err("it ended with the code 9".to_owned()));
    assert_eq!(asked(&[]), Err("this system has no program to ask".to_owned()));
    Ok(())
}

#[test]
fn the_gpu_that_the_runtime_takes_is_the_one_whose_free_memory_counts() -> Tested {
    let folder = tempfile::tempdir()?;
    let lines = if cfg!(windows) { "1024, GPU-1a2b&echo 2048, GPU-3c4d" } else { "1024, GPU-1a2b\n2048, GPU-3c4d" };
    let two = standing_in(folder.path(), "two", lines, 0)?;
    let asked = |visible: Option<&str>, ordered: bool| {
        told(&GpuAsked { drivers: vec![prober(&two)], visible: visible.map(str::to_owned), ordered })
    };
    assert_eq!([asked(None, true), asked(Some("0,1"), true)], [Ok(1 << 30), Ok(1 << 30)]);
    assert_eq!([asked(Some("1"), true), asked(Some(" 1 , 0"), true)], [Ok(2 << 30), Ok(2 << 30)]);
    assert_eq!(asked(Some("GPU-3c"), false), Ok(2 << 30));
    assert_eq!([asked(Some("7"), true), asked(Some("GPU-9"), true)], [0; 2].map(|_| Err(UNSAID.to_owned())));
    assert_eq!([asked(Some(""), true), asked(Some("-1"), true)], [0; 2].map(|_| Err(UNSEEN.to_owned())));
    let unordered = "this machine has several GPUs, and the runtime counts them in an order of its own: set \
                     `CUDA_DEVICE_ORDER` to `PCI_BUS_ID`, the order of the driver";
    assert_eq!([asked(None, false), asked(Some("1"), false)], [0; 2].map(|_| Err(unordered.to_owned())));
    Ok(())
}

#[test]
fn a_load_is_told_the_free_memory_and_hears_why_where_the_driver_does_not_say_it() -> Tested {
    let folder = tempfile::tempdir()?;
    let good = standing_in(folder.path(), "good", "3072, GPU-1a2b", 0)?;
    let heard: Arc<Mutex<Vec<String>>> = Arc::default();
    let asked = |drivers: Vec<Prober>| {
        let hearing = Arc::clone(&heard);
        let gpu = GpuAsked { drivers, visible: None, ordered: false };
        let room = gpu.room(Arc::new(SystemClock::default()), move |fault| locked(&hearing).push(fault.to_string()));
        room()
    };
    assert_eq!(asked(vec![prober(&good)]), Some(3 << 30));
    assert_eq!(*locked(&heard), Vec::<String>::new());
    assert_eq!(asked(Vec::new()), None);
    assert_eq!(*locked(&heard), ["this system has no program to ask"]);
    Ok(())
}
