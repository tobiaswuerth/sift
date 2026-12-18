use crate::sources::Source;

pub const SAID: &str = "comments are not written here: say it in a name, or in docs/";

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Within {
    #[default]
    Code,
    Text,
    Raw(usize),
    Comment,
}

#[must_use]
pub fn faults(sources: &[Source]) -> Vec<String> {
    let mut found = Vec::new();
    for source in sources {
        let mut within = Within::Code;
        for (number, line) in source.lines.iter().enumerate() {
            let commented;
            (commented, within) = scanned(&line.chars().collect::<Vec<char>>(), within);
            if commented {
                found.push(format!("{}:{}: {SAID}", source.path, number + 1));
            }
        }
    }
    found
}

fn scanned(line: &[char], mut within: Within) -> (bool, Within) {
    let mut commented = within == Within::Comment;
    let mut place = 0;
    while let Some(letter) = line.get(place).copied() {
        let next = line.get(place + 1).copied();
        (within, place) = match (within, letter, next) {
            (Within::Code, '/', Some('/')) => return (true, Within::Code),
            (Within::Code, '/', Some('*')) => {
                commented = true;
                (Within::Comment, place + 2)
            }
            (Within::Comment, '*', Some('/')) => (Within::Code, place + 2),
            (Within::Code, '"', _) => (Within::Text, place + 1),
            (Within::Code, 'r', _) => raw(line, place),
            (Within::Code, '\'', _) => (Within::Code, place + quoted(line, place)),
            (Within::Text, '\\', _) => (Within::Text, place + 2),
            (Within::Text, '"', _) => (Within::Code, place + 1),
            (Within::Raw(hashes), '"', _) if closes(line, place, hashes) => (Within::Code, place + 1 + hashes),
            _ => (within, place + 1),
        };
    }
    (commented, within)
}

fn raw(line: &[char], place: usize) -> (Within, usize) {
    let named = place
        .checked_sub(1)
        .and_then(|before| line.get(before))
        .is_some_and(|before| (before.is_alphanumeric() || *before == '_') && *before != 'b');
    let hashes = line.iter().skip(place + 1).take_while(|letter| **letter == '#').count();
    if !named && line.get(place + 1 + hashes) == Some(&'"') {
        (Within::Raw(hashes), place + 2 + hashes)
    } else {
        (Within::Code, place + 1)
    }
}

fn closes(line: &[char], place: usize, hashes: usize) -> bool {
    line.iter().skip(place + 1).take(hashes).filter(|letter| **letter == '#').count() == hashes
}

fn quoted(line: &[char], place: usize) -> usize {
    match (line.get(place + 1), line.get(place + 2)) {
        (Some('\\'), _) => line.iter().skip(place + 3).position(|letter| *letter == '\'').map_or(1, |end| end + 4),
        (Some(_), Some('\'')) => 3,
        _ => 1,
    }
}
