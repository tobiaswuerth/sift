use sift_model::unfit::Unfit;

use crate::published::{QWEN, ranker, with};

type Tested = Result<(), Box<dyn std::error::Error>>;

const WRAPPED: &str = "config_sentence_transformers.json";
const MODULES: &str = "modules.json";
const NORMALIZED: &str = "[{\"type\": \"a.Transformer\"}, {\"type\": \"a.Pooling\"}, {\"type\": \"a.Normalize\"}]";
const BARE: &str = "[{\"type\": \"a.Transformer\"}, {\"type\": \"a.Pooling\"}]";

#[test]
fn a_model_that_compares_its_vectors_otherwise_than_by_their_angle_is_refused() -> Tested {
    let stated = |name: &str| format!("{{\"similarity_fn_name\": {name}}}");
    for (similarity, modules) in
        [("null", BARE), ("\"cosine\"", BARE), ("\"cosine\"", NORMALIZED), ("\"dot\"", NORMALIZED)]
    {
        with(QWEN, &[(WRAPPED, &stated(similarity)), (MODULES, modules)])?;
    }
    with(&ranker(), &[(WRAPPED, &stated("\"dot\"")), (MODULES, BARE)])?;
    for (similarity, modules) in [("dot", BARE), ("euclidean", NORMALIZED), ("manhattan", NORMALIZED)] {
        let refused = with(QWEN, &[(WRAPPED, &stated(&format!("\"{similarity}\""))), (MODULES, modules)]).err();
        let what =
            format!("sets `similarity_fn_name` to `{similarity}`, where sift compares vectors by their angle alone");
        assert_eq!(refused, Some(Unfit::Setting { name: WRAPPED, what }));
    }
    Ok(())
}

#[test]
fn a_model_that_keeps_the_end_of_a_long_text_is_refused() -> Tested {
    for side in ["\"right\"", "null"] {
        with(QWEN, &[("tokenizer_config.json", &format!("{{\"truncation_side\": {side}}}"))])?;
    }
    let refused = with(QWEN, &[("tokenizer_config.json", "{\"truncation_side\": \"left\"}")]).err();
    let what = "sets `truncation_side` to `left`, where sift keeps the beginning of a text that is too long".to_owned();
    assert_eq!(refused, Some(Unfit::Setting { name: "tokenizer_config.json", what }));
    Ok(())
}
