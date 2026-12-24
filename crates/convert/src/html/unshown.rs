use crate::html::shapes::is_block;

struct Implied {
    names: &'static [&'static str],
    followers: &'static [&'static str],
    holders: &'static [&'static str],
    parents: &'static [&'static str],
}

const PARAGRAPH: &str = "p";
const TABLE: &[&str] = &["table"];
const LISTS: &[&str] = &["ul", "ol", "menu"];
const DEFINITIONS: &[&str] = &["dl"];
const TERMS: &[&str] = &["dt", "dd"];
const CELLS: &[&str] = &["td", "th"];
const TABLE_PARTS: &[&str] = &["tbody", "thead", "tfoot"];
const IMPLIED: [Implied; 5] = [
    Implied { names: &["li"], followers: &["li"], holders: LISTS, parents: LISTS },
    Implied { names: TERMS, followers: TERMS, holders: DEFINITIONS, parents: DEFINITIONS },
    Implied {
        names: CELLS,
        followers: &["td", "th", "tr", "tbody", "thead", "tfoot"],
        holders: TABLE,
        parents: &["tr", "tbody", "thead", "tfoot", "table"],
    },
    Implied {
        names: &["tr"],
        followers: &["tr", "tbody", "thead", "tfoot"],
        holders: TABLE,
        parents: &["tbody", "thead", "tfoot", "table"],
    },
    Implied { names: TABLE_PARTS, followers: TABLE_PARTS, holders: TABLE, parents: TABLE },
];

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum UnshownEnd {
    NotYet,
    Here,
    Before,
}

pub(super) struct Unshown {
    name: String,
    implied: Option<&'static Implied>,
    depth: usize,
}

fn among(names: &[&str], name: &str) -> bool {
    names.iter().any(|known| name.eq_ignore_ascii_case(known))
}

impl Unshown {
    pub(super) fn of(name: &str) -> Self {
        let implied = IMPLIED.iter().find(|implied| among(implied.names, name));
        Self { name: name.to_ascii_lowercase(), implied, depth: 0 }
    }

    pub(super) fn opened(&mut self, name: &str) -> UnshownEnd {
        let follows = self.implied.map_or_else(
            || self.name == PARAGRAPH && is_block(name),
            |implied| self.depth == 0 && among(implied.followers, name),
        );
        if follows {
            return UnshownEnd::Before;
        }
        self.depth = self.depth.saturating_add(usize::from(self.holds(name)));
        UnshownEnd::NotYet
    }

    pub(super) fn closed(&mut self, name: &str) -> UnshownEnd {
        if self.depth > 0 {
            self.depth = self.depth.saturating_sub(usize::from(self.holds(name)));
            return UnshownEnd::NotYet;
        }
        let parent = self
            .implied
            .map_or_else(|| self.name == PARAGRAPH && is_block(name), |implied| among(implied.parents, name));
        match (name.eq_ignore_ascii_case(&self.name), parent) {
            (true, _) => UnshownEnd::Here,
            (false, true) => UnshownEnd::Before,
            (false, false) => UnshownEnd::NotYet,
        }
    }

    fn holds(&self, name: &str) -> bool {
        self.implied.map_or_else(|| name.eq_ignore_ascii_case(&self.name), |implied| among(implied.holders, name))
    }
}
