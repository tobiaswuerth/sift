use std::io::Read;
use std::time::Duration;

use sift_fetch::transport::{Download, Served, Transport};
use sift_model::offered::ModelKind;
use sift_testkit::depot::Depot;

type Tried<T> = Result<T, Box<dyn std::error::Error>>;

struct Heard {
    answered: Served,
    body: Vec<u8>,
}

fn asked(depot: &Depot, address: &str, from: u64) -> Tried<Heard> {
    let download = Download { address, slice: None, from, length: 0, patience: Duration::from_secs(1) };
    let arrival = depot.ask(&download).map_err(|unreached| unreached.cause)?;
    let mut body = Vec::new();
    let mut reader = arrival.body;
    reader.read_to_end(&mut body)?;
    Ok(Heard { answered: arrival.answered, body })
}

#[test]
fn a_shelf_serves_the_files_of_a_folder_with_their_pins() -> Tried<()> {
    let home = tempfile::tempdir()?;
    let folder = home.path().join("abc");
    std::fs::create_dir_all(folder.join("inner"))?;
    std::fs::write(folder.join("inner").join("b"), b"bytes")?;
    std::fs::write(folder.join("a"), b"a")?;
    let depot = Depot::stocked(&folder, "made", ModelKind::Ranking)?;
    let entry = *depot.entry();
    let pins: Vec<String> = entry.files.iter().map(|pin| format!("{} {}", pin.name, pin.length)).collect();
    assert_eq!((entry.name, entry.kind, entry.hash), ("made", ModelKind::Ranking, "abc"));
    assert_eq!(pins, ["a 1", "inner/b 5"]);
    let address = format!("{}/inner/b", entry.address());
    let part = asked(&depot, &address, 2)?;
    assert_eq!((part.answered, part.body), (Served::Part { from: 2 }, b"tes".to_vec()));
    let missing = asked(&depot, "https://example.org/nothing", 0)?;
    assert_eq!((missing.answered, missing.body), (Served::Refused(404), Vec::new()));
    assert_eq!(depot.asked(), [format!("{address}@2"), "https://example.org/nothing@0".to_owned()]);
    assert_eq!(depot.file(&address), Some("inner/b".to_owned()));
    assert_eq!(depot.bytes("a")?, b"a");
    Ok(())
}
