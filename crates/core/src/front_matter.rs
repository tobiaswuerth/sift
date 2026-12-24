use std::collections::BTreeMap;
use std::sync::Arc;

use saphyr_parser::{Event, Parser, ScalarStyle, ScanError};

use crate::fields::{HeldFields, MOST_FIELD_NAME, MOST_VALUE};
pub use crate::matter::Unreadable;
use crate::matter::{MOST_MATTER_DEPTH, MatterBudget};
use crate::num::thin;
use crate::words::clipped;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FrontMatter {
    pub fields: HeldFields,
    pub lines: u32,
}

pub fn read(text: &str) -> Result<FrontMatter, Unreadable> {
    let Some(body) = fenced(text) else {
        return Ok(FrontMatter::default());
    };
    let reader = parsed(&body)?;
    let lines = if reader.mapped { thin(body.lines().count()).saturating_add(FENCES) } else { 0 };
    Ok(FrontMatter { fields: reader.fields, lines })
}

fn fenced(text: &str) -> Option<String> {
    let mut lines = text.strip_prefix('\u{feff}').unwrap_or(text).lines();
    if lines.next().map(str::trim_end) != Some("---") {
        return None;
    }
    let mut body = String::new();
    for line in lines {
        if matches!(line.trim_end(), "---" | "...") {
            return Some(body);
        }
        body.push_str(line);
        body.push('\n');
    }
    None
}

const FENCES: u32 = 2;
const LONGEST_LETTER: usize = 4;
const MOST_KEY: usize = MOST_FIELD_NAME + LONGEST_LETTER;
const MOST_KEPT_VALUE: usize = MOST_VALUE + LONGEST_LETTER;
const NULL_FORMS: [&str; 4] = ["~", "null", "Null", "NULL"];

fn key_named(text: &str) -> String {
    clipped(text.trim(), MOST_KEY)
}

fn dotted(prefix: &str, key: &str) -> String {
    if prefix.is_empty() { key.to_owned() } else { format!("{prefix}.{key}") }
}

fn sequence_children(name: &str, items: &[Arc<MatterNode>]) -> Vec<MatterPending> {
    items.iter().rev().map(|child| MatterPending { node: Arc::clone(child), name: name.to_owned() }).collect()
}

fn mapping_children(name: &str, pairs: &[MatterPair]) -> Vec<MatterPending> {
    pairs
        .iter()
        .rev()
        .filter(|pair| !pair.key.is_empty())
        .map(|pair| MatterPending { node: Arc::clone(&pair.value), name: dotted(name, &pair.key) })
        .collect()
}

fn syntax(error: &ScanError) -> Unreadable {
    Unreadable::Syntax(format!("{error}"))
}

struct MatterScalar {
    key: String,
    value: String,
}

impl MatterScalar {
    fn of(text: &str) -> Self {
        let key = key_named(text);
        let value = if key.is_empty() { String::new() } else { clipped(text, MOST_KEPT_VALUE) };
        Self { key, value }
    }
}

enum MatterNode {
    Scalar(MatterScalar),
    Sequence(Vec<Arc<Self>>),
    Mapping(Vec<MatterPair>),
}

struct MatterPair {
    key: String,
    value: Arc<MatterNode>,
}

struct MatterPending {
    node: Arc<MatterNode>,
    name: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum MatterShape {
    Mapping,
    Sequence,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum MatterMode {
    Live,
    Dead,
    Key,
}

impl MatterMode {
    const fn live(self) -> bool {
        matches!(self, Self::Live)
    }

    const fn key(self) -> bool {
        matches!(self, Self::Key)
    }
}

struct MatterHeld {
    path: String,
    mode: MatterMode,
    attach: Option<String>,
    store: bool,
    anchor: usize,
}

struct MatterMapping {
    held: MatterHeld,
    children: Vec<MatterPair>,
}

struct MatterSequence {
    held: MatterHeld,
    children: Vec<Arc<MatterNode>>,
}

enum MatterFrame {
    Mapping(MatterMapping),
    Sequence(MatterSequence),
}

impl MatterFrame {
    const fn held(&self) -> &MatterHeld {
        match self {
            Self::Mapping(mapping) => &mapping.held,
            Self::Sequence(sequence) => &sequence.held,
        }
    }
}

struct MatterSpot {
    name: String,
    live: bool,
    attach: Option<String>,
    store: bool,
}

fn named(fields: &mut HeldFields, spot: MatterSpot) -> MatterSpot {
    if spot.name.len() <= MOST_FIELD_NAME {
        return spot;
    }
    fields.leave_out(&spot.name);
    MatterSpot { name: String::new(), live: false, ..spot }
}

struct MatterFinished {
    held: MatterHeld,
    node: MatterNode,
}

#[derive(Default)]
struct MatterReader {
    fields: HeldFields,
    mapped: bool,
    anchors: BTreeMap<usize, Arc<MatterNode>>,
    frames: Vec<MatterFrame>,
    pending: Option<String>,
    budget: MatterBudget,
}

fn parsed(body: &str) -> Result<MatterReader, Unreadable> {
    let mut reader = MatterReader::default();
    for drawn in Parser::new_from_str(body) {
        let (event, _) = drawn.map_err(|error| syntax(&error))?;
        reader.event(event)?;
    }
    Ok(reader)
}

impl MatterReader {
    fn event(&mut self, event: Event<'_>) -> Result<(), Unreadable> {
        match event {
            Event::MappingStart(anchor, _) => self.begin(anchor, MatterShape::Mapping),
            Event::SequenceStart(anchor, _) => self.begin(anchor, MatterShape::Sequence),
            Event::MappingEnd | Event::SequenceEnd => self.end(),
            Event::Scalar(text, style, anchor, tag) => {
                let plain = style == ScalarStyle::Plain && tag.is_none();
                let nothing = plain && NULL_FORMS.contains(&text.as_ref()) && !self.begins_key();
                self.scalar(if nothing { "" } else { text.as_ref() }, anchor)
            }
            Event::Alias(anchor) => self.alias(anchor),
            Event::Nothing | Event::StreamStart | Event::StreamEnd | Event::DocumentStart(_) | Event::DocumentEnd => {
                Ok(())
            }
        }
    }

    fn begins_key(&self) -> bool {
        matches!(self.frames.last(), Some(MatterFrame::Mapping(_))) && self.pending.is_none()
    }

    fn begin(&mut self, anchor: usize, shape: MatterShape) -> Result<(), Unreadable> {
        if self.frames.len() >= MOST_MATTER_DEPTH {
            return Err(Unreadable::Deep);
        }
        self.mapped = self.mapped || (self.frames.is_empty() && shape == MatterShape::Mapping);
        let as_key = self.begins_key();
        let spot = if as_key {
            MatterSpot { name: String::new(), live: false, attach: None, store: false }
        } else {
            let taken = self.take();
            named(&mut self.fields, taken)
        };
        let parent_store = self.frames.last().is_some_and(|frame| frame.held().store);
        let store = anchor != 0 || (!as_key && parent_store);
        let mode = if as_key {
            MatterMode::Key
        } else if spot.live {
            MatterMode::Live
        } else {
            MatterMode::Dead
        };
        let held = MatterHeld { path: spot.name, mode, attach: spot.attach, store, anchor };
        let frame = match shape {
            MatterShape::Mapping => MatterFrame::Mapping(MatterMapping { held, children: Vec::new() }),
            MatterShape::Sequence => MatterFrame::Sequence(MatterSequence { held, children: Vec::new() }),
        };
        self.frames.push(frame);
        Ok(())
    }

    fn take(&mut self) -> MatterSpot {
        let key = self.pending.take();
        let Some(frame) = self.frames.last() else {
            return MatterSpot { name: String::new(), live: self.mapped, attach: None, store: false };
        };
        match frame {
            MatterFrame::Mapping(mapping) => {
                let key = key.unwrap_or_default();
                let live = mapping.held.mode.live() && !key.is_empty();
                let name = if live { dotted(&mapping.held.path, &key) } else { String::new() };
                MatterSpot { name, live, attach: Some(key), store: mapping.held.store }
            }
            MatterFrame::Sequence(sequence) => MatterSpot {
                name: sequence.held.path.clone(),
                live: sequence.held.mode.live(),
                attach: None,
                store: sequence.held.store,
            },
        }
    }

    fn scalar(&mut self, text: &str, anchor: usize) -> Result<(), Unreadable> {
        if self.begins_key() {
            if anchor != 0 {
                self.budget.record()?;
                self.anchors.insert(anchor, Arc::new(MatterNode::Scalar(MatterScalar::of(text))));
            }
            self.pending = Some(key_named(text));
            return Ok(());
        }
        let spot = self.take();
        if spot.live && !text.trim().is_empty() {
            self.fields.hold(&spot.name, text);
        }
        if spot.store || anchor != 0 {
            self.budget.record()?;
            let node = Arc::new(MatterNode::Scalar(MatterScalar::of(text)));
            if anchor != 0 {
                self.anchors.insert(anchor, Arc::clone(&node));
            }
            if spot.store {
                self.attach(spot.attach, node);
            }
        }
        Ok(())
    }

    fn attach(&mut self, attach: Option<String>, node: Arc<MatterNode>) {
        match self.frames.last_mut() {
            Some(MatterFrame::Mapping(mapping)) => {
                mapping.children.push(MatterPair { key: attach.unwrap_or_default(), value: node });
            }
            Some(MatterFrame::Sequence(sequence)) => sequence.children.push(node),
            None => {}
        }
    }

    fn end(&mut self) -> Result<(), Unreadable> {
        let Some(frame) = self.frames.pop() else { return Ok(()) };
        let finished = match frame {
            MatterFrame::Mapping(inner) => {
                MatterFinished { held: inner.held, node: MatterNode::Mapping(inner.children) }
            }
            MatterFrame::Sequence(inner) => {
                MatterFinished { held: inner.held, node: MatterNode::Sequence(inner.children) }
            }
        };
        let key = finished.held.mode.key();
        if key {
            self.pending = Some(String::new());
        }
        if !finished.held.store {
            return Ok(());
        }
        self.budget.record()?;
        let node = Arc::new(finished.node);
        if finished.held.anchor != 0 {
            self.anchors.insert(finished.held.anchor, Arc::clone(&node));
        }
        if !key {
            self.attach(finished.held.attach, node);
        }
        Ok(())
    }

    fn alias(&mut self, anchor: usize) -> Result<(), Unreadable> {
        let Some(node) = self.anchors.get(&anchor).map(Arc::clone) else {
            return Err(Unreadable::Anchors);
        };
        self.budget.spend(1)?;
        if self.begins_key() {
            let key = match &*node {
                MatterNode::Scalar(scalar) => scalar.key.clone(),
                MatterNode::Sequence(_) | MatterNode::Mapping(_) => String::new(),
            };
            self.budget.copy(key.len())?;
            self.pending = Some(key);
            return Ok(());
        }
        let spot = self.take();
        if spot.store {
            self.attach(spot.attach, Arc::clone(&node));
        }
        if spot.live {
            self.expand(&node, &spot.name)?;
        }
        Ok(())
    }

    fn expand(&mut self, node: &Arc<MatterNode>, name: &str) -> Result<(), Unreadable> {
        let mut pending = vec![MatterPending { node: Arc::clone(node), name: name.to_owned() }];
        while let Some(item) = pending.pop() {
            self.budget.copy(item.name.len())?;
            if item.name.len() > MOST_FIELD_NAME {
                self.fields.leave_out(&item.name);
                continue;
            }
            match &*item.node {
                MatterNode::Scalar(scalar) if scalar.value.is_empty() => {}
                MatterNode::Scalar(scalar) => self.fields.hold(&item.name, &scalar.value),
                MatterNode::Sequence(items) => {
                    self.budget.spend(items.len())?;
                    pending.extend(sequence_children(&item.name, items));
                }
                MatterNode::Mapping(pairs) => {
                    self.budget.spend(pairs.len())?;
                    pending.extend(mapping_children(&item.name, pairs));
                }
            }
        }
        Ok(())
    }
}
