use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, HashMap};

use sift_core::query::Query;
use sift_core::words::{MOST_REPEATED, apart, clipped};
use sift_index::snapshot::Part;
use sift_index::terms::Term;
use sift_store::failure::Failure;
use sift_store::files::Io;

use crate::answer::Missing;
use crate::asked::{Asked, Tardy, in_time};
use crate::living::word_lives;

const MOST_EXPANDED: usize = 64;
const MOST_EXPANDED_IN_ALL: usize = 1_280;
const MOST_WIDE_SAID: usize = 5;
const TERMS_BETWEEN_LOOKS: usize = 1_024;
const NEAR_REACH: usize = 48;
const NEAR: usize = 2;

struct Lexicon<'a> {
    scope: u32,
    io: Io<'a>,
    part: &'a Part,
}

impl Lexicon<'_> {
    fn holding(&self, text: &str) -> Result<Option<Term>, Failure> {
        let mut found = None;
        self.part.opened.words.starting(self.io, text, &mut |term| {
            found = (term.text == text).then(|| term.clone());
            false
        })?;
        Ok(found)
    }

    fn lives(&self, term: Option<&Term>) -> Result<bool, Failure> {
        term.map_or(Ok(false), |term| word_lives(self.io, self.part, term))
    }
}

fn lexicons<'a>(asked: &'a Asked<'_>) -> impl Iterator<Item = Lexicon<'a>> {
    (0_u32..).zip(&asked.held).flat_map(move |(scope, held)| {
        let io = held.io(asked.deadline);
        held.snapshot.parts().iter().map(move |part| Lexicon { scope, io, part })
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Sighting {
    Held,
    Nowhere,
    Unsure,
}

struct Beginning {
    common: Vec<Common>,
    living: usize,
    unsure: usize,
    sight: Sighting,
}

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Common {
    held: Reverse<u64>,
    text: String,
}

#[derive(Default)]
pub(crate) struct Expanded {
    pub(crate) notes: Vec<String>,
    pub(crate) absent: Vec<Missing>,
}

pub(crate) fn expand(asked: &Asked<'_>, queries: &mut [Query], told: &mut Expanded) -> Result<(), Tardy> {
    let mut beginnings: BTreeMap<String, Beginning> = BTreeMap::new();
    for prefix in queries.iter().flat_map(|query| &query.prefixes) {
        if beginnings.contains_key(prefix) {
            continue;
        }
        let beginning = common_first(asked, prefix)?;
        if beginning.sight == Sighting::Nowhere {
            told.absent.push(Missing { word: format!("{prefix}*"), nearest: None });
        }
        beginnings.insert(prefix.clone(), beginning);
    }
    for query in &mut *queries {
        let mut begun = query.prefixes.iter().filter_map(|prefix| beginnings.get(prefix));
        let begun = begun.any(|beginning| beginning.sight != Sighting::Nowhere);
        if !settled(asked, query, told)? && !begun {
            query.wanted.clear();
        }
    }
    draw(queries, &beginnings, told);
    told.notes.extend(widened(&beginnings));
    Ok(())
}

fn widened(beginnings: &BTreeMap<String, Beginning>) -> Vec<String> {
    let mut wide = beginnings.iter().filter(|(_, beginning)| beginning.living > MOST_EXPANDED);
    let named = wide.by_ref().take(MOST_WIDE_SAID).map(|(prefix, beginning)| {
        let least = if beginning.unsure > 0 { "at least " } else { "" };
        let prefix = clipped(prefix, MOST_REPEATED);
        let living = beginning.living;
        format!("`{prefix}*` matched {least}{living} words: the {MOST_EXPANDED} most common were searched")
    });
    let mut notes: Vec<String> = named.collect();
    let more = wide.count();
    notes.extend((more > 0).then(|| {
        format!(
            "{more} more beginnings matched more words than are searched: the {MOST_EXPANDED} most common of each were"
        )
    }));
    notes
}

fn draw(queries: &mut [Query], beginnings: &BTreeMap<String, Beginning>, told: &mut Expanded) {
    let mut drawn: BTreeMap<&Common, Vec<usize>> = BTreeMap::new();
    for (phrasing, query) in queries.iter().enumerate() {
        let common = query.prefixes.iter().filter_map(|prefix| beginnings.get(prefix)).flat_map(|begun| &begun.common);
        let fresh: BTreeSet<&Common> = common.filter(|word| !query.wanted.contains(&word.text)).collect();
        for word in fresh {
            drawn.entry(word).or_default().push(phrasing);
        }
    }
    if drawn.len() > MOST_EXPANDED_IN_ALL {
        told.notes.push(format!(
            "the words that begin as asked are too many for one question: its {MOST_EXPANDED_IN_ALL} most common were \
             searched"
        ));
    }
    for (word, phrasings) in drawn.into_iter().take(MOST_EXPANDED_IN_ALL) {
        for phrasing in phrasings {
            let Some(query) = queries.get_mut(phrasing) else { continue };
            query.wanted.push(word.text.clone());
        }
    }
}

fn settled(asked: &Asked<'_>, query: &Query, told: &mut Expanded) -> Result<bool, Tardy> {
    let mut any = false;
    for word in &query.said {
        if told.absent.iter().any(|missing| missing.word == *word) {
            continue;
        }
        if sighted(asked, word)? == Sighting::Nowhere {
            told.absent.push(Missing { word: word.clone(), nearest: nearest(asked, word)? });
        } else {
            any = true;
        }
    }
    if any {
        return Ok(true);
    }
    for term in &query.wanted {
        if sighted(asked, term)? != Sighting::Nowhere {
            return Ok(true);
        }
    }
    Ok(false)
}

fn sighted(asked: &Asked<'_>, word: &str) -> Result<Sighting, Tardy> {
    let mut sight = Sighting::Nowhere;
    for lexicon in lexicons(asked) {
        in_time(asked)?;
        let lives = lexicon.holding(word).and_then(|term| lexicon.lives(term.as_ref()));
        match asked.readable(lexicon.scope, lives)? {
            Some(true) => return Ok(Sighting::Held),
            Some(false) => {}
            None => sight = Sighting::Unsure,
        }
    }
    Ok(sight)
}

#[derive(Default)]
struct Occurring {
    held: u64,
    sure: bool,
}

fn common_first(asked: &Asked<'_>, prefix: &str) -> Result<Beginning, Tardy> {
    let mut found: HashMap<String, Occurring> = HashMap::new();
    let mut sight = Sighting::Nowhere;
    for lexicon in lexicons(asked) {
        in_time(asked)?;
        match asked.readable(lexicon.scope, matched(asked, &lexicon, prefix, &mut found))? {
            Some(true) => {}
            Some(false) => return Err(Tardy),
            None => sight = Sighting::Unsure,
        }
    }
    in_time(asked)?;
    let mut ranked: Vec<(Common, bool)> =
        found.into_iter().map(|(text, matched)| (Common { held: Reverse(matched.held), text }, matched.sure)).collect();
    ranked.sort_unstable();
    let mut ranked = ranked.into_iter();
    let mut common = Vec::new();
    while common.len() <= MOST_EXPANDED
        && let Some((word, sure)) = ranked.next()
    {
        if sure || sighted(asked, &word.text)? != Sighting::Nowhere {
            common.push(word);
        }
    }
    let rest = ranked.len();
    let certain = ranked.filter(|(_, sure)| *sure).count();
    let (living, unsure) = (common.len().saturating_add(certain), rest.saturating_sub(certain));
    if !common.is_empty() {
        sight = Sighting::Held;
    }
    common.truncate(MOST_EXPANDED);
    Ok(Beginning { common, living, unsure, sight })
}

fn matched(
    asked: &Asked<'_>,
    lexicon: &Lexicon<'_>,
    prefix: &str,
    found: &mut HashMap<String, Occurring>,
) -> Result<bool, Failure> {
    let (mut seen, mut late) = (0_usize, false);
    lexicon.part.opened.words.starting(lexicon.io, prefix, &mut |term| {
        let matched = found.entry(term.text.clone()).or_default();
        matched.held = matched.held.saturating_add(u64::from(term.held));
        matched.sure |= term.held > lexicon.part.dead.count();
        seen = seen.saturating_add(1);
        late = seen.is_multiple_of(TERMS_BETWEEN_LOOKS) && asked.late();
        !late
    })?;
    Ok(!late)
}

fn nearest(asked: &Asked<'_>, word: &str) -> Result<Option<String>, Tardy> {
    let mut best: Option<Spelling> = None;
    for lexicon in lexicons(asked) {
        in_time(asked)?;
        let terms = lexicon.part.opened.words.near(lexicon.io, word, NEAR_REACH);
        let Some(terms) = asked.readable(lexicon.scope, terms)? else { continue };
        for term in terms {
            let near =
                Spelling { distance: apart(word, &term.text), held: Reverse(term.held), text: term.text.clone() };
            if near.distance > NEAR || best.as_ref().is_some_and(|best| *best <= near) {
                continue;
            }
            in_time(asked)?;
            if asked.readable(lexicon.scope, lexicon.lives(Some(&term)))? == Some(true) {
                best = Some(near);
            }
        }
    }
    Ok(best.map(|near| near.text))
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Spelling {
    distance: usize,
    held: Reverse<u32>,
    text: String,
}
