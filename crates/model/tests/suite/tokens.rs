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
