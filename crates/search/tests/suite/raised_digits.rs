use sift_testkit::kit::Kit;

type Tested = Result<(), Box<dyn std::error::Error>>;

const FLAT: &str = "# Flat of 80 m\u{b2}\n\nIt needs 50 W/(m\u{b2}K) of heat, H\u{2082}O and good air\u{b3}.\n";
const HOUSE: &str = "# House\n\nIt needs 50 W/(m2K) of heat, H2O and little air.\n";
const BOTH: [&str; 2] = ["kit/flat.md:1-3", "kit/house.md:1-3"];

fn found(kit: &Kit, query: &str) -> Result<Vec<String>, Box<dyn std::error::Error>> {
    let answer = kit.search(query, 100_000)?;
    assert_eq!(answer.absent, [], "{query}");
    let mut found: Vec<String> = answer.hits.into_iter().map(|hit| hit.at).collect();
    found.sort_unstable();
    Ok(found)
}

#[test]
fn a_raised_digit_is_found_by_a_plain_one_and_as_it_is_written() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("flat.md", FLAT);
    kit.tree.put("house.md", HOUSE);
    kit.sync()?;
    for query in ["h2o", "m2k", "\"needs 50 W/(m2K)\"", "\"heat, H2O and\"", "H\u{2082}O", "m\u{b2}K"] {
        assert_eq!(found(&kit, query)?, BOTH, "{query}");
    }
    let [flat, _] = BOTH;
    for query in [
        "\"50 W/m2\"",
        "\"50 W/m\u{b2}\"",
        "\"heat, H2\"",
        "\"heat, H\u{2082}O and\"",
        "\"flat of 80 m2\"",
        "\"good air\"",
        "\"good air3\"",
        "\"good air\u{b3}\"",
    ] {
        assert_eq!(found(&kit, query)?, [flat], "{query}");
    }
    assert_eq!(found(&kit, "heat -h2o")?, Vec::<String>::new());
    Ok(())
}

#[test]
fn a_quoted_plain_digit_meets_a_raised_one_in_the_heading_of_a_later_passage() -> Tested {
    let kit = Kit::new()?;
    let filling = "The rooms are bright and look to the garden. ".repeat(120);
    kit.tree.put("flat.md", &format!("# Flat of 80 m\u{b2}\n\n{filling}\n\nThe cellar is dry.\n"));
    kit.sync()?;
    for query in ["\"80 m2\" \"cellar is dry\"", "\"80 m\u{b2}\" \"cellar is dry\""] {
        let found: Vec<String> = kit.search(query, 4_000)?.hits.into_iter().map(|hit| hit.at).collect();
        assert_eq!(found, ["kit/flat.md:3-5"], "{query}");
    }
    Ok(())
}
