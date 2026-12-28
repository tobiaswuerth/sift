use std::path::{Path, PathBuf};

use sift_core::hash::{ContentHash, Hashing};
use sift_model::formula::Purpose;
use sift_model::package::{Device, Package, PackageWords, Trust};
use sift_model::tokens::Tokens;
use sift_model::unfit::Unfit;
use sift_store::failure::Failure;
use sift_store::files::Files;
use sift_testkit::seeded::Seeded;

use crate::parts::{
    ALL, CPU_GRAPH, CPU_WEIGHTS, FORMULA, GPU_GRAPH, GPU_WEIGHTS, HEADER, Part, REFERENCE, Rig, TOKENIZER, Tested,
    WIDTH, formula, installed, named, opened_by, parts, placed, reference, refused_by, safetensors, with,
};
use crate::reading_folder::Lying;

fn opened(rig: &Rig, folder: &Path) -> Result<Package, Unfit> {
    Package::open(&rig.memory, folder, Trust::Name, rig.deadline())
}

fn refusal(text: &str, name: &str, bytes: &[u8]) -> Result<Unfit, Box<dyn std::error::Error>> {
    let rig = Rig::new();
    let folder = placed(&rig, &with(parts(text)?, name, bytes))?;
    opened(&rig, &folder).err().ok_or_else(|| "the package was accepted".into())
}

fn text_of(unfit: &Unfit) -> String {
    unfit.to_string()
}

#[test]
fn a_whole_package_opens_and_its_files_hash_to_its_name() -> Tested {
    let rig = Rig::new();
    let folder = installed(&rig, &parts(&formula())?)?;
    let package = opened(&rig, &folder)?;
    assert_eq!(package.name().to_string(), folder.to_string_lossy());
    assert_eq!(package.formula().kind, Purpose::Embedding);
    assert_eq!(package.reference().width(), WIDTH);
    assert_eq!(package.tokenizer(), sift_testkit::tiny::tokenizer().as_bytes());
    assert_eq!(package.header(Device::Gpu).tensors().len(), 1);
    assert_eq!(package.header(Device::Cpu).tensors().len(), 1);
    assert_eq!(checked(&rig, &folder)?.name(), package.name());
    Ok(())
}

#[test]
fn each_route_runs_its_own_graph_and_weights() -> Tested {
    let rig = Rig::new();
    let folder = installed(&rig, &parts(&formula())?)?;
    let package = opened(&rig, &folder)?;
    let gpu = package.files(Device::Gpu);
    let cpu = package.files(Device::Cpu);
    assert_eq!((gpu.graph, gpu.weights), (folder.join(GPU_GRAPH), folder.join(GPU_WEIGHTS)));
    assert_eq!((cpu.graph, cpu.weights), (folder.join(CPU_GRAPH), folder.join(CPU_WEIGHTS)));
    Ok(())
}

#[test]
fn each_missing_file_is_refused_naming_its_path() -> Tested {
    for missing in ALL {
        let rig = Rig::new();
        let folder = installed(&rig, &parts(&formula())?)?;
        rig.memory.remove(&folder.join(missing))?;
        let failure = Failure::Missing(folder.join(missing));
        assert_eq!(opened(&rig, &folder).err(), Some(Unfit::Unreadable(failure)), "{missing}");
    }
    Ok(())
}

#[test]
fn a_folder_that_holds_no_package_is_told_as_that_and_not_as_one_to_rename() -> Tested {
    let rig = Rig::new();
    rig.put(Path::new("published/config.json"), b"{}")?;
    for folder in ["published", "nowhere"] {
        let told = opened(&rig, Path::new(folder)).err().map(|unfit| unfit.to_string());
        let wanted = format!(
            "`{folder}` holds no model package, as its package.json is missing: name the folder that `sift-model pack` \
             wrote, or a model that sift provides by its name"
        );
        assert_eq!(told, Some(wanted));
    }
    Ok(())
}

#[test]
fn an_empty_graph_weights_tokenizer_or_reference_is_refused_by_its_name() -> Tested {
    for empty in [TOKENIZER, REFERENCE, GPU_GRAPH, GPU_WEIGHTS, CPU_GRAPH, CPU_WEIGHTS] {
        let unfit = refusal(&formula(), empty, &[])?;
        assert_eq!(unfit, Unfit::part(empty, "is empty"), "{empty}");
        assert!(text_of(&unfit).contains(empty));
    }
    Ok(())
}

#[test]
fn a_folder_that_is_not_named_by_a_hash_is_refused() -> Tested {
    let rig = Rig::new();
    let folder = installed(&rig, &parts(&formula())?)?;
    for name in ["model", "", &"g".repeat(64), &"a".repeat(63), &"a".repeat(65), &format!("+{}", "a".repeat(63))] {
        let renamed = PathBuf::from(name);
        for part in ALL {
            let bytes =
                rig.memory.read(&folder.join(part), 0, rig.memory.length(&folder.join(part))?, rig.deadline())?;
            rig.put(&renamed.join(part), &bytes)?;
        }
        let refused = opened(&rig, &renamed).err();
        assert_eq!(refused, Some(Unfit::Name(name.to_owned())), "{name}");
    }
    assert!(text_of(&Unfit::Name("model".to_owned())).contains("64 hex digits"));
    Ok(())
}

#[test]
fn a_package_changed_after_it_was_built_opens_on_trust_but_not_when_its_contents_are_checked() -> Tested {
    let rig = Rig::new();
    let folder = installed(&rig, &parts(&formula())?)?;
    let name = folder.to_string_lossy().into_owned();
    rig.put(&folder.join(CPU_GRAPH), b"another graph")?;
    assert_eq!(opened(&rig, &folder)?.name().to_string(), folder.to_string_lossy());
    let found = named(&rig, &with(parts(&formula())?, CPU_GRAPH, b"another graph"))?.to_string();
    assert_eq!(checked(&rig, &folder).err(), Some(Unfit::Altered { named: name, found }));
    Ok(())
}

#[test]
fn the_identity_changes_with_any_file_and_ignores_the_engines() -> Tested {
    let rig = Rig::new();
    let base = named(&rig, &parts(&formula())?)?;
    assert_eq!(named(&rig, &parts(&formula())?)?, base);
    for part in ALL.iter().filter(|part| **part != FORMULA) {
        let changed = with(parts(&formula())?, part, b"x");
        assert_ne!(named(&Rig::new(), &changed)?, base, "{part}");
    }
    let changed_formula = formula().replace("\"cosine\":0.5", "\"cosine\":0.75");
    assert_ne!(named(&Rig::new(), &parts(&changed_formula)?)?, base);
    let folder = installed(&rig, &parts(&formula())?)?;
    rig.put(&folder.join("engines").join("tensorrt.plan"), b"built on this machine")?;
    assert_eq!(checked(&rig, &folder)?.name().to_string(), folder.to_string_lossy());
    Ok(())
}

const PIECE: usize = 32 << 20;

fn assert_hashed_in_pieces(size: usize) -> Tested {
    let block = Seeded::new(21).bytes(1 << 20);
    let mut whole = block.repeat(size.div_ceil(block.len()));
    whole.truncate(size);
    for (number, chunk) in whole.chunks_mut(block.len()).enumerate() {
        if let Some(first) = chunk.first_mut() {
            *first = u8::try_from(number & 0xff)?;
        }
    }
    let unweighted = Rig::new();
    named(&unweighted, &with(parts(&formula())?, CPU_WEIGHTS, b""))?;
    let rig = Rig::new();
    let heavy = with(parts(&formula())?, CPU_WEIGHTS, &whole);
    let mut expected = Hashing::default();
    for part in &heavy {
        expected.add(ContentHash::of(&part.bytes).bytes());
    }
    assert_eq!(named(&rig, &heavy)?, expected.done(), "size {size}");
    let pieces = rig.memory.faults.reads().saturating_sub(unweighted.memory.faults.reads());
    assert_eq!(pieces, u64::try_from(size.div_ceil(PIECE))?, "size {size}");
    Ok(())
}

#[test]
fn a_file_is_hashed_in_pieces_of_32_mib_like_the_whole_file() -> Tested {
    for size in [1, 999, (1 << 20) + 3, PIECE, PIECE + 1, 2 * PIECE] {
        assert_hashed_in_pieces(size)?;
    }
    Ok(())
}

#[test]
fn the_identity_does_not_confuse_where_one_file_ends_and_the_next_begins() -> Tested {
    let first = with(with(parts(&formula())?, GPU_GRAPH, b"ab"), CPU_GRAPH, b"c");
    let second = with(with(parts(&formula())?, GPU_GRAPH, b"a"), CPU_GRAPH, b"bc");
    assert_ne!(named(&Rig::new(), &first)?, named(&Rig::new(), &second)?);
    Ok(())
}

#[test]
fn a_recipe_that_is_too_large_or_malformed_is_refused() -> Tested {
    let long = format!("{}{}", formula(), " ".repeat(64 << 10));
    assert!(text_of(&refusal(&long, FORMULA, long.as_bytes())?).contains("64 KiB"));
    let bad = refusal("{}", FORMULA, b"{}")?;
    assert!(matches!(bad, Unfit::Part { .. }), "{bad}");
    let limit = format!("{}{}", formula(), " ".repeat((64 << 10) - formula().len()));
    assert_eq!(opened_by(&parts(&limit)?)?.formula().width, WIDTH);
    Ok(())
}

#[test]
fn a_recipe_that_names_a_file_outside_the_folder_is_refused() -> Tested {
    let outside = formula().replace("\"tokenizer.json\"", "\"../tokenizer.json\"");
    assert_eq!(refused_by(&parts(&outside)?)?, Unfit::Outside("../tokenizer.json".to_owned()));
    Ok(())
}

#[test]
fn a_width_other_than_the_graphs_is_refused() -> Tested {
    for width in ["0", "3", "5"] {
        let text = formula().replace("\"width\":4", &format!("\"width\":{width}"));
        let unfit = refused_by(&parts(&text)?)?;
        assert!(matches!(&unfit, Unfit::Part { .. }), "{width}: {unfit}");
        assert!(text_of(&unfit).contains("width"), "{width}: {unfit}");
    }
    Ok(())
}

#[test]
fn a_ranking_package_needs_a_graph_that_answers_with_one_value() -> Tested {
    let ranking = formula().replace("\"embedding\",\"width\":4", "\"ranking\",\"width\":1");
    let unfit = refused_by(&parts(&ranking)?)?;
    assert!(text_of(&unfit).contains("ranking"), "{unfit}");
    let one = with(parts(&ranking)?, REFERENCE, &reference(1)?);
    assert_eq!(opened_by(&one)?.formula().kind, Purpose::Ranking);
    Ok(())
}

#[test]
fn a_reference_longer_than_the_recipes_most_tokens_is_refused() -> Tested {
    let short = formula().replace("\"most_tokens\":512", "\"most_tokens\":2");
    let unfit = refused_by(&parts(&short)?)?;
    assert!(matches!(&unfit, Unfit::Part { what, .. } if what.contains("most_tokens")), "{unfit}");
    let exact = formula().replace("\"most_tokens\":512", "\"most_tokens\":3");
    assert_eq!(opened_by(&parts(&exact)?)?.formula().most_tokens, 3);
    Ok(())
}

#[test]
fn a_tokenizer_that_cannot_be_used_is_refused() -> Tested {
    let unfit = refusal(&formula(), TOKENIZER, b"{}")?;
    assert!(matches!(unfit, Unfit::Tokens(_)), "{unfit}");
    Ok(())
}

#[test]
fn a_tokenizer_that_knows_a_token_beyond_the_models_table_is_refused() -> Tested {
    let highest = Tokens::load(sift_testkit::tiny::tokenizer().as_bytes(), 512)?.highest().ok_or("a vocabulary")?;
    assert_eq!(usize::try_from(highest)?, sift_testkit::seeded::VOCABULARY.len().saturating_add(2));
    let short = formula().replace("\"vocabulary\":4096", &format!("\"vocabulary\":{highest}"));
    let unfit = refused_by(&parts(&short)?)?;
    let lacking = format!("knows the token {highest}, which the model's table of {highest} rows lacks");
    assert!(matches!(&unfit, Unfit::Part { what, .. } if *what == lacking), "{unfit}");
    let exact = formula().replace("\"vocabulary\":4096", &format!("\"vocabulary\":{}", highest.saturating_add(1)));
    assert_eq!(opened_by(&parts(&exact)?)?.formula().vocabulary, highest.saturating_add(1));
    Ok(())
}

#[test]
fn a_damaged_reference_is_refused_by_its_file() -> Tested {
    let damaged = refusal(&formula(), REFERENCE, b"not a reference")?;
    assert!(matches!(damaged, Unfit::Part { .. }), "{damaged}");
    let large = refusal(&formula(), REFERENCE, &vec![0_u8; (16 << 20) + 1])?;
    assert!(matches!(&large, Unfit::Part { what, .. } if what.contains("16 MiB")), "{large}");
    let full = refusal(&formula(), REFERENCE, &vec![0_u8; 16 << 20])?;
    assert!(matches!(&full, Unfit::Part { what, .. } if !what.contains("16 MiB")), "{full}");
    Ok(())
}

#[test]
fn a_damaged_reference_is_refused_under_the_name_its_recipe_gives_it() -> Tested {
    let mut held = parts(&formula().replace(REFERENCE, "checks.dat"))?;
    for part in held.iter_mut().filter(|part| part.name == REFERENCE) {
        *part = Part { name: "checks.dat", bytes: b"not a reference".to_vec() };
    }
    let Unfit::Part { file, .. } = refused_by(&held)? else { return Err("another refusal".into()) };
    assert_eq!(file, "checks.dat");
    Ok(())
}

#[test]
fn a_tokenizer_larger_than_64_mib_is_refused_before_it_is_read() -> Tested {
    let rig = Rig::new();
    let folder = placed(&rig, &with(parts(&formula())?, TOKENIZER, &vec![b' '; (64 << 20) + 1]))?;
    let before = rig.memory.faults.reads();
    let large = opened(&rig, &folder).err();
    assert_eq!(large, Some(Unfit::part(TOKENIZER, "is larger than 64 MiB")));
    assert_eq!(rig.memory.faults.reads().saturating_sub(before), 1);
    Ok(())
}

#[test]
fn a_damaged_weights_header_is_refused_by_its_file() -> Tested {
    for file in [GPU_WEIGHTS, CPU_WEIGHTS] {
        let unfit = refusal(&formula(), file, &safetensors(&HEADER.replace("[0,8]", "[0,16]"), &[0; 8]))?;
        assert!(matches!(&unfit, Unfit::Part { file: named, .. } if named.ends_with(file)), "{file}: {unfit}");
    }
    Ok(())
}

fn checked(rig: &Rig, folder: &Path) -> Result<Package, Unfit> {
    Package::open(&rig.memory, folder, Trust::Contents, rig.deadline())
}

#[test]
fn each_refusal_says_what_to_do() {
    let altered = Unfit::Altered { named: "aa".to_owned(), found: "bb".to_owned() };
    let sentence = altered.to_string();
    assert!(sentence.contains("aa") && sentence.contains("bb") && sentence.contains("build it again"), "{sentence}");
    let name = Unfit::Name("model".to_owned()).to_string();
    assert!(name.contains("`model`") && name.contains("64 hex digits"), "{name}");
}

fn words(rig: &Rig, folder: &Path) -> Result<PackageWords, Unfit> {
    PackageWords::open(&rig.memory, folder, Trust::Contents, rig.deadline())
}

#[test]
fn the_recipe_and_the_tokenizer_open_alone_and_a_package_without_them_does_not() -> Tested {
    let whole = parts(&formula())?;
    let rig = Rig::new();
    let folder = PathBuf::from(named(&rig, &whole)?.to_string());
    for part in whole.iter().filter(|part| [FORMULA, TOKENIZER].contains(&part.name)) {
        rig.put(&folder.join(part.name), &part.bytes)?;
    }
    let alone = words(&rig, &folder)?;
    assert_eq!(alone.name().to_string(), folder.to_string_lossy());
    assert_eq!((alone.formula().width, alone.tokenizer()), (WIDTH, sift_testkit::tiny::tokenizer().as_bytes()));
    let graph = opened(&rig, &folder).err();
    assert!(matches!(&graph, Some(Unfit::Unreadable(Failure::Missing(_)))), "{graph:?}");
    for missing in [FORMULA, TOKENIZER] {
        let lacking = Rig::new();
        for part in whole.iter().filter(|part| [FORMULA, TOKENIZER].contains(&part.name) && part.name != missing) {
            lacking.put(&folder.join(part.name), &part.bytes)?;
        }
        let refused = words(&lacking, &folder).err().ok_or("a refusal")?.to_string();
        assert!(refused.contains(if missing == FORMULA { "package" } else { missing }), "{missing}: {refused}");
    }
    Ok(())
}

#[test]
fn the_recipe_of_a_whole_package_is_checked_against_its_name() -> Tested {
    let rig = Rig::new();
    let whole = parts(&formula())?;
    let folder = installed(&rig, &whole)?;
    assert_eq!(words(&rig, &folder)?.name(), named(&rig, &whole)?);
    let altered = with(whole, CPU_GRAPH, b"another graph");
    let found = named(&rig, &altered)?.to_string();
    rig.put(&folder.join(CPU_GRAPH), b"another graph")?;
    let refused = words(&rig, &folder).err();
    assert_eq!(refused, Some(Unfit::Altered { named: folder.to_string_lossy().into_owned(), found }));
    Ok(())
}

#[test]
fn a_tokenizer_that_knows_a_token_the_model_lacks_is_refused_also_alone() -> Tested {
    let highest = Tokens::load(sift_testkit::tiny::tokenizer().as_bytes(), 512)?.highest().ok_or("a vocabulary")?;
    let rig = Rig::new();
    let short = formula().replace("\"vocabulary\":4096", &format!("\"vocabulary\":{highest}"));
    let folder = placed(&rig, &parts(&short)?)?;
    let what = format!("knows the token {highest}, which the model's table of {highest} rows lacks");
    assert_eq!(words(&rig, &folder).err(), Some(Unfit::part(TOKENIZER, what)));
    Ok(())
}

#[test]
fn a_recipe_beside_a_file_that_cannot_be_looked_at_is_refused_with_why() -> Tested {
    let (rig, whole) = (Rig::new(), parts(&formula())?);
    let folder = PathBuf::from(named(&rig, &whole)?.to_string());
    let path = folder.join(REFERENCE);
    let files = Lying { odd: Some(path.clone()), ..Lying::new() };
    for part in whole.iter().filter(|part| [FORMULA, TOKENIZER].contains(&part.name)) {
        files.inner.write(&folder.join(part.name), &part.bytes)?;
    }
    let refused = PackageWords::open(&files, &folder, Trust::Contents, rig.deadline()).err();
    let reason = "it is no folder".to_owned();
    assert_eq!(refused, Some(Unfit::Unreadable(Failure::Refused { path, reason })));
    Ok(())
}

fn borrowed(held: &impl AsRef<PackageWords>) -> &PackageWords {
    held.as_ref()
}

#[test]
fn a_package_and_its_words_are_each_borrowed_as_the_words_of_the_package() -> Tested {
    let rig = Rig::new();
    let folder = installed(&rig, &parts(&formula())?)?;
    let package = opened(&rig, &folder)?;
    let words: &PackageWords = package.as_ref();
    let again = borrowed(words);
    let named = (folder.to_string_lossy().into_owned(), sift_testkit::tiny::tokenizer().into_bytes());
    for held in [words, again] {
        assert_eq!((held.name().to_string(), held.tokenizer().to_vec()), named);
    }
    Ok(())
}
