use super::symbol::Placeholder;

const GROUP_FIGURES: usize = 3;
const SEPARATOR: char = ',';

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Grouping {
    #[default]
    Plain,
    Thousands,
}

struct Spread {
    figures: usize,
    grouping: Grouping,
}

impl Spread {
    fn push(&mut self, reversed: &mut String, figure: char) {
        if self.grouping == Grouping::Thousands
            && self.figures > 0
            && self.figures.checked_rem(GROUP_FIGURES) == Some(0)
        {
            reversed.push(SEPARATOR);
        }
        reversed.push(figure);
        self.figures = self.figures.saturating_add(1);
    }
}

pub(super) fn aligned_right(holders: &[Placeholder], figures: &str, grouping: Grouping) -> Vec<String> {
    let mut rest: Vec<char> = figures.chars().collect();
    let mut placed = Spread { figures: 0, grouping };
    let mut texts = Vec::with_capacity(holders.len());
    for (index, holder) in holders.iter().enumerate().rev() {
        let mut reversed = String::new();
        let taken = if index == 0 { rest.len().max(1) } else { 1 };
        for _ in 0..taken {
            match rest.pop().or_else(|| padding(*holder)) {
                Some(' ') => reversed.push(' '),
                Some(figure) => placed.push(&mut reversed, figure),
                None => {}
            }
        }
        texts.push(reversed.chars().rev().collect::<String>());
    }
    texts.reverse();
    texts
}

pub(super) fn aligned_left(holders: &[Placeholder], figures: &str) -> Vec<String> {
    let mut rest = figures.chars();
    holders
        .iter()
        .map(|holder| rest.next().or_else(|| padding(*holder)).map_or_else(String::new, String::from))
        .collect()
}

const fn padding(holder: Placeholder) -> Option<char> {
    match holder {
        Placeholder::Zero => Some('0'),
        Placeholder::Question => Some(' '),
        Placeholder::Hash => None,
    }
}
