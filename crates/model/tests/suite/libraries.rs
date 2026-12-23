use std::collections::{BTreeMap, BTreeSet};

use sift_core::hash::ContentHash;
use sift_model::libraries::{Libraries, Library, ModelRoute, Packing, System, Wheel, folder};
use sift_model::supplied::{LIBRARIES, folders, supplied};
use sift_model::terms::LicenceTerms;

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
const TERMS: LicenceTerms = LicenceTerms {
    name: "Harbour-1.0",
    publisher: "Harbour Works",
    page: "https://example.org/licence",
    text: None,
    remark: None,
};
const WHEEL: Wheel = Wheel {
    address: "https://example.org/libraries.whl",
    length: 50,
    terms: TERMS,
    libraries: &[ENGINE, BUILDER_89, BUILDER_120],
};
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
        if wheel.terms.text.is_some_and(|text| wheel.libraries.iter().all(|library| library.name != text)) {
            faults.push(format!("{} holds no text of its licence", wheel.address));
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
        "rtx Windows 2100000000",
        "tensorrt Linux 15400000000",
        "rtx Linux 2100000000",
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
fn the_libraries_of_this_system_are_found_by_their_route_and_the_cpu_needs_none() {
    let words = [ModelRoute::TensorRt, ModelRoute::Rtx].map(|route| supplied(route).map(|held| held.route));
    assert_eq!(words, [Some(ModelRoute::TensorRt), Some(ModelRoute::Rtx)]);
    let systems: BTreeSet<String> = [ModelRoute::TensorRt, ModelRoute::Rtx]
        .iter()
        .filter_map(|route| Some(format!("{:?}", supplied(*route)?.system)))
        .collect();
    assert_eq!(systems, BTreeSet::from([if cfg!(windows) { "Windows" } else { "Linux" }.to_owned()]));
    assert_eq!((supplied(ModelRoute::Cpu), folders(ModelRoute::Cpu)), (None, Vec::new()));
    assert_eq!((folders(ModelRoute::Rtx).len(), folders(ModelRoute::TensorRt).len()), (1, 4));
}

#[test]
fn one_licence_name_stands_for_one_text_on_each_system_since_a_consent_is_kept_by_the_name() {
    for (system, count) in [(System::Windows, 5), (System::Linux, 6)] {
        let mut texts = BTreeMap::new();
        let tables = LIBRARIES.iter().filter(|libraries| libraries.system == system);
        for wheel in tables.flat_map(|libraries| libraries.wheels) {
            let mark = wheel.text().map_or(wheel.address, |text| text.digest);
            assert_eq!(*texts.entry(wheel.terms.name).or_insert(mark), mark, "{}", wheel.terms.name);
            assert_eq!(wheel.text().map(|text| text.name), wheel.terms.text, "{}", wheel.address);
        }
        assert_eq!(texts.len(), count);
    }
}
