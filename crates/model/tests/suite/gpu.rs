use sift_model::gpu::{FreeListed, Gpu, Misfit, free_listed, gigabytes};
use sift_model::libraries::{Libraries, ModelRoute};
use sift_model::supplied::LIBRARIES;

const LISTED: &str = "Harbour RTX 4090, 591.44, 24564, 8.9\r\n";

fn gpu(name: &str, driver: &str, mebibytes: u64, generation: &str) -> Gpu {
    Gpu {
        name: name.to_owned(),
        driver: driver.to_owned(),
        memory: mebibytes.saturating_mul(1 << 20),
        generation: generation.to_owned(),
        hosted: false,
    }
}

fn why(route: ModelRoute, gpu: &Gpu) -> Vec<Option<String>> {
    let tables = LIBRARIES.iter().filter(|libraries| libraries.route == route);
    tables.map(|libraries| libraries.fit(gpu).err().map(|misfit| misfit.to_string())).collect()
}

#[test]
fn a_gpu_is_read_from_the_line_its_driver_prints() {
    let wanted = gpu("Harbour RTX 4090", "591.44", 24_564, "sm89");
    assert_eq!(Gpu::listed(LISTED), Some(wanted));
    let commas = Gpu::listed("Harbour, Works, 590.1, 1, 12.0");
    assert_eq!(commas, Some(gpu("Harbour, Works", "590.1", 1, "sm120")));
}

#[test]
fn a_line_that_names_no_gpu_is_none() {
    let lines = [
        "",
        "No devices were found",
        "Harbour, 591.44, [N/A], 8.9",
        "Harbour, 591.44, 24564, [N/A]",
        "Harbour, 591.44, 24564, 8",
        "Harbour, 591.44, 24564, .9",
        "Harbour, 591.44, 24564, 8.9.1",
        "Harbour, 591.44, 18446744073709551615, 8.9",
        "591.44, 24564, 8.9",
        "Harbour, 591.44, -1, 8.9",
    ];
    for line in lines {
        assert_eq!(Gpu::listed(line), None, "{line}");
    }
}

#[test]
fn a_route_fits_a_gpu_from_its_least_driver_and_its_least_memory_on_and_says_what_is_amiss_below() {
    let [ample, least] = [24_564, 2_003].map(|memory| gpu("Harbour", "590.48.01", memory, "sm89"));
    assert_eq!((why(ModelRoute::Rtx, &ample), why(ModelRoute::Rtx, &least)), (vec![None, None], vec![None, None]));
    let small = why(ModelRoute::Rtx, &Gpu { memory: 2_099_999_999, ..least });
    let cramped = "the GPU has 2.0 GB of memory, and it needs 2.1 GB".to_owned();
    assert_eq!(small, [Some(cramped.clone()), Some(cramped)]);
    let old = why(ModelRoute::Rtx, &Gpu { driver: "580.88".to_owned(), ..ample.clone() });
    assert_eq!(old, [None, Some("the GPU's driver is 580.88, and it needs 590.48.01 or a newer one".to_owned())]);
    let odd = why(ModelRoute::Rtx, &Gpu { driver: "unknown".to_owned(), ..ample.clone() });
    let told = |needs: &str| Some(format!("the GPU's driver is unknown, and it needs {needs} or a newer one"));
    assert_eq!(odd, [told("580.88"), told("590.48.01")]);
    let elder = why(ModelRoute::Rtx, &gpu("Harbour 2080", "591.44", 24_564, "sm75"));
    let unknown = Some("it does not run on the Harbour 2080".to_owned());
    assert_eq!(elder, [unknown.clone(), unknown]);
    let hosted = why(ModelRoute::Rtx, &Gpu { hosted: true, ..ample });
    assert_eq!(hosted, vec![Some("it does not run in Linux under Windows".to_owned()); 2]);
}

#[test]
fn a_route_that_waits_for_a_release_says_so_whatever_the_gpu() {
    let waiting = why(ModelRoute::TensorRt, &gpu("Harbour", "591.44", 24_564, "sm89"));
    assert!(waiting.iter().flatten().all(|why| why.starts_with("ONNX Runtime 1.32.0 does not run it")), "{waiting:?}");
    assert_eq!(waiting.iter().flatten().count(), 2);
    let ready = LIBRARIES.first().map(|tensorrt| Libraries { waits: None, ..*tensorrt });
    let fit = |gpu: &Gpu| ready.map(|libraries| libraries.fit(gpu));
    assert_eq!(fit(&gpu("Harbour", "580", 24_564, "sm75")), Some(Ok(())));
    let behind = Misfit::Driver { has: "579.99".to_owned(), needs: "580" };
    assert_eq!(fit(&gpu("Harbour", "579.99", 24_564, "sm75")), Some(Err(behind)));
    let exact = Gpu { memory: 15_400_000_000, ..gpu("Harbour", "580", 1, "sm86") };
    assert_eq!(fit(&exact), Some(Ok(())));
    let hosted = Gpu { hosted: true, ..gpu("Harbour", "580", 24_564, "sm120") };
    assert_eq!(fit(&hosted), Some(Ok(())));
    let tight = gpu("Harbour", "580", 8_192, "sm89");
    assert_eq!(fit(&tight), Some(Err(Misfit::Memory { has: tight.memory, needs: 15_400_000_000 })));
}

#[test]
fn a_size_is_told_in_tenths_of_a_gigabyte_rounded_up() {
    assert_eq!(
        [0, 1, 100_000_000, 100_000_001, 2_098_000_000].map(gigabytes),
        ["0.0 GB", "0.1 GB", "0.1 GB", "0.2 GB", "2.1 GB"]
    );
}

#[test]
fn the_driver_lists_the_free_memory_and_the_mark_of_each_card_in_its_order() {
    let card = |free: Option<u64>, mark: &str| FreeListed { free, mark: mark.to_owned() };
    let two = "3072, GPU-1a2b\r\n24000, GPU-3c4d\r\n";
    assert_eq!(free_listed(two), [card(Some(3 << 30), "GPU-1a2b"), card(Some(24_000 << 20), "GPU-3c4d")]);
    let odd = "[N/A], GPU-1a2b\n-1, b\n 0 , c\n18446744073709551615, d\nno card\n";
    assert_eq!(free_listed(odd), [card(None, "GPU-1a2b"), card(None, "b"), card(Some(0), "c"), card(None, "d")]);
    assert_eq!(free_listed(""), []);
}
