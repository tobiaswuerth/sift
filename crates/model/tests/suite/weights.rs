use std::path::Path;

use sift_model::unfit::Unfit;
use sift_model::weights::{Layout, Recorded, Scalar};
use sift_store::failure::Failure;
use sift_testkit::seeded::Seeded;

use crate::parts::{HEADER, Rig, Tested, safetensors};

const ROUNDS: u32 = 400;
const SEED: u64 = 0x4d04_0002;
const PATH: &str = "weights.safetensors";

fn read(rig: &Rig, bytes: &[u8]) -> Result<Layout, Unfit> {
    rig.put(Path::new(PATH), bytes).map_err(|error| Unfit::part(PATH, error.to_string()))?;
    Layout::read(&rig.memory, Path::new(PATH), rig.deadline())
}

fn refusal(header: &str, values: &[u8]) -> Result<Unfit, Box<dyn std::error::Error>> {
    match read(&Rig::new(), &safetensors(header, values)) {
        Err(unfit) => Ok(unfit),
        Ok(_) => Err(format!("the header was accepted: {header}").into()),
    }
}

fn reason(unfit: &Unfit) -> Result<&str, Box<dyn std::error::Error>> {
    let Unfit::Part { file, what: reason } = unfit else { return Err(format!("another refusal: {unfit}").into()) };
    if file == PATH { Ok(reason) } else { Err(format!("another file: {unfit}").into()) }
}

fn assert_too_short(bytes: &[u8], word: &str) -> Tested {
    let unfit = read(&Rig::new(), bytes).err().ok_or("accepted")?;
    assert!(reason(&unfit)?.contains(word), "{unfit}");
    Ok(())
}

fn assert_refused_for(header: &str, values: &[u8], words: &[&str]) -> Tested {
    let unfit = refusal(header, values)?;
    let because = reason(&unfit)?;
    assert!(words.iter().all(|word| because.contains(word)), "{header}: {because}");
    assert!(unfit.to_string().contains("build the package again"), "{unfit}");
    Ok(())
}

#[test]
fn a_header_gives_each_tensor_its_element_shape_and_byte_range() -> Tested {
    let header = "{\"__metadata__\":{\"format\":\"pt\"},\"b\":{\"dtype\":\"I64\",\"shape\":[3],\"data_offsets\":[8,32]},\
        \"a\":{\"dtype\":\"F16\",\"shape\":[2,2],\"data_offsets\":[0,8]}}";
    let weights = read(&Rig::new(), &safetensors(header, &[0; 32]))?;
    let found: Vec<(&str, Scalar, u64, u64)> =
        weights.tensors().iter().map(|tensor| (tensor.name.as_str(), tensor.scalar, tensor.from, tensor.to)).collect();
    assert_eq!(found, [("a", Scalar::F16, 0, 8), ("b", Scalar::I64, 8, 32)]);
    assert_eq!(weights.tensor("b").map(|tensor| tensor.shape.clone()), Some(vec![3]));
    assert_eq!(weights.tensor("c"), None);
    Ok(())
}

#[test]
fn a_tensor_written_for_a_header_is_read_back_whatever_its_name_holds() -> Tested {
    let odd = Recorded {
        name: String::from("odd \"name\" \\ with\ttab\u{1} caf\u{e9}"),
        scalar: Scalar::Bf16,
        shape: vec![2, 3],
        from: 0,
        to: 12,
    };
    let plain = Recorded { name: String::from("w"), scalar: Scalar::F32, shape: Vec::new(), from: 12, to: 16 };
    assert_eq!(plain.text(), "\"w\":{\"dtype\":\"F32\",\"shape\":[],\"data_offsets\":[12,16]}");
    assert_eq!(
        odd.text(),
        "\"odd \\\"name\\\" \\\\ with\\ttab\\u0001 caf\u{e9}\":{\"dtype\":\"BF16\",\"shape\":[2,3],\"data_offsets\":[0,12]}"
    );
    let header = format!("{{{},{}}}", odd.text(), plain.text());
    let weights = read(&Rig::new(), &safetensors(&header, &[0; 16]))?;
    assert_eq!(weights.tensor(&odd.name), Some(&odd));
    assert_eq!(weights.tensor("w"), Some(&plain));
    Ok(())
}

#[test]
fn every_element_name_has_its_kind_and_its_size() -> Tested {
    let sizes = [
        ("BOOL", Scalar::Bool, 1_u64),
        ("U8", Scalar::U8, 1),
        ("I8", Scalar::I8, 1),
        ("U16", Scalar::U16, 2),
        ("I16", Scalar::I16, 2),
        ("F16", Scalar::F16, 2),
        ("BF16", Scalar::Bf16, 2),
        ("U32", Scalar::U32, 4),
        ("I32", Scalar::I32, 4),
        ("F32", Scalar::F32, 4),
        ("U64", Scalar::U64, 8),
        ("I64", Scalar::I64, 8),
        ("F64", Scalar::F64, 8),
    ];
    for (name, kind, size) in sizes {
        let header = format!("{{\"t\":{{\"dtype\":\"{name}\",\"shape\":[5],\"data_offsets\":[0,{}]}}}}", size * 5);
        let weights = read(&Rig::new(), &safetensors(&header, &vec![0; usize::try_from(size * 5)?]))?;
        let held = weights.tensor("t").map(|tensor| (tensor.scalar, tensor.scalar.size()));
        assert_eq!(held, Some((kind, size)), "{name}");
    }
    Ok(())
}

#[test]
fn a_tensor_without_a_shape_is_one_value_and_an_empty_one_is_no_bytes() -> Tested {
    let header = "{\"s\":{\"dtype\":\"F32\",\"shape\":[],\"data_offsets\":[0,4]},\
        \"e\":{\"dtype\":\"F32\",\"shape\":[0,3],\"data_offsets\":[4,4]}}";
    let weights = read(&Rig::new(), &safetensors(header, &[0; 4]))?;
    assert_eq!(weights.tensors().len(), 2);
    Ok(())
}

#[test]
fn a_tensors_values_are_read_by_range() -> Tested {
    let rig = Rig::new();
    let header = "{\"a\":{\"dtype\":\"U8\",\"shape\":[3],\"data_offsets\":[0,3]},\
        \"b\":{\"dtype\":\"U8\",\"shape\":[2],\"data_offsets\":[3,5]}}";
    let weights = read(&rig, &safetensors(header, &[1, 2, 3, 4, 5]))?;
    let Some(second) = weights.tensor("b") else { return Err("no b".into()) };
    assert_eq!(weights.values(&rig.memory, Path::new(PATH), second, rig.deadline())?, [4, 5]);
    let before = rig.memory.faults.reads();
    let Some(first) = weights.tensor("a") else { return Err("no a".into()) };
    assert_eq!(weights.values(&rig.memory, Path::new(PATH), first, rig.deadline())?, [1, 2, 3]);
    assert_eq!(rig.memory.faults.reads(), before + 1);
    Ok(())
}

#[test]
fn values_of_a_file_that_shrank_are_refused_as_damaged() -> Tested {
    let rig = Rig::new();
    let weights = read(&rig, &safetensors(HEADER, &[0; 8]))?;
    rig.put(Path::new(PATH), &safetensors(HEADER, &[0; 2]))?;
    let Some(tensor) = weights.tensor("w") else { return Err("no w".into()) };
    let late = weights.values(&rig.memory, Path::new(PATH), tensor, rig.deadline());
    assert_eq!(late, Err(Unfit::Unreadable(Failure::Damaged(Path::new(PATH).to_owned()))));
    Ok(())
}

#[test]
fn values_of_a_tensor_range_that_runs_backwards_or_past_the_file_are_refused() -> Tested {
    let rig = Rig::new();
    let weights = read(&rig, &safetensors(HEADER, &[0; 8]))?;
    let Some(tensor) = weights.tensor("w") else { return Err("no w".into()) };
    let mut backwards = tensor.clone();
    (backwards.from, backwards.to) = (2, 1);
    let refused = weights.values(&rig.memory, Path::new(PATH), &backwards, rig.deadline()).err().ok_or("accepted")?;
    let backwards_reason = refused.to_string();
    assert!(matches!(refused, Unfit::Part { .. }) && backwards_reason.contains("runs backwards"), "{backwards_reason}");
    let past = tensor.clone();
    let mut past = past;
    (past.from, past.to) = (u64::MAX, u64::MAX);
    let past_refused = weights.values(&rig.memory, Path::new(PATH), &past, rig.deadline()).err().ok_or("accepted")?;
    let past_reason = past_refused.to_string();
    assert!(matches!(past_refused, Unfit::Part { .. }) && past_reason.contains("past the end"), "{past_reason}");
    Ok(())
}

#[test]
fn a_file_too_short_for_its_length_or_header_is_refused() -> Tested {
    assert_too_short(&[], "8-byte length")?;
    assert_too_short(&[1; 7], "8-byte length")?;
    assert_too_short(&[&[200_u8, 0, 0, 0, 0, 0, 0, 0][..], b"{}"].concat(), "header of 200 bytes")?;
    assert_too_short(&u64::MAX.to_le_bytes(), "16777216")?;
    assert_too_short(&((16_u64 << 20) + 1).to_le_bytes(), "16777216")?;
    Ok(())
}

#[test]
fn a_header_of_exactly_the_limit_is_read() -> Tested {
    let rig = Rig::new();
    let padding = " ".repeat(usize::try_from(16_u64 << 20)? - 2);
    let weights = read(&rig, &safetensors(&format!("{{{padding}}}"), &[]))?;
    assert_eq!(weights.tensors().len(), 0);
    Ok(())
}

#[test]
fn a_header_that_is_not_an_object_of_tensors_is_refused() -> Tested {
    for header in ["", "[]", "null", "{", "{\"a\":1}", "{\"a\":{}}", "{} {}", "{\"__metadata__\":1,}"] {
        assert_refused_for(header, &[], &["header"])?;
    }
    Ok(())
}

#[test]
fn a_tensor_with_an_unknown_key_element_or_a_wrong_range_is_refused() -> Tested {
    let base = "{\"t\":{\"dtype\":\"F32\",\"shape\":[1],\"data_offsets\":[0,4]";
    assert_refused_for(&format!("{base},\"extra\":1}}}}"), &[0; 4], &["extra"])?;
    assert_refused_for("{\"t\":{\"dtype\":\"F8\",\"shape\":[1],\"data_offsets\":[0,1]}}", &[0], &["F8"])?;
    assert_refused_for("{\"t\":{\"dtype\":\"F32\",\"shape\":[1],\"data_offsets\":[0]}}", &[0; 4], &["header"])?;
    assert_refused_for("{\"t\":{\"dtype\":\"F32\",\"shape\":[-1],\"data_offsets\":[0,4]}}", &[0; 4], &["header"])?;
    Ok(())
}

#[test]
fn a_range_outside_the_file_or_backwards_is_refused_with_the_tensor_name() -> Tested {
    let outside = "{\"t\":{\"dtype\":\"U8\",\"shape\":[9],\"data_offsets\":[0,9]}}";
    assert_refused_for(outside, &[0; 8], &["`t`", "outside"])?;
    let backwards = "{\"t\":{\"dtype\":\"U8\",\"shape\":[0],\"data_offsets\":[4,2]}}";
    assert_refused_for(backwards, &[0; 8], &["`t`", "backwards"])?;
    let far = "{\"t\":{\"dtype\":\"U8\",\"shape\":[1],\"data_offsets\":[18446744073709551615,18446744073709551615]}}";
    assert_refused_for(far, &[0; 8], &["`t`", "outside"])?;
    let exact = "{\"t\":{\"dtype\":\"U8\",\"shape\":[8],\"data_offsets\":[0,8]}}";
    assert_eq!(read(&Rig::new(), &safetensors(exact, &[0; 8]))?.tensors().len(), 1);
    Ok(())
}

#[test]
fn a_range_that_does_not_fit_the_shape_is_refused() -> Tested {
    assert_refused_for(
        "{\"t\":{\"dtype\":\"F32\",\"shape\":[2],\"data_offsets\":[0,4]}}",
        &[0; 8],
        &["`t`", "8 bytes"],
    )?;
    assert_refused_for(
        "{\"t\":{\"dtype\":\"F32\",\"shape\":[1],\"data_offsets\":[0,8]}}",
        &[0; 8],
        &["`t`", "4 bytes"],
    )?;
    let huge = "{\"t\":{\"dtype\":\"F64\",\"shape\":[4294967296,4294967296,4294967296],\"data_offsets\":[0,8]}}";
    assert_refused_for(huge, &[0; 8], &["`t`", "too large to count"])?;
    Ok(())
}

#[test]
fn tensors_that_overlap_are_refused_but_neighbours_are_not() -> Tested {
    let overlap = "{\"a\":{\"dtype\":\"U8\",\"shape\":[4],\"data_offsets\":[0,4]},\
        \"b\":{\"dtype\":\"U8\",\"shape\":[4],\"data_offsets\":[3,7]}}";
    assert_refused_for(overlap, &[0; 8], &["`a`", "`b`", "overlap"])?;
    let inside = "{\"a\":{\"dtype\":\"U8\",\"shape\":[4],\"data_offsets\":[0,4]},\
        \"b\":{\"dtype\":\"U8\",\"shape\":[1],\"data_offsets\":[1,2]}}";
    assert_refused_for(inside, &[0; 8], &["overlap"])?;
    let touching = "{\"a\":{\"dtype\":\"U8\",\"shape\":[4],\"data_offsets\":[0,4]},\
        \"b\":{\"dtype\":\"U8\",\"shape\":[4],\"data_offsets\":[4,8]},\
        \"c\":{\"dtype\":\"U8\",\"shape\":[0],\"data_offsets\":[8,8]}}";
    assert_eq!(read(&Rig::new(), &safetensors(touching, &[0; 8]))?.tensors().len(), 3);
    Ok(())
}

#[test]
fn more_than_65536_tensors_or_a_shape_of_nine_dimensions_is_refused() -> Tested {
    let nine = "{\"t\":{\"dtype\":\"U8\",\"shape\":[1,1,1,1,1,1,1,1,1],\"data_offsets\":[0,1]}}";
    assert_refused_for(nine, &[0], &["`t`", "dimensions"])?;
    let eight = "{\"t\":{\"dtype\":\"U8\",\"shape\":[1,1,1,1,1,1,1,1],\"data_offsets\":[0,1]}}";
    assert_eq!(read(&Rig::new(), &safetensors(eight, &[0]))?.tensors().len(), 1);
    let many = |count: u32| {
        let entry = "\"t0\":{\"dtype\":\"U8\",\"shape\":[0],\"data_offsets\":[0,0]},";
        let all: String = (0..count).map(|number| entry.replace("t0", &format!("t{number}"))).collect();
        format!("{{{}}}", all.trim_end_matches(','))
    };
    assert_eq!(read(&Rig::new(), &safetensors(&many(65_536), &[]))?.tensors().len(), 65_536);
    assert_refused_for(&many(65_537), &[], &["65536 tensors"])?;
    Ok(())
}

#[test]
fn a_missing_file_is_unreadable() {
    let rig = Rig::new();
    let missing = Layout::read(&rig.memory, Path::new(PATH), rig.deadline());
    assert_eq!(missing.err(), Some(Unfit::Unreadable(Failure::Missing(Path::new(PATH).to_owned()))));
}

fn hostile(seeded: &mut Seeded) -> Vec<u8> {
    let mut header = HEADER.as_bytes().to_vec();
    for _ in 0..=seeded.below(3) {
        let at = usize::try_from(seeded.below(u64::try_from(header.len()).unwrap_or(1).max(1))).unwrap_or(0);
        match seeded.below(5) {
            0 => header.truncate(at),
            1 => header.splice(at..at, seeded.bytes(2)).for_each(drop),
            2 => header.splice(at..at, "18446744073709551615".bytes()).for_each(drop),
            3 => header = HEADER.replace("\"w\"", &format!("\"{}\"", seeded.word())).into_bytes(),
            _ => header = seeded.bytes(at),
        }
    }
    let text = String::from_utf8_lossy(&header).into_owned();
    let count = usize::try_from(seeded.below(12)).unwrap_or(0);
    let mut bytes = safetensors(&text, &seeded.bytes(count));
    if seeded.below(6) == 0 {
        bytes.splice(0..8, seeded.draw().to_le_bytes()).for_each(drop);
    }
    bytes
}

#[test]
fn hostile_weights_headers_are_refused() {
    let mut seeded = Seeded::new(SEED);
    let (mut read_ok, mut refused) = (0_u32, 0_u32);
    for _ in 0..ROUNDS {
        match read(&Rig::new(), &hostile(&mut seeded)) {
            Ok(weights) => {
                let ends: Vec<u64> = weights.tensors().iter().map(|tensor| tensor.to).collect();
                assert!(ends.iter().all(|end| *end <= 12), "{ends:?}");
                read_ok += 1;
            }
            Err(unfit) => {
                assert!(unfit.to_string().contains(PATH), "{unfit}");
                refused += 1;
            }
        }
    }
    assert!(read_ok > 0 && refused > 0, "{read_ok} read, {refused} refused");
}

#[test]
fn a_tensor_without_its_shape_or_offsets_in_the_right_form_is_refused() -> Tested {
    let base = "{\"t\":{\"dtype\":\"U8\",";
    assert_refused_for(&format!("{base}\"data_offsets\":[0,1]}}}}"), &[0], &["`t`", "shape"])?;
    assert_refused_for(&format!("{base}\"shape\":[1]}}}}"), &[0], &["`t`", "data_offsets"])?;
    assert_refused_for(&format!("{base}\"shape\":[1],\"data_offsets\":5}}}}"), &[0], &["`t`", "data_offsets"])?;
    assert_refused_for(&format!("{base}\"shape\":[1],\"data_offsets\":[0,1,2]}}}}"), &[0], &["data_offsets"])?;
    assert_refused_for(&format!("{base}\"shape\":[1],\"data_offsets\":[\"a\",1]}}}}"), &[0], &["data_offsets"])?;
    assert_refused_for(&format!("{base}\"shape\":[1],\"data_offsets\":[0,\"a\"]}}}}"), &[0], &["data_offsets"])?;
    assert_refused_for(&format!("{base}\"shape\":[\"a\"],\"data_offsets\":[0,1]}}}}"), &[0], &["whole numbers"])?;
    assert_refused_for("{\"t\":{\"shape\":[1],\"data_offsets\":[0,1]}}", &[0], &["`t`", "dtype"])?;
    assert_refused_for("{\"t\":[]}", &[0], &["`t`", "not a JSON object"])?;
    Ok(())
}

#[test]
fn a_header_that_names_a_tensor_or_a_key_of_it_twice_is_refused() -> Tested {
    let one = "\"dtype\":\"U8\",\"shape\":[1]";
    let twice = format!("{{\"t\":{{{one},\"data_offsets\":[0,1]}},\"t\":{{{one},\"data_offsets\":[1,2]}}}}");
    assert_refused_for(&twice, &[0; 2], &["names the same thing twice"])?;
    let escaped = twice.replacen("\"t\"", "\"\\u0074\"", 1);
    assert_refused_for(&escaped, &[0; 2], &["names the same thing twice"])?;
    let torn = format!("{{\"t\":{{{one},\"shape\":[1],\"data_offsets\":[0,1]}}}}");
    assert_refused_for(&torn, &[0], &["names the same thing twice"])?;
    let odd = "{\"a\\\":\\\\\":{\"dtype\":\"U8\",\"shape\":[1],\"data_offsets\":[0,1]}}";
    assert_eq!(read(&Rig::new(), &safetensors(odd, &[0]))?.tensors().len(), 1);
    Ok(())
}

#[test]
fn a_refused_header_repeats_no_more_than_a_piece_of_its_names() -> Tested {
    let long = "w".repeat(100_000);
    let one = "\"dtype\":\"U8\",\"shape\":[1],\"data_offsets\":[0,1]";
    let headers = [
        format!("{{\"{long}\":[]}}"),
        format!("{{\"t\":{{\"{long}\":1}}}}"),
        format!("{{\"{long}a\":{{{one}}},\"{long}b\":{{{one}}}}}"),
        format!("{{\"t\":{{\"dtype\":\"{long}\",\"shape\":[1],\"data_offsets\":[0,1]}}}}"),
    ];
    for header in headers {
        let said = refusal(&header, &[0])?.to_string();
        assert!(said.len() < 800 && said.contains("wwww"), "{said:.700}");
    }
    Ok(())
}
