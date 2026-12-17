use std::fmt;

use crate::words::terms;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Query {
    pub wanted: Vec<String>,
    pub unwanted: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refused {
    Empty,
    Quoted,
    Prefix(String),
}

impl fmt::Display for Refused {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => formatter.write_str("the query holds no word to search for: give at least one word"),
            Self::Quoted => formatter.write_str(
                "quoted text is not searchable yet, as this index keeps no word positions: leave the quotes out",
            ),
            Self::Prefix(word) => {
                write!(formatter, "`{word}` asks for a prefix, which is not searchable yet: write the whole word")
            }
        }
    }
}

impl std::error::Error for Refused {}

pub fn parsed(text: &str) -> Result<Query, Refused> {
    if text.contains('"') {
        return Err(Refused::Quoted);
    }
    let mut query = Query::default();
    for token in text.split_whitespace().filter(|token| *token != "OR") {
        if token.ends_with('*') {
            return Err(Refused::Prefix(token.to_owned()));
        }
        if let Some(word) = token.strip_prefix('-') {
            query.unwanted.extend(terms(word).pop());
        } else {
            for term in terms(token) {
                if !query.wanted.contains(&term) {
                    query.wanted.push(term);
                }
            }
        }
    }
    if query.wanted.is_empty() { Err(Refused::Empty) } else { Ok(query) }
}
