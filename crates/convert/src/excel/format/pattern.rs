use super::dated::{Dated, dated};
use super::language::DateWords;
use super::numeric::{Numeric, numeric};
use super::symbol::{Condition, Symbol};

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Pattern {
    Number(Numeric),
    Date(Dated),
    Text(Vec<Symbol>),
    General(Vec<Symbol>),
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Branch {
    pub(super) condition: Option<Condition>,
    pub(super) pattern: Pattern,
}

pub(super) fn branch(symbols: &[Symbol]) -> Branch {
    let condition = symbols
        .iter()
        .find_map(|symbol| if let Symbol::Condition(condition) = symbol { Some(*condition) } else { None });
    let words =
        symbols.iter().find_map(|symbol| if let Symbol::Language(words) = symbol { Some(*words) } else { None });
    let kept = symbols.iter().filter(|symbol| !matches!(symbol, Symbol::Condition(_) | Symbol::Language(_)));
    let kept: Vec<Symbol> = kept.cloned().collect();
    let timed = kept
        .iter()
        .any(|symbol| matches!(symbol, Symbol::Letters { .. } | Symbol::Meridiem(_) | Symbol::Elapsed { .. }));
    let digits = kept.iter().any(|symbol| matches!(symbol, Symbol::Digit(_)));
    let pattern = if timed {
        Pattern::Date(dated(&kept, words.unwrap_or_else(DateWords::english)))
    } else if kept.contains(&Symbol::General) {
        Pattern::General(kept)
    } else if kept.contains(&Symbol::At) && !digits {
        Pattern::Text(kept)
    } else {
        Pattern::Number(numeric(&kept))
    };
    Branch { condition, pattern }
}

pub(super) fn filled(symbols: &[Symbol], placeholder: &Symbol, with: &str) -> String {
    let shown = |symbol: &Symbol| {
        if let Symbol::Literal(text) = symbol {
            text.clone()
        } else if symbol == placeholder {
            with.to_owned()
        } else {
            String::new()
        }
    };
    symbols.iter().map(shown).collect()
}
