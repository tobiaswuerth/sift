use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;

use saphyr_parser::{Event, Parser, ScanError};

use crate::fields::{FieldValue, MOST_FIELDS, hold_field};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unreadable {
    Syntax(String),
    Anchors,
}

impl fmt::Display for Unreadable {
    fn fmt(&self, shown: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Syntax(cause) => write!(shown, "its front matter is not YAML: {cause}"),
            Self::Anchors => shown.write_str("its front matter expands anchors beyond the limit"),
        }
    }
}

impl std::error::Error for Unreadable {}

#[must_use]
pub fn front(text: &str) -> Vec<FieldValue> {
    read(text).unwrap_or_default()
}

pub fn read(text: &str) -> Result<Vec<FieldValue>, Unreadable> {
    let Some(body) = fenced(text) else {
        return Ok(Vec::new());
    };
    parsed(&body)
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

const MOST_ANCHOR_NODES: usize = 4096;

fn dotted(prefix: &str, key: &str) -> String {
    let key = key.trim();
    if prefix.is_empty() { key.to_owned() } else { format!("{prefix}.{key}") }
}

fn sequence_children(name: &str, items: &[Arc<MatterNode>]) -> Vec<MatterPending> {
    items.iter().rev().map(|child| MatterPending { node: Arc::clone(child), name: name.to_owned() }).collect()
}

fn mapping_children(name: &str, pairs: &[MatterPair]) -> Vec<MatterPending> {
    pairs
        .iter()
        .rev()
        .filter(|pair| !pair.key.trim().is_empty())
        .map(|pair| MatterPending { node: Arc::clone(&pair.value), name: dotted(name, &pair.key) })
        .collect()
}

fn syntax(error: &ScanError) -> Unreadable {
    Unreadable::Syntax(format!("{error}"))
}

enum MatterNode {
    Scalar(String),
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

struct MatterFinished {
    held: MatterHeld,
    node: MatterNode,
}

#[derive(Default)]
struct MatterReader {
    fields: Vec<FieldValue>,
    anchors: BTreeMap<usize, Arc<MatterNode>>,
    frames: Vec<MatterFrame>,
    pending: Option<String>,
    steps: usize,
}

fn parsed(body: &str) -> Result<Vec<FieldValue>, Unreadable> {
    let mut reader = MatterReader::default();
    for drawn in Parser::new_from_str(body) {
        let (event, _) = drawn.map_err(|error| syntax(&error))?;
        reader.event(event)?;
    }
    Ok(reader.fields)
}

impl MatterReader {
    fn event(&mut self, event: Event<'_>) -> Result<(), Unreadable> {
        if self.fields.len() >= MOST_FIELDS {
            return Ok(());
        }
        match event {
            Event::MappingStart(anchor, _) => {
                self.begin(anchor, MatterShape::Mapping);
                Ok(())
            }
            Event::SequenceStart(anchor, _) => {
                self.begin(anchor, MatterShape::Sequence);
                Ok(())
            }
            Event::MappingEnd | Event::SequenceEnd => self.end(),
            Event::Scalar(text, _, anchor, _) => self.scalar(text.as_ref(), anchor),
            Event::Alias(anchor) => self.alias(anchor),
            Event::Nothing | Event::StreamStart | Event::StreamEnd | Event::DocumentStart(_) | Event::DocumentEnd => {
                Ok(())
            }
        }
    }

    fn begins_key(&self) -> bool {
        matches!(self.frames.last(), Some(MatterFrame::Mapping(_))) && self.pending.is_none()
    }

    fn begin(&mut self, anchor: usize, shape: MatterShape) {
        let as_key = self.begins_key();
        let spot = if as_key {
            MatterSpot { name: String::new(), live: false, attach: None, store: false }
        } else {
            self.take()
        };
        let parent_store = self.frames.last().is_some_and(|frame| frame.held().store);
        let store = !as_key && spot.live && (parent_store || anchor != 0);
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
    }

    fn take(&mut self) -> MatterSpot {
        let key = self.pending.take();
        let Some(frame) = self.frames.last() else {
            return MatterSpot { name: String::new(), live: true, attach: None, store: false };
        };
        match frame {
            MatterFrame::Mapping(mapping) => {
                let key = key.unwrap_or_default();
                let live = mapping.held.mode.live() && !key.trim().is_empty();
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
                self.spend()?;
                self.anchors.insert(anchor, Arc::new(MatterNode::Scalar(text.to_owned())));
            }
            self.pending = Some(text.to_owned());
            return Ok(());
        }
        let spot = self.take();
        if spot.live {
            hold_field(&mut self.fields, &spot.name, text);
        }
        if spot.store || anchor != 0 {
            self.spend()?;
            let node = Arc::new(MatterNode::Scalar(text.to_owned()));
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
        let Some(frame) = self.frames.last_mut() else {
            return;
        };
        match frame {
            MatterFrame::Mapping(mapping) if mapping.held.store => {
                let key = attach.unwrap_or_default();
                mapping.children.push(MatterPair { key, value: node });
            }
            MatterFrame::Sequence(sequence) if sequence.held.store => {
                sequence.children.push(node);
            }
            MatterFrame::Mapping(_) | MatterFrame::Sequence(_) => {}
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
        if finished.held.mode.key() {
            self.pending = Some(String::new());
            return Ok(());
        }
        if !finished.held.store {
            return Ok(());
        }
        self.spend()?;
        let node = Arc::new(finished.node);
        if finished.held.anchor != 0 {
            self.anchors.insert(finished.held.anchor, Arc::clone(&node));
        }
        self.attach(finished.held.attach, node);
        Ok(())
    }

    fn alias(&mut self, anchor: usize) -> Result<(), Unreadable> {
        let Some(node) = self.anchors.get(&anchor).map(Arc::clone) else {
            return Err(Unreadable::Anchors);
        };
        if self.begins_key() {
            let key = match &*node {
                MatterNode::Scalar(text) => text.clone(),
                MatterNode::Sequence(_) | MatterNode::Mapping(_) => String::new(),
            };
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
            if self.fields.len() >= MOST_FIELDS {
                return Ok(());
            }
            self.spend()?;
            match &*item.node {
                MatterNode::Scalar(text) => hold_field(&mut self.fields, &item.name, text),
                MatterNode::Sequence(items) => pending.extend(sequence_children(&item.name, items)),
                MatterNode::Mapping(pairs) => pending.extend(mapping_children(&item.name, pairs)),
            }
        }
        Ok(())
    }

    fn spend(&mut self) -> Result<(), Unreadable> {
        self.steps = self.steps.checked_add(1).ok_or(Unreadable::Anchors)?;
        if self.steps > MOST_ANCHOR_NODES {
            return Err(Unreadable::Anchors);
        }
        Ok(())
    }
}
