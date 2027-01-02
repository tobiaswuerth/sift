use std::collections::BTreeSet;
use std::path::Path;

use sift_core::hash::ContentHash;
use sift_model::libraries::{Libraries, Library, ModelRoute, Needed, Packing, System, Wheel, folder, routes_provided};
use sift_model::provided::PROVIDED;
use sift_model::supplied::{LIBRARIES, folders, providers_folder, supplied};

const DIGEST: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
const ENGINE: Library = Library {
    name: "engine.bin",
    first: 10,
    packed: 40,
    packing: Packing::Deflated,
    length: 90,
    digest: DIGEST,
    generation: None,
};
const BUILDER_89: Library = Library { name: "builder_sm89.bin", generation: Some("sm89"), ..ENGINE };
const BUILDER_120: Library = Library { name: "builder_sm120.bin", generation: Some("sm120"), ..ENGINE };
const WHEEL: Wheel =
    Wheel { address: "https://example.org/libraries.whl", length: 50, libraries: &[ENGINE, BUILDER_89, BUILDER_120] };
const MADE: Libraries = Libraries {
    route: ModelRoute::Rtx,
    system: System::Linux,
    speed: 10,
    memory: 1,
    least_driver: "590.48.01",
    generations: &["sm120", "sm89"],
    hosted: false,
    waits: None,
    wheels: &[WHEEL],
};

fn names(libraries: &Libraries, generation: &str) -> Vec<&'static str> {
    libraries.needed(generation).iter().map(|needed| needed.library.name).collect()
}

fn plain(name: &str) -> bool {
    let letters = |step: &str| {
        !step.starts_with('.') && step.bytes().all(|letter| letter.is_ascii_alphanumeric() || b"._-".contains(&letter))
    };
    name.split('/').all(|step| !step.is_empty() && letters(step))
}

fn faults_in(wheel: &Wheel, library: &Library) -> Vec<&'static str> {
    let stored = library.packing == Packing::Stored;
    let claims = [
        (plain(library.name), "its name is no plain path"),
        (library.length > 0 && library.packed > 0, "it is empty"),
        (library.first.saturating_add(library.packed) < wheel.length, "it ends after its archive"),
        (!stored || library.packed == library.length, "it is stored with another length than its own"),
        (ContentHash::parsed(library.digest).is_some(), "its digest is none"),
    ];
    claims.into_iter().filter(|(holds, _)| !holds).map(|(_, fault)| fault).collect()
}

fn faults(libraries: &Libraries) -> Vec<String> {
    let mut faults = Vec::new();
    let mut seen = BTreeSet::new();
    for wheel in libraries.wheels {
        if !wheel.address.starts_with("https://") {
            faults.push(format!("{} is no HTTPS address", wheel.address));
        }
        for library in wheel.libraries {
            faults.extend(faults_in(wheel, library).iter().map(|fault| format!("{}: {fault}", library.name)));
            if !seen.insert(library.name) {
                faults.push(format!("{} is listed twice", library.name));
            }
        }
    }
    faults
}

#[test]
fn every_library_sift_lists_lies_inside_its_archive_under_a_name_and_a_digest_of_its_own() {
    assert_eq!(LIBRARIES.iter().flat_map(faults).collect::<Vec<String>>(), Vec::<String>::new());
    let two = Library { name: "../engine.bin", length: 0, digest: "short", packing: Packing::Stored, ..ENGINE };
    let wheel = Wheel { address: "http://example.org/a", libraries: vec![two, two].leak(), ..WHEEL };
    let found = faults(&Libraries { wheels: vec![wheel].leak(), ..MADE });
    assert_eq!(found.len(), 12, "{found:?}");
}

#[test]
fn each_route_is_listed_once_for_each_system_with_the_memory_it_takes() {
    let routes: Vec<String> =
        LIBRARIES.iter().map(|each| format!("{} {:?} {}", each.route.word(), each.system, each.memory)).collect();
    let wanted = [
        "tensorrt Windows 15400000000",
        "rtx Windows 3340000000",
        "cpu Windows 0",
        "tensorrt Linux 15400000000",
        "rtx Linux 3340000000",
        "cpu Linux 0",
    ];
    assert_eq!(routes, wanted);
}

#[test]
fn a_route_is_named_by_one_word_and_gives_way_to_the_slower_ones_in_order() {
    let given = ["tensorrt", "rtx", "cpu", "auto", "gpu", "RTX", ""].map(ModelRoute::named);
    let known = [Some(ModelRoute::TensorRt), Some(ModelRoute::Rtx), Some(ModelRoute::Cpu)];
    assert_eq!(given, [known[0], known[1], known[2], None, None, None, None]);
    let slower = known.iter().flatten().map(|route| route.slower().map(ModelRoute::word).collect::<Vec<_>>());
    assert_eq!(slower.collect::<Vec<_>>(), [vec!["rtx", "cpu"], vec!["cpu"], vec![]]);
    assert_eq!(ModelRoute::default(), ModelRoute::Cpu);
}

#[test]
fn tensorrt_needs_its_ten_libraries_their_licences_and_the_builder_of_the_gpus_own_generation() {
    let windows = LIBRARIES.first().map(|libraries| names(libraries, "sm89"));
    let wanted = vec![
        "licences/onnxruntime.txt",
        "onnxruntime.dll",
        "onnxruntime_providers_cuda.dll",
        "onnxruntime_providers_shared.dll",
        "onnxruntime_providers_tensorrt.dll",
        "cublas64_13.dll",
        "cublasLt64_13.dll",
        "licences/cublas.txt",
        "cudnn64_9.dll",
        "cudnn_graph64_9.dll",
        "licences/cudnn.txt",
        "licences/tensorrt.txt",
        "nvinfer_builder_resource_sm89_10.dll",
        "nvinfer_10.dll",
        "nvonnxparser_10.dll",
    ];
    assert_eq!(windows, Some(wanted));
}

#[test]
fn each_library_of_a_linux_route_lies_under_the_name_by_which_the_others_ask_for_it() {
    let of = |route: ModelRoute| {
        let table = LIBRARIES.iter().find(|table| table.route == route && table.system == System::Linux);
        table.map(|table| names(table, "sm89"))
    };
    let tensorrt = vec![
        "licences/onnxruntime.txt",
        "libonnxruntime.so.1.32.0",
        "libonnxruntime_providers_cuda.so",
        "libonnxruntime_providers_shared.so",
        "libonnxruntime_providers_tensorrt.so",
        "libcublas.so.13",
        "libcublasLt.so.13",
        "licences/cublas.txt",
        "libcudnn.so.9",
        "libcudnn_graph.so.9",
        "licences/cudnn.txt",
        "libcudart.so.13",
        "licences/cudart.txt",
        "libnvinfer.so.10",
        "libnvinfer_builder_resource_sm89.so.10.16.1",
        "libnvonnxparser.so.10",
        "licences/tensorrt.txt",
    ];
    let rtx = vec![
        "libcudart.so.13",
        "libonnxruntime_providers_nv_tensorrt_rtx.so",
        "libtensorrt_onnxparser_rtx.so.1",
        "libtensorrt_plugins.so",
        "libtensorrt_rtx.so.1",
        "libtensorrt_shim.so",
    ];
    assert_eq!([ModelRoute::TensorRt, ModelRoute::Rtx].map(of), [Some(tensorrt), Some(rtx)]);
}

#[test]
fn a_file_made_for_one_generation_of_gpus_is_needed_for_that_generation_alone_and_the_folder_differs() {
    assert_eq!(names(&MADE, "sm89"), ["engine.bin", "builder_sm89.bin"]);
    assert_eq!(names(&MADE, "sm120"), ["engine.bin", "builder_sm120.bin"]);
    assert_eq!(names(&MADE, "sm75"), ["engine.bin"]);
    let folders = ["sm89", "sm89", "sm120"].map(|generation| folder(ModelRoute::Rtx, &MADE.needed(generation)));
    let [one, same, other] = &folders;
    assert_eq!((one == same, one == other), (true, false));
    assert!(one.starts_with("rtx-") && one.len() == "rtx-".len() + DIGEST.len(), "{one}");
    assert_eq!(MADE.kinds(), [MADE.needed("sm120"), MADE.needed("sm89")]);
    let general = Wheel { libraries: &[ENGINE], ..WHEEL };
    let plain = Libraries { wheels: vec![general].leak(), ..MADE };
    assert_eq!(plain.kinds(), [plain.needed("sm89")]);
}

#[test]
fn the_processor_needs_the_runtimes_library_and_its_licence_alone_on_every_machine() {
    let of = |system: System| {
        let table = LIBRARIES.iter().find(|table| table.route == ModelRoute::Cpu && table.system == system);
        table.map(|table| (table.kinds().len(), names(table, "")))
    };
    assert_eq!(of(System::Windows), Some((1, vec!["licences/onnxruntime.txt", "onnxruntime.dll"])));
    assert_eq!(of(System::Linux), Some((1, vec!["licences/onnxruntime.txt", "libonnxruntime.so.1.32.0"])));
}

#[test]
fn the_libraries_of_this_system_are_found_by_their_route() {
    let routes = [ModelRoute::TensorRt, ModelRoute::Rtx, ModelRoute::Cpu];
    assert_eq!(routes.map(|route| supplied(route).map(|held| held.route)), routes.map(Some));
    let systems: BTreeSet<String> =
        routes.iter().filter_map(|route| Some(format!("{:?}", supplied(*route)?.system))).collect();
    assert_eq!(systems, BTreeSet::from([if cfg!(windows) { "Windows" } else { "Linux" }.to_owned()]));
    assert_eq!(routes.map(|route| folders(route).len()), [4, 1, 1]);
}

fn unlisted(page: &str, entries: &[String]) -> Vec<String> {
    entries.iter().filter(|entry| !page.lines().any(|line| line.starts_with(entry.as_str()))).cloned().collect()
}

#[test]
fn the_documentation_lists_every_package_that_setup_fetches_with_its_version_and_licence() -> std::io::Result<()> {
    let page = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/interface.md"))?;
    let packed = |wheel: &Wheel| {
        let mut parts = wheel.address.rsplit('/').next().unwrap_or_default().split('-');
        let (name, version) = (parts.next().unwrap_or_default(), parts.next().unwrap_or_default());
        format!("| `{}` | {version} |", name.replace('_', "-"))
    };
    let wheels: Vec<String> = LIBRARIES.iter().flat_map(|table| table.wheels).map(packed).collect();
    assert_eq!(unlisted(&page, &wheels), Vec::<String>::new());
    let named = |line: &&str| PROVIDED.iter().any(|entry| line.starts_with(&format!("| `{}` | ", entry.name)));
    let licensed: Vec<bool> = page
        .lines()
        .filter(named)
        .map(|line| PROVIDED.iter().any(|entry| line.contains(&format!("[{}](https://", entry.licence))))
        .collect();
    assert_eq!(licensed, vec![true; PROVIDED.len()]);
    assert_eq!(unlisted(&page, &["| `no-such-package` | 1.0 |".to_owned()]).len(), 1);
    Ok(())
}

#[test]
fn a_library_that_is_needed_comes_with_its_archives_address_and_whole_length() {
    let wanted = [ENGINE, BUILDER_89].map(|library| Needed { address: WHEEL.address, whole: 50, library });
    assert_eq!(MADE.needed("sm89"), wanted);
}

#[test]
fn a_folder_of_libraries_is_named_anew_where_an_address_a_name_a_length_or_a_digest_differs() {
    const OTHER: &str = "1123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    let needed = |address, library| [Needed { address, whole: 50, library }];
    let one = folder(ModelRoute::Rtx, &needed(WHEEL.address, ENGINE));
    let others = [
        needed("https://example.org/newer.whl", ENGINE),
        needed(WHEEL.address, Library { name: "motor.bin", ..ENGINE }),
        needed(WHEEL.address, Library { length: 91, ..ENGINE }),
        needed(WHEEL.address, Library { digest: OTHER, ..ENGINE }),
    ];
    for other in others {
        assert_ne!(folder(ModelRoute::Rtx, &other), one, "{other:?}");
    }
    assert_eq!(folder(ModelRoute::Rtx, &needed(WHEEL.address, ENGINE)), one);
}

#[test]
fn a_route_with_engines_of_a_size_says_the_size_beside_its_name() {
    let said = [ModelRoute::TensorRt, ModelRoute::Rtx, ModelRoute::Cpu].map(|route| route.sized(16));
    assert_eq!(said, ["tensorrt, 16 rows at once", "rtx", "cpu"]);
}

#[test]
fn a_folder_provides_the_routes_whose_provider_lies_in_it() -> Result<(), Box<dyn std::error::Error>> {
    let provider = |route: ModelRoute| route.provider().map(str::to_owned).ok_or("no provider");
    let (engines, prepared) = (provider(ModelRoute::TensorRt)?, provider(ModelRoute::Rtx)?);
    let other = "onnxruntime.dll".to_owned();
    assert_eq!(routes_provided(&[]), []);
    assert_eq!(routes_provided(std::slice::from_ref(&other)), []);
    assert_eq!(routes_provided(&[other, prepared.clone()]), [ModelRoute::Rtx]);
    assert_eq!(routes_provided(&[prepared, engines]), [ModelRoute::TensorRt, ModelRoute::Rtx]);
    Ok(())
}

#[test]
fn providers_lie_in_the_folder_of_the_libraries_else_of_the_runtime_else_beside_the_program() {
    let (libraries, runtime) = (Some(Path::new("libraries")), Some(Path::new("runtime")));
    let program = Path::new("programs").join("sift-model");
    assert_eq!(providers_folder(libraries, runtime, &program), Path::new("libraries"));
    assert_eq!(providers_folder(None, runtime, &program), Path::new("runtime"));
    assert_eq!(providers_folder(None, None, &program), Path::new("programs"));
}
