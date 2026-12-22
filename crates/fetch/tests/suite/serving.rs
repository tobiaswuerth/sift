use std::io;

use sift_fetch::transport::{Served, Unreached};
use sift_fetch::unfetched::{Marred, Unfetched};
use sift_model::offered::FilePin;
use sift_store::files::Files;

use crate::support::{
    Meddled, PATIENCE, Stocked, Tried, address_of, asks_from, broken_after, listed_in, opens_at, replied, stocked,
};

struct Held {
    stock: Stocked,
    target: FilePin,
    bytes: u64,
}

fn half_held() -> Tried<Held> {
    let stock = stocked()?;
    let target = stock.largest()?;
    let address = address_of(&stock, &target);
    let bytes = target.length / 2;
    let front = stock.depot.bytes(target.name)?.into_iter().take(usize::try_from(bytes)?).collect::<Vec<_>>();
    let cut = Meddled::over(&stock.depot, move |asked| {
        (asked.address == address).then(|| Ok(broken_after(front.clone(), io::ErrorKind::TimedOut, "slow")))
    });
    let stalled = Unfetched::Marred { file: target.name.to_owned(), how: Marred::Stalled { patience: PATIENCE } };
    assert_eq!(stock.fetch(&cut), Err(stalled));
    Ok(Held { stock, target, bytes })
}

#[test]
fn a_server_that_stalls_is_given_up_and_the_next_call_goes_on() -> Tried<()> {
    let Held { stock, target, bytes } = half_held()?;
    let next = Meddled::over(&stock.depot, |_| None);
    assert_eq!(stock.fetch(&next), Ok(stock.place()));
    assert_eq!(next.heard(), asks_from(&stock, &target, bytes));
    assert!(opens_at(&stock, &stock.files, &stock.place()));
    Ok(())
}

#[test]
fn a_server_that_ignores_the_range_makes_the_file_start_over() -> Tried<()> {
    let Held { stock, target, bytes } = half_held()?;
    let address = address_of(&stock, &target);
    let whole = stock.depot.bytes(target.name)?;
    let server = Meddled::over(&stock.depot, move |asked| {
        (asked.address == address).then(|| Ok(replied(Served::Whole, whole.clone())))
    });
    assert_eq!(stock.fetch(&server), Ok(stock.place()));
    assert_eq!(server.heard(), asks_from(&stock, &target, bytes));
    assert_eq!(listed_in(&stock, &stock.place())?, stock.top());
    assert!(opens_at(&stock, &stock.files, &stock.place()));
    Ok(())
}

#[test]
fn an_answer_for_another_range_is_refused_and_the_bytes_held_stay() -> Tried<()> {
    let Held { stock, target, bytes } = half_held()?;
    let server = Meddled::over(&stock.depot, |asked| {
        let from = asked.from.saturating_add(1);
        (asked.from > 0).then(|| Ok(replied(Served::Part { from }, Vec::new())))
    });
    let refused = Unfetched::Refused { file: target.name.to_owned(), status: 206 };
    assert_eq!(stock.fetch(&server), Err(refused));
    assert_eq!(stock.files.length(&stock.stage().join(format!("{}.part0", target.name)))?, bytes);
    Ok(())
}

#[test]
fn a_server_that_sends_too_much_is_cut_off_and_nothing_of_the_file_is_kept() -> Tried<()> {
    let stock = stocked()?;
    let target = stock.largest()?;
    let address = address_of(&stock, &target);
    let mut bytes = stock.depot.bytes(target.name)?;
    bytes.push(0);
    let server = Meddled::over(&stock.depot, move |asked| {
        (asked.address == address).then(|| Ok(replied(Served::Whole, bytes.clone())))
    });
    let overlong = Unfetched::Marred { file: target.name.to_owned(), how: Marred::Overlong { length: target.length } };
    assert_eq!(stock.fetch(&server), Err(overlong));
    assert_eq!(stock.leftovers(&target)?, Vec::<String>::new());
    assert_eq!(listed_in(&stock, &stock.packages)?, [".staging"]);
    Ok(())
}

#[test]
fn an_answer_that_ends_early_keeps_the_bytes_and_names_the_end() -> Tried<()> {
    let stock = stocked()?;
    let target = stock.largest()?;
    let address = address_of(&stock, &target);
    let server = Meddled::over(&stock.depot, move |asked| {
        (asked.address == address).then(|| Ok(replied(Served::Whole, vec![7; 3])))
    });
    let early = Marred::Cut { held: 3, length: target.length, cause: "the server ended its answer early".to_owned() };
    let cut = Unfetched::Marred { file: target.name.to_owned(), how: early };
    assert_eq!(stock.fetch(&server), Err(cut));
    Ok(())
}

fn first_pin(stock: &Stocked) -> Tried<FilePin> {
    Ok(stock.entry().files.first().copied().ok_or("a package without files")?)
}

fn assert_astray(to: &'static str) -> Tried<()> {
    let stock = stocked()?;
    let first = first_pin(&stock)?;
    let server = Meddled::over(&stock.depot, move |_| Some(Ok(replied(Served::Moved(to.to_owned()), Vec::new()))));
    assert_eq!(stock.fetch(&server), Err(Unfetched::Astray { file: first.name.to_owned(), to: to.to_owned() }));
    assert_eq!(server.heard(), [format!("{}@0", address_of(&stock, &first))]);
    Ok(())
}

#[test]
fn a_redirect_to_an_unsecured_address_is_refused() -> Tried<()> {
    assert_astray("http://mirror.example.org/file")
}

#[test]
fn a_redirect_to_another_host_without_a_scheme_is_refused() -> Tried<()> {
    assert_astray("//mirror.example.org/file")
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

#[test]
fn a_status_other_than_success_is_refused_with_the_status() -> Tried<()> {
    let stock = stocked()?;
    let first = first_pin(&stock)?;
    let server = Meddled::over(&stock.depot, |_| Some(Ok(replied(Served::Refused(503), Vec::new()))));
    let refused = Unfetched::Refused { file: first.name.to_owned(), status: 503 };
    assert_eq!(stock.fetch(&server), Err(refused));
    Ok(())
}

#[test]
fn an_unreachable_host_is_told_in_one_sentence_that_names_the_way_by_hand() -> Tried<()> {
    let stock = stocked()?;
    let server = Meddled::over(&stock.depot, |_| {
        Some(Err(Unreached { host: "models.example.org".to_owned(), cause: "no route".to_owned() }))
    });
    let outcome = stock.fetch(&server);
    let unreached = Unfetched::Unreached { host: "models.example.org".to_owned(), cause: "no route".to_owned() };
    assert_eq!(outcome, Err(unreached));
    assert_eq!(
        outcome.map_err(|error| error.to_string()),
        Err("models.example.org could not be reached (no route): connect this machine to the network, or copy the \
             package folder from another machine and give that folder instead of the name"
            .to_owned())
    );
    Ok(())
}
