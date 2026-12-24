use std::array;
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;

use sift_core::num::{at, thin};

use crate::counting::{CountedLevel, LIST_LEVELS, LevelRule, ListCount, MOST_LEVEL_TEXT, MOST_LISTS};
use crate::fault::ConvertFault;
use crate::numbers::{NumberForm, NumberStyle, whole};
use crate::office::package::{OfficeFile, Relations};
use crate::office::xml::{Events, Namespace, Tag};

const NUMBERING_PART: &str = "numbering";

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct ListPlace {
    pub(super) list: u32,
    pub(super) level: u32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ListStory {
    Body,
    Aside,
}

#[derive(Default)]
struct LevelChange {
    start: Option<u32>,
    rule: Option<LevelRule>,
}

#[derive(Default)]
struct ListScheme {
    rules: BTreeMap<u32, LevelRule>,
    defines: Option<String>,
    follows: Option<String>,
}

#[derive(Default)]
struct NumberedList {
    scheme: u32,
    changes: BTreeMap<u32, LevelChange>,
}

#[derive(Default)]
struct ListCounts {
    numbers: BTreeMap<u32, ListCount>,
    begun: BTreeSet<ListPlace>,
}

#[derive(Default)]
pub(super) struct Numbering {
    schemes: BTreeMap<u32, ListScheme>,
    lists: BTreeMap<u32, NumberedList>,
    defined: BTreeMap<String, u32>,
    body: RefCell<ListCounts>,
    aside: RefCell<ListCounts>,
}

impl Numbering {
    pub(super) fn read(package: &mut OfficeFile<'_>, relations: &Relations) -> Result<Self, ConvertFault> {
        let mut numbering = Self::default();
        let Some(path) = relations.first(NUMBERING_PART)? else { return Ok(numbering) };
        let Some(mut events) = package.find(path)? else { return Ok(numbering) };
        events.root()?;
        while let Some(child) = events.child()? {
            if numbering.schemes.len().max(numbering.lists.len()) >= MOST_LISTS {
                return Err(ConvertFault::Refused("the file defines more lists than the converter reads".to_owned()));
            }
            if child.is(Namespace::Word, "abstractNum") {
                let scheme = read_scheme(&mut events)?;
                numbering.add(figure(&child, "abstractNumId"), scheme);
            } else if child.is(Namespace::Word, "num") {
                let list = read_list(&mut events)?;
                figure(&child, "numId").map(|id| numbering.lists.insert(id, list));
            } else {
                events.skip()?;
            }
        }
        Ok(numbering)
    }

    pub(super) fn label(&self, place: ListPlace, story: ListStory) -> Option<String> {
        let list = self.lists.get(&place.list)?;
        let scheme = self.scheme(list)?;
        let mut counts = if story == ListStory::Body { &self.body } else { &self.aside }.borrow_mut();
        let started = list.changes.get(&place.level).and_then(|change| change.start);
        let anew = started.filter(|_| counts.begun.insert(place));
        let levels = array::from_fn(|level| counted(list, scheme, thin(level)));
        counts.numbers.entry(list.scheme).or_default().next(&levels, place.level, anew)
    }

    fn add(&mut self, id: Option<u32>, mut scheme: ListScheme) {
        let Some(id) = id else { return };
        if let Some(style) = scheme.defines.take() {
            self.defined.entry(style).or_insert(id);
        }
        self.schemes.insert(id, scheme);
    }

    fn scheme(&self, list: &NumberedList) -> Option<&ListScheme> {
        let scheme = self.schemes.get(&list.scheme)?;
        let Some(style) = &scheme.follows else { return Some(scheme) };
        self.schemes.get(self.defined.get(style)?)
    }
}

fn counted<'r>(list: &'r NumberedList, scheme: &'r ListScheme, level: u32) -> Option<CountedLevel<'r>> {
    let change = list.changes.get(&level);
    let rule = change.and_then(|change| change.rule.as_ref()).or_else(|| scheme.rules.get(&level))?;
    Some(CountedLevel { rule, start: change.and_then(|change| change.start).unwrap_or(rule.start) })
}

fn read_scheme<R: Read>(events: &mut Events<R>) -> Result<ListScheme, ConvertFault> {
    let mut scheme = ListScheme::default();
    while let Some(child) = events.child()? {
        let named = child.attribute(Namespace::Word, "val").map(str::to_owned);
        if child.is(Namespace::Word, "lvl") {
            let rule = read_rule(events)?;
            leveled(&child).map(|level| scheme.rules.insert(level, rule));
            continue;
        }
        if child.is(Namespace::Word, "styleLink") {
            scheme.defines = named;
        } else if child.is(Namespace::Word, "numStyleLink") {
            scheme.follows = named;
        }
        events.skip()?;
    }
    Ok(scheme)
}

fn read_list<R: Read>(events: &mut Events<R>) -> Result<NumberedList, ConvertFault> {
    let mut list = NumberedList::default();
    while let Some(child) = events.child()? {
        if child.is(Namespace::Word, "lvlOverride") {
            let change = read_change(events)?;
            leveled(&child).map(|level| list.changes.insert(level, change));
            continue;
        }
        if child.is(Namespace::Word, "abstractNumId") {
            list.scheme = figure(&child, "val").unwrap_or(list.scheme);
        }
        events.skip()?;
    }
    Ok(list)
}

fn read_change<R: Read>(events: &mut Events<R>) -> Result<LevelChange, ConvertFault> {
    let mut change = LevelChange::default();
    while let Some(child) = events.child()? {
        if child.is(Namespace::Word, "lvl") {
            change.rule = Some(read_rule(events)?);
            continue;
        }
        if child.is(Namespace::Word, "startOverride") {
            change.start = figure(&child, "val");
        }
        events.skip()?;
    }
    Ok(change)
}

fn read_rule<R: Read>(events: &mut Events<R>) -> Result<LevelRule, ConvertFault> {
    let mut rule =
        LevelRule { start: 0, style: Some(NumberStyle::FIGURES), text: String::new(), legal: false, restart: None };
    while let Some(child) = events.child()? {
        let value = child.attribute(Namespace::Word, "val").unwrap_or_default();
        match child.name() {
            "start" => rule.start = figure(&child, "val").unwrap_or(0),
            "numFmt" => rule.style = styled(value),
            "lvlText" if value.len() <= MOST_LEVEL_TEXT => value.clone_into(&mut rule.text),
            "isLgl" => rule.legal = child.on(Namespace::Word, "val"),
            "lvlRestart" => rule.restart = figure(&child, "val"),
            _ => {}
        }
        events.skip()?;
    }
    Ok(rule)
}

fn leveled(element: &Tag) -> Option<u32> {
    figure(element, "ilvl").filter(|level| at(*level) < LIST_LEVELS)
}

fn styled(form: &str) -> Option<NumberStyle> {
    Some(match form {
        "bullet" => return None,
        "none" => NumberStyle::small(NumberForm::Silent),
        "decimalZero" => NumberStyle::small(NumberForm::Padded),
        "lowerLetter" => NumberStyle::small(NumberForm::RepeatedLetters),
        "upperLetter" => NumberStyle::capital(NumberForm::RepeatedLetters),
        "lowerRoman" => NumberStyle::small(NumberForm::Roman),
        "upperRoman" => NumberStyle::capital(NumberForm::Roman),
        _ => NumberStyle::FIGURES,
    })
}

pub(super) fn figure(element: &Tag, name: &str) -> Option<u32> {
    whole(element.attribute(Namespace::Word, name)?)
}
