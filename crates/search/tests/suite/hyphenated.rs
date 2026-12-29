use sift_search::refusal::Refusal;
use sift_testkit::kit::Kit;

type Tested = Result<(), Box<dyn std::error::Error>>;

const PIER: &str = "# Harbor\n\nThe pier is an exam-\nple of careful work.\n";
const NAMES: &str = "# Names\n\nThe plan is by Smith-\nJones of Northvale.\n";

fn found(kit: &Kit, query: &str) -> Result<Vec<String>, Refusal> {
    Ok(kit.search(query, 100_000)?.hits.into_iter().map(|hit| hit.at).collect())
}

fn harbor() -> Result<Kit, Box<dyn std::error::Error>> {
    let kit = Kit::new()?;
    kit.tree.put("pier.md", PIER);
    kit.tree.put("names.md", NAMES);
    kit.sync()?;
    Ok(kit)
}

#[test]
fn a_word_a_line_break_hyphenated_is_found_whole_and_by_its_parts_and_shown_as_written() -> Tested {
    let kit = harbor()?;
    for query in ["example", "exam", "ple"] {
        assert_eq!(found(&kit, query)?, ["kit/pier.md:1-4"], "{query}");
    }
    let shown = kit.search("example", 100_000)?.hits.into_iter().map(|hit| hit.text).collect::<Vec<_>>();
    assert_eq!(shown, [PIER.trim_end()]);
    Ok(())
}

#[test]
fn a_phrase_holds_a_word_a_line_break_hyphenated_by_either_spelling() -> Tested {
    let kit = harbor()?;
    for query in ["\"an example of\"", "\"an exam ple of\"", "\"is an example\" \"exam ple of careful\""] {
        assert_eq!(found(&kit, query)?, ["kit/pier.md:1-4"], "{query}");
    }
    assert_eq!(found(&kit, "\"an exam of\"")?, Vec::<String>::new());
    Ok(())
}

#[test]
fn a_hyphen_at_a_lines_end_before_a_capital_joins_no_word() -> Tested {
    let kit = harbor()?;
    assert_eq!(found(&kit, "smithjones")?, Vec::<String>::new());
    assert_eq!(found(&kit, "\"smith jones\"")?, ["kit/names.md:1-4"]);
    Ok(())
}
