use std::fs;
use std::path::{Path, PathBuf};

use crate::Tested;

const PACKER: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/src/pack");
const OWNER: &str = "maths.rs";
const OF_THE_SYSTEM: [&str; 29] = [
    "sqrt", "cbrt", "hypot", "exp", "exp2", "exp_m1", "ln", "ln_1p", "log", "log2", "log10", "powf", "powi", "mul_add",
    "sin", "cos", "tan", "sin_cos", "asin", "acos", "atan", "atan2", "sinh", "cosh", "tanh", "asinh", "acosh", "atanh",
    "gamma",
];

fn sources(folder: &Path, found: &mut Vec<PathBuf>) -> Tested {
    for entry in fs::read_dir(folder)? {
        let path = entry?.path();
        if path.is_dir() {
            sources(&path, found)?;
        } else if path.extension().is_some_and(|kind| kind == "rs") {
            found.push(path);
        }
    }
    Ok(())
}

fn named(text: &str) -> Vec<&'static str> {
    let called = |name: &str| {
        let method = format!(".{name}(");
        let paths = [format!("f32::{name}"), format!("f64::{name}")];
        text.contains(&method) || paths.iter().any(|path| text.contains(path))
    };
    let mut found: Vec<&str> = OF_THE_SYSTEM.into_iter().filter(|name| called(name)).collect();
    found.extend(text.contains("libm").then_some("libm"));
    found
}

#[test]
fn the_packer_computes_only_through_its_own_maths() -> Tested {
    let mut found = vec![Path::new(PACKER).with_extension("rs")];
    sources(Path::new(PACKER), &mut found)?;
    let mut faults = Vec::new();
    for path in found.iter().filter(|path| !path.ends_with(OWNER)) {
        let text = fs::read_to_string(path)?;
        faults.extend(named(&text).into_iter().map(|name| format!("{}: {name}", path.display())));
    }
    assert!(found.iter().any(|path| path.ends_with("reading/turns.rs")), "{found:?}");
    assert_eq!(faults, Vec::<String>::new());
    Ok(())
}

#[test]
fn a_square_root_of_32_bits_keeps_its_bits() {
    let given = [0.0_f32, -0.0, 2.0, 64.0, 1.0e-12, 3.0e38];
    let found = given.map(|value| libm::sqrtf(value).to_bits());
    assert_eq!(found, [0x0000_0000, 0x8000_0000, 0x3fb5_04f3, 0x4100_0000, 0x3586_37bd, 0x5f70_5ece]);
    assert!(libm::sqrtf(-1.0).is_nan());
}

#[test]
fn a_logarithm_keeps_its_bits() {
    let found = [1.0, 0.0, 0.5, 0.01 / 0.99, 1.0e300].map(|value| libm::log(value).to_bits());
    assert_eq!(
        found,
        [
            0x0000_0000_0000_0000,
            0xfff0_0000_0000_0000,
            0xbfe6_2e42_fefa_39ef,
            0xc012_6167_1916_1d2b,
            0x4085_9634_47f8_7fb5
        ]
    );
    assert!(libm::log(-1.0).is_nan());
}

#[test]
fn a_power_keeps_its_bits() {
    let given = [(10_000.0, 0.0), (10_000.0, -0.25), (1_000_000.0, 0.968_75), (-2.0, 3.0), (0.0, 0.5), (7.0, 300.0)];
    let found = given.map(|(base, exponent)| libm::pow(base, exponent).to_bits());
    assert_eq!(
        found,
        [
            0x3ff0_0000_0000_0000,
            0x3fb9_9999_9999_999a,
            0x4123_d14b_435d_f509,
            0xc020_0000_0000_0000,
            0x0000_0000_0000_0000,
            0x7492_763c_f89c_12d4
        ]
    );
}

#[test]
fn a_sine_keeps_its_bits() {
    let found = [0.0, -0.0, 1.0, -2.5, 0.01, 131_071.0, 1.0e22].map(|angle| libm::sin(angle).to_bits());
    assert_eq!(
        found,
        [
            0x0000_0000_0000_0000,
            0x8000_0000_0000_0000,
            0x3fea_ed54_8f09_0cee,
            0xbfe3_26af_0dcf_cab0,
            0x3f84_7aca_e915_e807,
            0xbfe2_6861_3f60_babc,
            0xbfeb_453a_b76b_f397
        ]
    );
}

#[test]
fn a_cosine_keeps_its_bits() {
    let found = [0.0, -0.0, 1.0, -2.5, 0.01, 131_071.0, 1.0e22].map(|angle| libm::cos(angle).to_bits());
    assert_eq!(
        found,
        [
            0x3ff0_0000_0000_0000,
            0x3ff0_0000_0000_0000,
            0x3fe1_4a28_0fb5_068c,
            0xbfe9_a2f7_ef85_8b7d,
            0x3fef_ff97_24ad_97aa,
            0xbfea_2ceb_bb51_3e7c,
            0x3fe0_be2c_ef01_c8f4
        ]
    );
}
