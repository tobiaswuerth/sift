use sift_fetch::transport::Served;
use sift_fetch::unfetched::Unfetched;

use crate::serving::first_pin;
use crate::support::{Meddled, Stocked, Tried, address_of, replied, stocked};

fn assert_astray(stock: &Stocked, to: &'static str) -> Tried<()> {
    let first = first_pin(stock)?;
    let server = Meddled::over(&stock.depot, move |_| Some(Ok(replied(Served::Moved(to.to_owned()), Vec::new()))));
    assert_eq!(stock.fetch(&server), Err(Unfetched::Astray { file: first.name.to_owned(), to: to.to_owned() }));
    assert_eq!(server.heard(), [format!("{}@0", address_of(stock, &first))]);
    Ok(())
}

#[test]
fn a_redirect_to_an_unsecured_address_or_to_no_host_is_refused() -> Tried<()> {
    let stock = stocked()?;
    for to in ["http://mirror.example.org/file", "//mirror.example.org/file", "https://", "https:///file"] {
        assert_astray(&stock, to)?;
    }
    Ok(())
}

#[test]
fn a_redirect_to_a_secure_address_and_one_to_a_path_are_followed() -> Tried<()> {
    let stock = stocked()?;
    let first = first_pin(&stock)?;
    let bytes = stock.depot.bytes(first.name)?;
    let start = address_of(&stock, &first);
    let asked_first = start.clone();
    let server = Meddled::over(&stock.depot, move |asked| {
        let moved = |to: &str| Some(Ok(replied(Served::Moved(to.to_owned()), Vec::new())));
        match asked.address {
            address if address == asked_first => moved("https://mirror.example.org/one"),
            "https://mirror.example.org/one" => moved("/two"),
            "https://mirror.example.org/two" => Some(Ok(replied(Served::Whole, bytes.clone()))),
            _ => None,
        }
    });
    assert_eq!(stock.fetch(&server), Ok(stock.place()));
    let expected = [
        format!("{start}@0"),
        "https://mirror.example.org/one@0".to_owned(),
        "https://mirror.example.org/two@0".to_owned(),
    ];
    assert_eq!(server.heard().into_iter().take(3).collect::<Vec<_>>(), expected);
    Ok(())
}

fn hops(moves: usize) -> Tried<Vec<String>> {
    let stock = stocked()?;
    let first = first_pin(&stock)?;
    let bytes = stock.depot.bytes(first.name)?;
    let start = address_of(&stock, &first);
    let target = format!("https://huggingface.co/hop{moves}");
    let server = Meddled::over(&stock.depot, move |asked| {
        let hop = asked.address.strip_prefix("https://huggingface.co/hop").and_then(|hop| hop.parse::<usize>().ok());
        let next = if asked.address == start { Some(1) } else { hop.map(|hop| hop.saturating_add(1)) };
        if asked.address == target {
            return Some(Ok(replied(Served::Whole, bytes.clone())));
        }
        next.map(|next| Ok(replied(Served::Moved(format!("/hop{next}")), Vec::new())))
    });
    let outcome = stock.fetch(&server);
    let expected = if moves > 5 {
        Err(Unfetched::Astray { file: first.name.to_owned(), to: "https://huggingface.co/hop6".to_owned() })
    } else {
        Ok(stock.place())
    };
    assert_eq!(outcome, expected);
    Ok(server.heard().into_iter().filter(|asked| asked.contains("/hop")).collect())
}

#[test]
fn five_moves_are_followed() -> Tried<()> {
    let expected: Vec<String> = (1..=5).map(|hop| format!("https://huggingface.co/hop{hop}@0")).collect();
    assert_eq!(hops(5)?, expected);
    Ok(())
}

#[test]
fn more_than_five_moves_are_refused() -> Tried<()> {
    let expected: Vec<String> = (1..=5).map(|hop| format!("https://huggingface.co/hop{hop}@0")).collect();
    assert_eq!(hops(6)?, expected);
    Ok(())
}
