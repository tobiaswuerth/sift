use sift_core::query::parsed;

type Outcome = Result<(), Box<dyn std::error::Error>>;

fn plain(text: &str) -> Result<String, Box<dyn std::error::Error>> {
    Ok(parsed(text)?.plain)
}

#[test]
fn plain_words_stay_as_written() -> Outcome {
    assert_eq!(plain("vpn access setup")?, "vpn access setup");
    Ok(())
}

#[test]
fn quotes_are_removed_and_the_phrase_stays() -> Outcome {
    assert_eq!(plain("\"lost phone\" helpdesk")?, "lost phone helpdesk");
    Ok(())
}

#[test]
fn a_left_out_word_and_the_or_word_are_dropped() -> Outcome {
    assert_eq!(plain("vpn -windows OR tunnel")?, "vpn tunnel");
    Ok(())
}

#[test]
fn a_prefix_stays_as_its_stem() -> Outcome {
    assert_eq!(plain("wire* tunnel")?, "wire tunnel");
    assert_eq!(plain("tunnel conf*")?, "tunnel conf");
    Ok(())
}

#[test]
fn every_operator_together_leaves_only_the_words() -> Outcome {
    assert_eq!(plain("\"two words\" -skip pre* OR plain")?, "two words pre plain");
    Ok(())
}
