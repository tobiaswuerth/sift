use std::env;
use std::io::Read;

const ALLOCATION_FLAG: &str = "--allocate";
const REFUSED: &str = "the allocation was refused";

fn allocation() -> Option<usize> {
    let arguments: Vec<String> = env::args().collect();
    let place = arguments.iter().position(|argument| argument == ALLOCATION_FLAG)?;
    arguments.get(place.checked_add(1)?)?.parse().ok()
}

fn reserved(bytes: usize) -> Result<usize, String> {
    let mut room: Vec<u8> = Vec::new();
    room.try_reserve_exact(bytes).map_err(|error| format!("{REFUSED}: {error}"))?;
    Ok(bytes)
}

#[test]
fn allocation_child() {
    let Some(bytes) = allocation() else {
        assert_eq!(allocation(), None);
        return;
    };
    let mut told = Vec::new();
    assert_eq!(std::io::stdin().read_to_end(&mut told).map_err(|error| error.to_string()), Ok(0));
    assert_eq!(reserved(bytes), Ok(bytes));
}
