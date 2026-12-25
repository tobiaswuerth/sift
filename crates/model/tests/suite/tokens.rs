use sift_model::tokens::Tokens;
use sift_model::unfit::Unfit;
use sift_testkit::seeded::Seeded;
use sift_testkit::tiny::{id, tokenizer};

type Tested = Result<(), Box<dyn std::error::Error>>;

const START: u32 = 1;
const END: u32 = 2;

fn loaded(most: u32) -> Result<Tokens, Unfit> {
    Tokens::load(tokenizer().as_bytes(), most)
}

fn ids_of(words: &[&str]) -> Vec<u32> {
    words.iter().map(|word| id(word).unwrap_or(0)).collect()
}

#[test]
fn a_text_becomes_its_word_ids_between_a_start_and_an_end_token() -> Tested {
    let tokens = loaded(512)?;
    let expected = [vec![START], ids_of(&["amber", "dune", "estuary"]), vec![END]].concat();
    assert_eq!(tokens.ids("amber dune estuary")?, expected);
    assert_eq!(tokens.ids("  amber \n\t dune   estuary ")?, expected);
    assert_eq!(tokens.ids("")?, [START, END]);
    Ok(())
}

#[test]
fn a_tokenizer_that_is_refused_is_quoted_no_further_than_a_piece() -> Tested {
    let word = "w".repeat(100_000);
    let model = format!("{{\"type\": \"BPE\", \"vocab\": {{\"a\": 0}}, \"merges\": [\"{word} a\"]}}");
    let torn = tokenizer_of(&model);
    let said = Tokens::load(torn.as_bytes(), 512).err().ok_or("a tokenizer")?.to_string();
    assert!(said.len() < 500 && said.contains("wwww"), "{said:.600}");
    Ok(())
}

fn tokenizer_of(model: &str) -> String {
    let unset = ["normalizer", "pre_tokenizer", "post_processor", "decoder"].map(|part| format!("\"{part}\": null, "));
    format!("{{\"version\": \"1.0\", \"added_tokens\": [], {}\"model\": {model}}}", unset.concat())
}

#[test]
fn unknown_words_and_punctuation_become_the_unknown_token() -> Tested {
    let tokens = loaded(512)?;
    let known = id("cedar").ok_or("a known word")?;
    assert_eq!(tokens.ids("cedar, nonsense")?, [START, known, 0, 0, END]);
    Ok(())
}

#[test]
fn a_text_longer_than_the_most_is_cut_but_keeps_its_start_and_end() -> Tested {
    let mut seeded = Seeded::new(8);
    for most in [3_u32, 4, 10, 40] {
        let tokens = loaded(most)?;
        for count in [0_u64, 1, 5, 38, 200] {
            let text = seeded.words(count);
            let whole = loaded(10_000)?.ids(&text)?;
            let cut = tokens.ids(&text)?;
            let room = usize::try_from(most)?;
            assert_eq!(cut.len(), whole.len().min(room), "most {most}, {count} words");
            assert_eq!((cut.first(), cut.last()), (Some(&START), Some(&END)));
            let inner = cut.len() - 2;
            assert_eq!(cut.get(1..=inner), whole.get(1..=inner), "the kept words are the first ones");
        }
    }
    Ok(())
}

#[test]
fn a_tokenizer_file_that_is_no_tokenizer_is_unfit() {
    let cases: [&[u8]; 5] = [b"", b"not json", b"{}", b"{\"model\": {\"type\": \"Nonsense\"}}", &[0xff, 0xfe, 0x00]];
    for bytes in cases {
        let unfit = Tokens::load(bytes, 512).err();
        assert!(matches!(unfit, Some(Unfit::Tokens(_))), "{bytes:?}");
    }
}

#[test]
fn a_token_failure_reads_as_the_tokenizer_cannot_be_used() {
    let unfit = Tokens::load(b"not json", 512).err().map(|unfit| unfit.to_string());
    assert!(unfit.is_some_and(|text| text.starts_with("the model's tokenizer.json cannot be used: ")));
}

#[test]
fn a_pair_of_texts_is_its_two_texts_between_start_and_end_tokens() -> Tested {
    let tokens = loaded(512)?;
    let expected = [vec![START], ids_of(&["amber"]), vec![END], ids_of(&["dune", "estuary"]), vec![END]].concat();
    assert_eq!(tokens.pair("amber", "dune estuary")?, expected);
    Ok(())
}

#[test]
fn a_tokenizer_that_keeps_the_end_of_a_long_text_is_unfit_and_one_that_keeps_the_beginning_is_not() -> Tested {
    let mut held: serde_json::Value = serde_json::from_str(&tokenizer())?;
    let mut cut = |side: &str| -> Result<Option<String>, serde_json::Error> {
        let limit = serde_json::json!({"direction": side, "max_length": 9, "strategy": "LongestFirst", "stride": 0});
        if let Some(parts) = held.as_object_mut() {
            parts.insert("truncation".to_owned(), limit);
        }
        Ok(Tokens::load(&serde_json::to_vec(&held)?, 512).err().map(|unfit| unfit.to_string()))
    };
    assert_eq!(cut("Right")?, None);
    let said = "the model's tokenizer.json cannot be used: it keeps the end of a text that is too long, where sift keeps \
                the beginning: use another model";
    assert_eq!(cut("Left")?.as_deref(), Some(said));
    Ok(())
}

#[test]
fn a_model_that_leaves_no_room_beside_the_tokens_of_the_tokenizer_itself_is_unfit() -> Tested {
    let said = |most: u32| loaded(most).err().map_or_default(|unfit| unfit.to_string());
    let reason = "it adds 2 tokens of its own to a text, and the model takes no more than 2 in all";
    assert!(said(2).contains(reason), "{}", said(2));
    assert!(said(1).ends_with("no more than 1 in all") && said(0).ends_with("no more than 0 in all"), "{}", said(1));
    let narrow = loaded(3)?;
    assert_eq!(narrow.ids("cedar amber")?.len(), 3);
    let paired = narrow.pair("cedar", "amber").err().map_or_default(|unfit| unfit.to_string());
    let wanted = "it adds 3 tokens of its own to a pair of texts, and the model takes no more than 3 in all";
    assert!(paired.contains(wanted), "{paired}");
    assert_eq!(loaded(4)?.pair("cedar", "amber cobalt")?.len(), 4);
    Ok(())
}
