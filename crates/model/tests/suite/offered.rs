use std::collections::BTreeSet;
use std::path::Path;

use sift_core::hash::{ContentHash, Hashing};
use sift_model::offered::{FilePin, ModelKind, Provided, check, entry, lookup};
use sift_model::package::Package;
use sift_model::provided::PROVIDED;
use sift_model::unfit::Unfit;
use sift_testkit::golden::assert_golden;

use crate::parts::{CPU_GRAPH, Rig, Tested, formula, installed, named, parts, placed, reference, with};

const CRATE: &str = env!("CARGO_MANIFEST_DIR");
const GOLDEN: &str = "provided-entry.txt";
const HASH: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
const TINY_HASH: &str = "7f3786e04df8393bb9f791a2718725f71933a4ef3d2be32fd85c43024be70e39";
const LABEL: &str = "is not 1 to 128 letters, digits, dots, dashes or underscores, one of them a letter or a digit";
const REVISION: &str = "0123456789abcdef0123456789abcdef01234567";

const FILE: FilePin = FilePin { name: "package.json", length: 10, hash: HASH };
const FILES: &[FilePin] = &[FILE];

const ALPHA: Provided = Provided {
    name: "alpha-4",
    kind: ModelKind::Embedding,
    hash: HASH,
    repository: "sift/alpha-4",
    revision: REVISION,
    licence: "Apache-2.0",
    files: FILES,
};
const BETA: Provided = Provided { name: "beta-8", repository: "sift/beta-8", ..ALPHA };
const GAMMA: Provided = Provided { name: "gamma-2", repository: "sift/gamma-2", ..ALPHA };
const RANK: Provided =
    Provided { name: "rank-1", kind: ModelKind::Ranking, repository: "sift/rank-1", licence: "MIT", ..ALPHA };
const TINY: Provided = Provided { name: "tiny-package-4", hash: TINY_HASH, repository: "sift/tiny-package-4", ..ALPHA };
const TABLE: &[Provided] = &[ALPHA, BETA, GAMMA, RANK];

const BAD_NAME: Provided = Provided { name: "bad name", ..ALPHA };
const BAD_HASH: Provided = Provided { hash: "short", ..ALPHA };
const NO_SLASH: Provided = Provided { repository: "plain", ..ALPHA };
const BAD_SEGMENT: Provided = Provided { repository: "sift/bad name", ..ALPHA };
const BAD_REVISION: Provided = Provided { revision: "main", ..ALPHA };
const UPPER_REVISION: Provided = Provided { revision: "0123456789ABCDEF0123456789ABCDEF01234567", ..ALPHA };
const BAD_LICENCE: Provided = Provided { licence: "", ..ALPHA };
const NO_FILES: Provided = Provided { files: &[], ..ALPHA };
const ESCAPING: FilePin = FilePin { name: "../tokenizer.json", ..FILE };
const WITH_ESCAPING: Provided = Provided { files: &[ESCAPING], ..ALPHA };
const EMPTY_FILE: FilePin = FilePin { length: 0, ..FILE };
const WITH_EMPTY: Provided = Provided { files: &[EMPTY_FILE], ..ALPHA };
const BAD_PIN_HASH: FilePin = FilePin { hash: "zz", ..FILE };
const WITH_BAD_PIN: Provided = Provided { files: &[BAD_PIN_HASH], ..ALPHA };
const TWICE: Provided = Provided { files: &[FILE, FILE], ..ALPHA };

fn wrong(name: &str, what: &str) -> Unfit {
    Unfit::Entry { name: name.to_owned(), what: what.to_owned() }
}

const LONGEST_LABEL: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\
     aaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const OVERLONG_LABEL: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\
     aaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

fn refusal(entry: &Provided) -> Option<Unfit> {
    check(std::slice::from_ref(entry)).err()
}

fn hex_well_formed(text: &str) -> bool {
    text.len() == 64 && text.chars().all(|letter| letter.is_ascii_hexdigit())
}

fn unlisted(name: &str, kind: &'static str, known: &str) -> Unfit {
    Unfit::Unlisted { name: name.to_owned(), kind, known: known.to_owned() }
}

#[test]
fn an_entry_names_its_page_its_publisher_and_the_bytes_of_all_its_files() {
    assert_eq!(ALPHA.page(), format!("https://huggingface.co/sift/alpha-4/tree/{REVISION}"));
    assert_eq!(ALPHA.publisher(), "sift");
    let larger = Provided { files: &[FILE, FilePin { name: "tokenizer.json", length: 32, hash: HASH }], ..ALPHA };
    assert_eq!((ALPHA.length(), larger.length()), (10, 42));
}

#[test]
fn the_shipped_table_is_well_formed_and_offers_one_package_of_each_kind() {
    assert_eq!(check(PROVIDED), Ok(()));
    let named: Vec<(&str, ModelKind)> = PROVIDED.iter().map(|entry| (entry.name, entry.kind)).collect();
    let wanted = [
        ("voyage-4-nano", ModelKind::Embedding),
        ("multilingual-reranker-base", ModelKind::Ranking),
        ("paddleocr-vl-1.8", ModelKind::Reading),
        ("pp-doclayoutv4", ModelKind::Layout),
        ("pleias-ocr", ModelKind::Lines),
        ("lightonocr-3-1b", ModelKind::Describing),
    ];
    assert_eq!(named, wanted);
}

#[test]
fn every_shipped_entry_bears_the_name_that_its_files_give_the_package() {
    for entry in PROVIDED {
        let mut files = Hashing::default();
        for pin in entry.files {
            files.add(ContentHash::parsed(pin.hash).unwrap_or_default().bytes());
        }
        assert_eq!(files.done().to_string(), entry.hash, "{}", entry.name);
        assert!(entry.repository.ends_with(&format!("/sift-{}", entry.name)), "{}", entry.name);
    }
}

#[test]
fn a_table_that_offers_nothing_of_a_kind_says_so() {
    let refused = lookup(&[RANK], "tiny-4", ModelKind::Embedding).err();
    let listed = unlisted("tiny-4", "embedding", "no embedding package is provided yet");
    assert_eq!(refused, Some(listed));
    assert_eq!(
        refused.as_ref().map(ToString::to_string).as_deref(),
        Some("sift provides no embedding package named `tiny-4`: no embedding package is provided yet")
    );
}

#[test]
fn the_fixture_table_is_well_formed_with_distinct_names_and_pinned_addresses() {
    assert_eq!(check(TABLE), Ok(()));
    let names: BTreeSet<&str> = TABLE.iter().map(|entry| entry.name).collect();
    assert_eq!(names.len(), 4);
    assert!(TABLE.iter().all(|entry| hex_well_formed(entry.hash)));
    let files: Vec<&FilePin> = TABLE.iter().flat_map(|entry| entry.files.iter()).collect();
    assert_eq!(files.len(), 4);
    assert!(files.iter().all(|file| hex_well_formed(file.hash)));
    for entry in TABLE {
        let address = entry.address();
        assert_eq!(address, format!("https://huggingface.co/{}/resolve/{}", entry.repository, entry.revision));
        assert!(address.starts_with("https://huggingface.co/"), "{address}");
        assert!(address.ends_with(&format!("/resolve/{}", entry.revision)), "{address}");
        assert_eq!(entry.revision.len(), 40);
    }
}

#[test]
fn a_name_not_in_the_list_is_refused_listing_the_names_of_its_kind() {
    let refused = lookup(TABLE, "delta-4", ModelKind::Embedding).err();
    let embedding = unlisted("delta-4", "embedding", "the embedding packages are `alpha-4`, `beta-8` and `gamma-2`");
    assert_eq!(refused, Some(embedding));
    let sentence = refused.as_ref().map(ToString::to_string);
    assert_eq!(
        sentence.as_deref(),
        Some(
            "sift provides no embedding package named `delta-4`: the embedding packages are `alpha-4`, `beta-8` and `gamma-2`"
        )
    );
    let one = lookup(TABLE, "delta-4", ModelKind::Ranking).err();
    let ranking = unlisted("delta-4", "ranking", "the ranking package is `rank-1`");
    assert_eq!(one, Some(ranking));
    let one_sentence = one.as_ref().map(ToString::to_string);
    assert_eq!(
        one_sentence.as_deref(),
        Some("sift provides no ranking package named `delta-4`: the ranking package is `rank-1`")
    );
}

#[test]
fn a_ranking_name_where_an_embedding_is_wanted_is_refused() {
    let refused = lookup(TABLE, "rank-1", ModelKind::Embedding).err();
    let ranking = Unfit::WrongKind { name: "rank-1".to_owned(), wanted: "embedding", found: "ranking" };
    assert_eq!(refused, Some(ranking));
    let sentence = refused.as_ref().map(ToString::to_string);
    assert_eq!(
        sentence.as_deref(),
        Some("the package `rank-1` is a ranking package, not an embedding package: ask for the ranking package")
    );
    assert_eq!(lookup(TABLE, "rank-1", ModelKind::Ranking).map(|entry| entry.name), Ok("rank-1"));
    let reverse = lookup(TABLE, "alpha-4", ModelKind::Ranking).err();
    let embedding = Unfit::WrongKind { name: "alpha-4".to_owned(), wanted: "ranking", found: "embedding" };
    assert_eq!(reverse, Some(embedding));
}

#[test]
fn the_entry_printed_for_the_tiny_package_equals_its_golden_file() -> Tested {
    let rig = Rig::new();
    let folder = installed(&rig, &parts(&formula())?)?;
    let shown = entry(TABLE, &rig.memory, &folder, "tiny-package-4", rig.deadline())?;
    assert_golden(Path::new(CRATE), GOLDEN, &shown);
    let identity = Package::identity(&rig.memory, &folder, rig.deadline())?;
    let mut lines = shown.lines();
    assert_eq!(lines.next(), Some("Provided {"));
    assert_eq!(lines.next(), Some("    name: \"tiny-package-4\","));
    assert_eq!(lines.next(), Some("    kind: ModelKind::Embedding,"));
    let hash_line = format!("    hash: \"{identity}\",");
    assert_eq!(lines.next(), Some(hash_line.as_str()));
    assert_eq!(lines.next(), Some("    repository: \"ORGANISATION/NAME\","));
    assert_eq!(lines.next(), Some("    revision: \"REVISION\","));
    assert_eq!(lines.next(), Some("    licence: \"LICENCE\","));
    assert_eq!(lines.next(), Some("    files: &["));
    for part in parts(&formula())? {
        let length = part.bytes.len();
        let digest = ContentHash::of(&part.bytes);
        let pin_line = format!("        FilePin {{ name: \"{}\", length: {length}, hash: \"{digest}\" }},", part.name);
        assert_eq!(lines.next(), Some(pin_line.as_str()), "{}", part.name);
    }
    assert_eq!(lines.next(), Some("    ],"));
    assert_eq!(lines.next(), Some("}"));
    assert_eq!(lines.next(), None);
    Ok(())
}

#[test]
fn the_entry_printed_for_a_ranking_package_names_its_kind() -> Tested {
    let rig = Rig::new();
    let ranking = formula().replace("\"embedding\",\"width\":4", "\"ranking\",\"width\":1");
    let folder = installed(&rig, &with(parts(&ranking)?, "reference.bin", &reference(1)?))?;
    let shown = entry(TABLE, &rig.memory, &folder, "tiny-rank-1", rig.deadline())?;
    assert_eq!(shown.lines().nth(2), Some("    kind: ModelKind::Ranking,"));
    let identity = Package::identity(&rig.memory, &folder, rig.deadline())?;
    let hash_line = format!("    hash: \"{identity}\",");
    assert_eq!(shown.lines().nth(3), Some(hash_line.as_str()));
    Ok(())
}

#[test]
fn an_entry_requires_a_plain_name_a_free_name_and_a_folder_named_by_its_contents() -> Tested {
    let rig = Rig::new();
    let folder = installed(&rig, &parts(&formula())?)?;
    let refused = entry(TABLE, &rig.memory, &folder, "tiny package", rig.deadline()).err();
    let expected =
        "its name is not 1 to 128 letters, digits, dots, dashes or underscores, one of them a letter or a digit"
            .to_owned();
    assert_eq!(refused, Some(Unfit::Entry { name: "tiny package".to_owned(), what: expected }));
    let taken = entry(TABLE, &rig.memory, &folder, "alpha-4", rig.deadline()).err();
    let bytes = "its name is already provided for other bytes".to_owned();
    assert_eq!(taken, Some(Unfit::Entry { name: "alpha-4".to_owned(), what: bytes }));
    let kind = entry(TABLE, &rig.memory, &folder, "rank-1", rig.deadline()).err();
    let other = "its name is already provided for another kind".to_owned();
    assert_eq!(kind, Some(Unfit::Entry { name: "rank-1".to_owned(), what: other }));
    let again = entry(&[TINY], &rig.memory, &folder, "tiny-package-4", rig.deadline())?;
    assert_eq!(again.lines().next(), Some("Provided {"));
    let unnamed = placed(&rig, &parts(&formula())?)?;
    let found = named(&rig, &parts(&formula())?)?.to_string();
    let altered = entry(TABLE, &rig.memory, &unnamed, "tiny-package-4", rig.deadline()).err();
    assert_eq!(altered, Some(Unfit::Altered { named: "a".repeat(64), found }));
    Ok(())
}

#[test]
fn a_package_whose_file_differs_from_its_entry_by_one_byte_is_told_apart() -> Tested {
    let rig = Rig::new();
    let base = installed(&rig, &parts(&formula())?)?;
    let other = installed(&rig, &with(parts(&formula())?, CPU_GRAPH, b"cpu grapn"))?;
    let shown_base = entry(TABLE, &rig.memory, &base, "tiny-package-4", rig.deadline())?;
    let shown_other = entry(TABLE, &rig.memory, &other, "tiny-package-4", rig.deadline())?;
    let base_identity = Package::identity(&rig.memory, &base, rig.deadline())?;
    let other_identity = Package::identity(&rig.memory, &other, rig.deadline())?;
    assert_ne!(base_identity, other_identity);
    assert_ne!(shown_base, shown_other);
    let base_line = format!(
        "        FilePin {{ name: \"{CPU_GRAPH}\", length: {}, hash: \"{}\" }},",
        b"cpu graph".len(),
        ContentHash::of(b"cpu graph")
    );
    let other_line = format!(
        "        FilePin {{ name: \"{CPU_GRAPH}\", length: {}, hash: \"{}\" }},",
        b"cpu grapn".len(),
        ContentHash::of(b"cpu grapn")
    );
    assert_ne!(base_line, other_line);
    assert!(shown_base.lines().any(|found| found == base_line), "{base_line}");
    assert!(shown_other.lines().any(|found| found == other_line), "{other_line}");
    let base_hash = format!("    hash: \"{base_identity}\",");
    let other_hash = format!("    hash: \"{other_identity}\",");
    assert!(shown_base.lines().any(|found| found == base_hash), "{base_hash}");
    assert!(shown_other.lines().any(|found| found == other_hash), "{other_hash}");
    Ok(())
}

#[test]
fn a_malformed_identity_field_is_refused() {
    assert_eq!(
        refusal(&BAD_NAME),
        Some(wrong(
            "bad name",
            "its name is not 1 to 128 letters, digits, dots, dashes or underscores, one of them a letter or a digit"
        ))
    );
    assert_eq!(refusal(&BAD_HASH), Some(wrong("alpha-4", "the hash of the package is not 64 hex digits")));
    assert_eq!(refusal(&NO_SLASH), Some(wrong("alpha-4", "its repository is not two plain names around one slash")));
    assert_eq!(refusal(&BAD_SEGMENT), Some(wrong("alpha-4", "its repository is not two plain names around one slash")));
    assert_eq!(refusal(&BAD_REVISION), Some(wrong("alpha-4", "its revision is not 40 lowercase hex digits")));
    assert_eq!(refusal(&UPPER_REVISION), Some(wrong("alpha-4", "its revision is not 40 lowercase hex digits")));
    for revision in ["", "0123456789abcdef0123456789abcdef0123456", "0123456789abcdef0123456789abcdef012345678"] {
        let cut = Provided { revision, ..ALPHA };
        assert_eq!(refusal(&cut), Some(wrong("alpha-4", "its revision is not 40 lowercase hex digits")), "{revision}");
    }
    assert_eq!(
        refusal(&BAD_LICENCE),
        Some(wrong(
            "alpha-4",
            "its licence is not 1 to 128 letters, digits, dots, dashes or underscores, one of them a letter or a digit"
        ))
    );
}

#[test]
fn a_malformed_file_list_is_refused() {
    assert_eq!(refusal(&NO_FILES), Some(wrong("alpha-4", "it lists no files")));
    assert_eq!(
        refusal(&WITH_ESCAPING),
        Some(wrong("alpha-4", "its file `../tokenizer.json` is not a relative path inside the package"))
    );
    assert_eq!(refusal(&WITH_EMPTY), Some(wrong("alpha-4", "its file `package.json` has a length of 0")));
    assert_eq!(
        refusal(&WITH_BAD_PIN),
        Some(wrong("alpha-4", "the hash of the file `package.json` is not 64 hex digits"))
    );
    assert_eq!(refusal(&TWICE), Some(wrong("alpha-4", "it lists the file `package.json` twice")));
    let refused = check(&[NO_FILES]).err();
    let shown = refused.as_ref().map(ToString::to_string);
    assert_eq!(shown.as_deref(), Some("the provided package `alpha-4` is not well formed: it lists no files"));
}

#[test]
fn a_name_that_appears_twice_is_refused() {
    assert_eq!(check(&[ALPHA, ALPHA]).err(), Some(wrong("alpha-4", "its name appears twice in the table")));
}

#[test]
fn a_name_that_a_caller_cannot_tell_from_a_folder_is_no_name_of_a_package() {
    assert_eq!((LONGEST_LABEL.len(), OVERLONG_LABEL.len()), (128, 129));
    for name in ["..", ".", "-_-", "", "two words", "no-such/package", OVERLONG_LABEL] {
        let named = Provided { name, ..ALPHA };
        assert_eq!(refusal(&named), Some(wrong(name, &format!("its name {LABEL}"))), "{name}");
    }
    for name in ["a", "4", "..a", LONGEST_LABEL] {
        assert_eq!(refusal(&Provided { name, ..ALPHA }), None, "{name}");
    }
}

#[test]
fn an_engine_reads_the_recipe_of_every_provided_package_and_the_tokenizer_of_those_whose_tokens_it_counts() {
    let words = PROVIDED.iter().map(|entry| entry.words().map(|pin| pin.name).collect::<Vec<_>>());
    let (counted, drawn) = (vec!["package.json", "tokenizer.json"], vec!["package.json"]);
    let wanted = [counted.clone(), counted, drawn.clone(), drawn.clone(), drawn.clone(), drawn];
    assert_eq!(words.collect::<Vec<_>>(), wanted);
}
