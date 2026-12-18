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

#[derive(Default)]
struct Scanner {
    within: Within,
    commented: bool,
}

#[must_use]
pub fn faults(sources: &[Source]) -> Vec<String> {
    let mut found = Vec::new();
    for source in sources {
        let mut scanner = Scanner::default();
        for (number, line) in (1_usize..).zip(&source.lines) {
            if scanner.holds_comment(&line.chars().collect::<Vec<char>>()) {
                found.push(format!("{}:{number}: {SAID}", source.path));
            }
        }
    }
    found
}

impl Scanner {
    fn holds_comment(&mut self, line: &[char]) -> bool {
        self.commented = self.within == Within::Comment;
        let mut place = 0;
        while place < line.len() {
            place = match self.within {
                Within::Code => match self.code(line, place) {
                    Some(next) => next,
                    None => return true,
                },
                Within::Text => self.text(line, place),
                Within::Raw(hashes) => self.raw(line, place, hashes),
                Within::Comment => self.comment(line, place),
            };
        }
        self.commented
    }

    fn code(&mut self, line: &[char], place: usize) -> Option<usize> {
        let next = line.get(place.saturating_add(1)).copied();
        match (line.get(place).copied(), next) {
            (Some('/'), Some('/')) => None,
            (Some('/'), Some('*')) => {
                self.commented = true;
                self.within = Within::Comment;
                Some(place.saturating_add(2))
            }
            (Some('"'), _) => {
                self.within = Within::Text;
                Some(place.saturating_add(1))
            }
            (Some('r'), _) => Some(self.opened_raw(line, place)),
            (Some('\''), _) => Some(place.saturating_add(quoted(line, place))),
            _ => Some(place.saturating_add(1)),
        }
    }

    fn text(&mut self, line: &[char], place: usize) -> usize {
        match line.get(place) {
            Some('\\') => place.saturating_add(2),
            Some('"') => {
                self.within = Within::Code;
                place.saturating_add(1)
            }
            _ => place.saturating_add(1),
        }
    }

    fn raw(&mut self, line: &[char], place: usize, hashes: usize) -> usize {
        let closes = line.get(place) == Some(&'"')
            && line.iter().skip(place.saturating_add(1)).take(hashes).filter(|letter| **letter == '#').count()
                == hashes;
        if closes {
            self.within = Within::Code;
            return place.saturating_add(1).saturating_add(hashes);
        }
        place.saturating_add(1)
    }

    fn comment(&mut self, line: &[char], place: usize) -> usize {
        if line.get(place) == Some(&'*') && line.get(place.saturating_add(1)) == Some(&'/') {
            self.within = Within::Code;
            return place.saturating_add(2);
        }
        place.saturating_add(1)
    }

    fn opened_raw(&mut self, line: &[char], place: usize) -> usize {
        let named = place
            .checked_sub(1)
            .and_then(|before| line.get(before))
            .is_some_and(|before| (before.is_alphanumeric() || *before == '_') && *before != 'b');
        let hashes = line.iter().skip(place.saturating_add(1)).take_while(|letter| **letter == '#').count();
        if !named && line.get(place.saturating_add(1).saturating_add(hashes)) == Some(&'"') {
            self.within = Within::Raw(hashes);
            return place.saturating_add(2).saturating_add(hashes);
        }
        place.saturating_add(1)
    }
}

fn quoted(line: &[char], place: usize) -> usize {
    match (line.get(place.saturating_add(1)), line.get(place.saturating_add(2))) {
        (Some('\\'), _) => line
            .iter()
            .skip(place.saturating_add(3))
            .position(|letter| *letter == '\'')
            .map_or(1, |end| end.saturating_add(4)),
        (Some(_), Some('\'')) => 3,
        _ => 1,
    }
}
