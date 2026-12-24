use sift_model::formula::{Formula, Purpose};
use sift_model::unfit::Unfit;
use sift_testkit::seeded::Seeded;

use crate::parts::{Tested, formula};

const ROUNDS: u32 = 400;
const SEED: u64 = 0x4d04_0001;

fn refusal(text: &str) -> Result<Unfit, Box<dyn std::error::Error>> {
    match Formula::read(text.as_bytes()) {
        Err(unfit) => Ok(unfit),
        Ok(_) => Err(format!("the recipe was accepted: {text}").into()),
    }
}

fn changed(from: &str, to: &str) -> String {
    formula().replacen(from, to, 1)
}

fn says(unfit: &Unfit, words: &[&str]) -> bool {
    let sentence = unfit.to_string();
    words.iter().all(|word| sentence.contains(word))
}

#[test]
fn a_recipe_gives_its_kind_width_prefixes_names_files_and_cosine() -> Tested {
    let read = Formula::read(formula().as_bytes())?;
    assert_eq!(read.kind, Purpose::Embedding);
    assert_eq!((read.width, read.most_tokens), (4, 512));
    assert_eq!((read.query.as_str(), read.passage.as_str()), ("query: ", "passage: "));
    assert_eq!(read.inputs, ["input_ids", "attention_mask"]);
    assert_eq!(read.output, "embedding");
    assert_eq!(read.files.tokenizer, "tokenizer.json");
    assert_eq!(read.files.reference, "reference.bin");
    assert_eq!(read.files.gpu.graph, "graphs.gpu/model.onnx");
    assert_eq!(read.files.cpu.weights, "graphs.cpu/weights.safetensors");
    assert!((read.cosine - 0.5).abs() < f64::EPSILON);
    Ok(())
}

#[test]
fn a_ranking_recipe_has_a_width_of_one() -> Tested {
    let ranking = changed("\"embedding\",\"width\":4", "\"ranking\",\"width\":1");
    assert_eq!(Formula::read(ranking.as_bytes())?.kind, Purpose::Ranking);
    let wide = changed("\"embedding\"", "\"ranking\"");
    assert!(says(&refusal(&wide)?, &["package.json", "ranking", "width of 1"]));
    Ok(())
}

#[test]
fn a_row_for_embedding_is_no_longer_than_the_engines_take_and_one_for_ranking_as_long_as_its_recipe_says() -> Tested {
    let embedding = Formula::read(formula().as_bytes())?;
    let long = Formula { most_tokens: 8192, ..embedding.clone() };
    let short = Formula { most_tokens: 512, ..embedding };
    let ranking = Formula { kind: Purpose::Ranking, width: 1, ..long.clone() };
    assert_eq!((long.longest_row(), short.longest_row(), ranking.longest_row()), (4096, 512, 8192));
    Ok(())
}

#[test]
fn a_recipe_names_the_rows_one_call_holds() -> Tested {
    let embedding = Formula::read(formula().as_bytes())?;
    assert_eq!(embedding.most_rows(), 64);
    let ranking = changed("\"embedding\",\"width\":4", "\"ranking\",\"width\":1");
    assert_eq!(Formula::read(ranking.as_bytes())?.most_rows(), 100);
    Ok(())
}

#[test]
fn text_that_is_not_a_recipe_is_refused_naming_the_file() -> Tested {
    for text in ["", "[]", "{", "null", "{\"kind\":\"embedding\"}", "\u{feff}{}"] {
        assert!(says(&refusal(text)?, &["package.json", "build the package again"]), "{text}");
    }
    Ok(())
}

#[test]
fn a_key_that_sift_does_not_know_refuses_the_whole_recipe() -> Tested {
    let more = changed("\"cosine\"", "\"pooling\":\"mean\",\"cosine\"");
    assert!(says(&refusal(&more)?, &["pooling"]));
    let inner = changed("\"graph\":\"graphs.gpu", "\"extra\":1,\"graph\":\"graphs.gpu");
    assert!(says(&refusal(&inner)?, &["extra"]));
    Ok(())
}

#[test]
fn a_kind_other_than_embedding_or_ranking_is_refused() -> Tested {
    assert!(says(&refusal(&changed("\"embedding\"", "\"generation\""))?, &["generation"]));
    Ok(())
}

#[test]
fn a_width_of_zero_or_above_one_thousand_twenty_four_is_refused() -> Tested {
    for width in ["0", "1025", "4294967295"] {
        let text = changed("\"width\":4", &format!("\"width\":{width}"));
        assert!(says(&refusal(&text)?, &["width", "1 and 1024"]), "{width}");
    }
    assert_eq!(Formula::read(changed("\"width\":4", "\"width\":1024").as_bytes())?.width, 1024);
    assert_eq!(Formula::read(changed("\"width\":4", "\"width\":1").as_bytes())?.width, 1);
    Ok(())
}

#[test]
fn a_most_tokens_of_zero_or_above_8192_is_refused() -> Tested {
    for most in ["0", "8193"] {
        let text = changed("\"most_tokens\":512", &format!("\"most_tokens\":{most}"));
        assert!(says(&refusal(&text)?, &["most_tokens", "1 and 8192"]), "{most}");
    }
    assert_eq!(Formula::read(changed("\"most_tokens\":512", "\"most_tokens\":8192").as_bytes())?.most_tokens, 8192);
    assert_eq!(Formula::read(changed("\"most_tokens\":512", "\"most_tokens\":1").as_bytes())?.most_tokens, 1);
    Ok(())
}

#[test]
fn a_vocabulary_of_zero_or_above_sixteen_million_is_refused_and_a_recipe_without_one_too() -> Tested {
    for known in ["0", "16777217"] {
        let text = changed("\"vocabulary\":4096", &format!("\"vocabulary\":{known}"));
        assert!(says(&refusal(&text)?, &["vocabulary", "1 and 16777216"]), "{known}");
    }
    assert!(says(&refusal(&changed("\"vocabulary\":4096,", ""))?, &["lacks `vocabulary`"]));
    assert_eq!(
        Formula::read(changed("\"vocabulary\":4096", "\"vocabulary\":16777216").as_bytes())?.vocabulary,
        1 << 24
    );
    assert_eq!(Formula::read(changed("\"vocabulary\":4096", "\"vocabulary\":1").as_bytes())?.vocabulary, 1);
    Ok(())
}

#[test]
fn a_prefix_longer_than_1024_bytes_is_refused() -> Tested {
    let long = "x".repeat(1025);
    assert!(says(&refusal(&changed("query: ", &long))?, &["query", "1024"]));
    assert!(says(&refusal(&changed("passage: ", &long))?, &["passage", "1024"]));
    let exact = "x".repeat(1024);
    assert_eq!(Formula::read(changed("query: ", &exact).as_bytes())?.query, exact);
    assert_eq!(Formula::read(changed("passage: ", &exact).as_bytes())?.passage, exact);
    Ok(())
}

#[test]
fn inputs_and_output_are_plain_distinct_names() -> Tested {
    let bad = ["\"\"", "\"a b\"", "\"a\\u0000\"", "\"é\"", "\"x\\n\""];
    for name in bad {
        let output = changed("\"embedding\",\"files\"", &format!("{name},\"files\""));
        assert!(says(&refusal(&output)?, &["output"]), "{name}");
        let input = changed("\"input_ids\"", name);
        assert!(says(&refusal(&input)?, &["inputs"]), "{name}");
    }
    let twice = changed("\"attention_mask\"", "\"input_ids\"");
    assert!(says(&refusal(&twice)?, &["inputs", "input_ids"]));
    let none = changed("[\"input_ids\",\"attention_mask\"]", "[]");
    assert!(says(&refusal(&none)?, &["inputs", "1 and 8"]));
    let many = changed("[\"input_ids\",\"attention_mask\"]", "[\"a\",\"b\",\"c\",\"d\",\"e\",\"f\",\"g\",\"h\",\"i\"]");
    assert!(says(&refusal(&many)?, &["inputs", "1 and 8"]));
    let long = "n".repeat(129);
    assert!(says(&refusal(&changed("\"embedding\",\"files\"", &format!("\"{long}\",\"files\"")))?, &["output", "128"]));
    let exact = "n".repeat(128);
    let kept = Formula::read(changed("\"embedding\",\"files\"", &format!("\"{exact}\",\"files\"")).as_bytes())?;
    assert_eq!(kept.output, exact);
    Ok(())
}

#[test]
fn an_output_named_like_an_input_is_refused() -> Tested {
    for input in ["input_ids", "attention_mask"] {
        let shared = changed("\"embedding\",\"files\"", &format!("\"{input}\",\"files\""));
        let what = format!("names its `output` `{input}` like one of its `inputs`");
        assert_eq!(refusal(&shared)?, Unfit::part("package.json", what), "{input}");
    }
    Ok(())
}

#[test]
fn a_cosine_must_lie_above_zero_and_at_most_one() -> Tested {
    for cosine in ["0", "-0.5", "1.0001", "2", "\"x\"", "null"] {
        let text = changed("\"cosine\":0.5", &format!("\"cosine\":{cosine}"));
        assert!(says(&refusal(&text)?, &["cosine"]), "{cosine}");
    }
    let one = Formula::read(changed("\"cosine\":0.5", "\"cosine\":1").as_bytes())?;
    assert!((one.cosine - 1.0).abs() < f64::EPSILON);
    Ok(())
}

#[test]
fn a_file_that_does_not_lie_inside_the_folder_is_refused_with_its_name() -> Tested {
    let escapes = ["../x", "/etc/x", "a/../b", "a//b", "./a", "a/.", "a\\b", "C:x", "", "a/", "a\u{0}b", "é"];
    for name in escapes {
        for place in ["tokenizer.json", "reference.bin", "graphs.gpu/model.onnx", "graphs.cpu/weights.safetensors"] {
            let text = changed(&format!("\"{place}\""), &serde_name(name));
            let unfit = refusal(&text)?;
            assert_eq!(unfit, Unfit::Outside(name.to_owned()), "{name} for {place}");
            assert!(says(&unfit, &["relative path", name]), "{name}");
        }
    }
    let long = "a".repeat(129);
    assert_eq!(refusal(&changed("\"tokenizer.json\"", &serde_name(&long)))?, Unfit::Outside(long));
    let longest = refusal(&changed("\"tokenizer.json\"", &serde_name(&"a".repeat(50_000))))?;
    assert_eq!(longest, Unfit::Outside(format!("{}...", "a".repeat(256))));
    let exact = "a".repeat(128);
    let kept = Formula::read(changed("\"tokenizer.json\"", &serde_name(&exact)).as_bytes())?;
    assert_eq!(kept.files.tokenizer, exact);
    Ok(())
}

fn serde_name(name: &str) -> String {
    let slash = char::from(92_u8);
    let text = name.replace(slash, &format!("{slash}{slash}")).replace('\0', &format!("{slash}u0000"));
    format!("\"{text}\"")
}

#[test]
fn two_roles_may_not_share_a_file() -> Tested {
    let text = changed("\"reference.bin\"", "\"tokenizer.json\"");
    assert!(says(&refusal(&text)?, &["tokenizer.json", "twice"]));
    let graphs = changed("\"graphs.cpu/model.onnx\"", "\"graphs.gpu/model.onnx\"");
    assert!(says(&refusal(&graphs)?, &["graphs.gpu/model.onnx", "twice"]));
    Ok(())
}

fn hostile(seeded: &mut Seeded) -> Vec<u8> {
    let mut bytes = formula().into_bytes();
    for _ in 0..=seeded.below(4) {
        let at = usize::try_from(seeded.below(u64::try_from(bytes.len().max(1)).unwrap_or(1))).unwrap_or(0);
        match seeded.below(5) {
            0 => bytes.truncate(at),
            1 => bytes.splice(at..at, seeded.bytes(3)).for_each(drop),
            2 => bytes.splice(at..at, [b'"', b'\\', 0]).for_each(drop),
            3 => bytes.splice(at..at, "9999999999999999999999".bytes()).for_each(drop),
            _ => bytes = seeded.bytes(at),
        }
    }
    bytes
}

const PUBLISHED: [&str; 2] = [
    "{\"kind\":\"embedding\",\"width\":1024,\"most_tokens\":8192,\"vocabulary\":151936,\
     \"query\":\"Represent the query for retrieving supporting documents: \",\
     \"passage\":\"Represent the document for retrieval: \",\"inputs\":[\"input_ids\",\"attention_mask\"],\
     \"output\":\"vectors\",\"files\":{\"tokenizer\":\"tokenizer.json\",\"reference\":\"reference.bin\",\
     \"gpu\":{\"graph\":\"graphs.gpu/model.onnx\",\"weights\":\"graphs.gpu/weights.safetensors\"},\
     \"cpu\":{\"graph\":\"graphs.cpu/model.onnx\",\"weights\":\"graphs.cpu/weights.safetensors\"}},\"cosine\":0.999}",
    "{\"kind\":\"ranking\",\"width\":1,\"most_tokens\":512,\"vocabulary\":256000,\"query\":\"\",\"passage\":\"\",\
     \"inputs\":[\"input_ids\",\"attention_mask\"],\"output\":\"scores\",\
     \"files\":{\"tokenizer\":\"tokenizer.json\",\"reference\":\"reference.bin\",\
     \"gpu\":{\"graph\":\"graphs.gpu/model.onnx\",\"weights\":\"graphs.gpu/weights.safetensors\"},\
     \"cpu\":{\"graph\":\"graphs.cpu/model.onnx\",\"weights\":\"graphs.cpu/weights.safetensors\"}},\"cosine\":0.999}",
];

#[test]
fn the_recipes_of_the_two_published_packages_are_written_byte_for_byte() -> Tested {
    for published in PUBLISHED {
        assert_eq!(Formula::read(published.as_bytes())?.text(), published);
    }
    Ok(())
}

#[test]
fn a_recipe_written_again_reads_as_the_same_recipe_whatever_its_text_holds() -> Tested {
    let awkward = "say \"hi\" \\ path\r\nline\ttab\u{1}\u{7f} caf\u{e9} \u{65e5}\u{672c}";
    let mut odd = Formula::read(formula().as_bytes())?;
    odd.query = awkward.to_owned();
    odd.cosine = 1.0;
    assert_eq!(Formula::read(odd.text().as_bytes())?, odd);
    let mut seeded = Seeded::new(SEED);
    let mut read = 0_u32;
    for _ in 0..ROUNDS {
        if let Ok(formula) = Formula::read(&hostile(&mut seeded)) {
            assert_eq!(Formula::read(formula.text().as_bytes())?, formula);
            read += 1;
        }
    }
    assert_eq!(read, 12);
    Ok(())
}

#[test]
fn hostile_recipes_are_refused() {
    let mut seeded = Seeded::new(SEED);
    let (mut read, mut refused) = (0_u32, 0_u32);
    for _ in 0..ROUNDS {
        match Formula::read(&hostile(&mut seeded)) {
            Ok(formula) => {
                assert!((1..=1024).contains(&formula.width), "{}", formula.width);
                assert!((1..=8192).contains(&formula.most_tokens), "{}", formula.most_tokens);
                read += 1;
            }
            Err(unfit) => {
                assert!(unfit.to_string().contains("package.json"), "{unfit}");
                refused += 1;
            }
        }
    }
    assert!(read > 0 && refused > 0, "{read} read, {refused} refused");
}

#[test]
fn a_key_that_is_missing_or_of_the_wrong_type_is_named() -> Tested {
    let cases = [
        ("\"query\":\"query: \",", "", "lacks `query`"),
        ("\"query\":\"query: \"", "\"query\":5", "`query` that is not text"),
        ("\"width\":4", "\"width\":\"4\"", "`width` that is not a whole number"),
        ("\"width\":4", "\"width\":4.5", "`width` that is not a whole number"),
        ("[\"input_ids\",\"attention_mask\"]", "\"input_ids\"", "`inputs` that are not a list"),
        ("[\"input_ids\",\"attention_mask\"]", "[5]", "`inputs` name"),
        ("\"cosine\":0.5", "\"cosine\":\"high\"", "`cosine` that is not a number"),
        (
            "\"gpu\":{\"graph\":\"graphs.gpu/model.onnx\",\"weights\":\"graphs.gpu/weights.safetensors\"}",
            "\"gpu\":5",
            "`gpu`",
        ),
        ("\"kind\":\"embedding\",", "\"kind\":5,", "`kind` that is not text"),
        ("\"output\":\"embedding\",", "", "lacks `output`"),
    ];
    for (from, to, word) in cases {
        let unfit = refusal(&changed(from, to))?;
        assert!(says(&unfit, &[word]), "{word}: {unfit}");
    }
    Ok(())
}

#[test]
fn a_recipe_that_names_other_inputs_than_a_session_fills_is_refused() -> Tested {
    let named = "[\"input_ids\",\"attention_mask\"]";
    for other in ["[\"input_ids\"]", "[\"attention_mask\",\"input_ids\"]", "[\"tokens\",\"attention_mask\"]"] {
        let unfit = refusal(&changed(named, other))?;
        assert!(says(&unfit, &["`inputs`", "`input_ids` and `attention_mask`"]), "{other}: {unfit}");
    }
    Ok(())
}

#[test]
fn a_refused_recipe_repeats_no_more_than_a_piece_of_itself() -> Tested {
    let long = "w".repeat(60_000);
    let recipes = [
        changed("\"embedding\",\"width\"", &format!("\"{long}\",\"width\"")),
        changed("\"kind\"", &format!("\"{long}\"")),
        changed("\"tokenizer.json\"", &format!("\"../{long}\"")),
    ];
    for recipe in recipes {
        let said = refusal(&recipe)?.to_string();
        assert!(said.len() < 500 && said.contains("wwww"), "{said:.500}");
    }
    Ok(())
}
