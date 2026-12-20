use std::collections::HashMap;

use sift_core::num::thin;
use sift_core::time::Deadline;
use sift_core::wire::Writer;
use sift_store::container::{Imprint, Packer};
use sift_store::failure::Failure;
use sift_store::files::Draft;
use sift_store::spool::Spool;

use crate::column_write::ColumnSections;
use crate::rows::Place;
pub use crate::rows::RANGE;
use crate::sorted::{KEYS, Ordered};
use crate::terms::{BlockHead, TERMS_BLOCK, Term, enter, write_head};

pub const RULES: u64 = 5;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Weighted {
    pub text: String,
    pub impact: u8,
}

pub struct Row {
    pub place: Place,
    pub key: [u8; 16],
    pub terms: Vec<Weighted>,
}

pub fn write_lex(mut writer: LexWriter<'_>, rows: Vec<Row>) -> Result<Imprint, Failure> {
    let mut lists: HashMap<String, Vec<(u32, u8)>> = HashMap::new();
    let mut keys = Vec::with_capacity(rows.len());
    for (number, row) in rows.into_iter().enumerate() {
        writer.row(&row.place, &row.key)?;
        keys.push((row.key, thin(number)));
        for term in row.terms {
            lists.entry(term.text).or_default().push((thin(number), term.impact));
        }
    }
    let mut terms: Vec<(String, Vec<(u32, u8)>)> = lists.into_iter().collect();
    terms.sort_unstable_by(|one, other| one.0.cmp(&other.0));
    for (term, list) in &terms {
        writer.term(term)?;
        for (row, impact) in list {
            writer.posting(*row, *impact)?;
        }
    }
    keys.sort_unstable();
    let mut keyed = writer.keyed()?;
    for (key, row) in keys {
        keyed.entry(&key, row)?;
    }
    keyed.finish()
}

#[derive(Default)]
struct Group {
    range: u32,
    most: u8,
    hits: Vec<u8>,
}

#[derive(Default)]
struct OpenList {
    term: Term,
    open: bool,
    before: u32,
    group: Group,
}

pub struct LexWriter<'a> {
    packer: Packer,
    heads: Spool<'a>,
    terms: Spool<'a>,
    columns: Option<ColumnSections<'a>>,
    deadline: Deadline,
    rows: u32,
    firsts: Writer,
    words: bool,
    listing: OpenList,
    last: String,
    block: Writer,
    head: Option<BlockHead>,
    heading: Writer,
    count: u64,
}

impl<'a> LexWriter<'a> {
    pub fn begin(draft: Box<dyn Draft>, spools: [Spool<'a>; 2], deadline: Deadline) -> Result<Self, Failure> {
        Self::opened(draft, spools, None, deadline)
    }

    pub(crate) fn begin_columns(
        draft: Box<dyn Draft>,
        spools: [Spool<'a>; 2],
        columns: ColumnSections<'a>,
        deadline: Deadline,
    ) -> Result<Self, Failure> {
        Self::opened(draft, spools, Some(columns), deadline)
    }

    fn opened(
        draft: Box<dyn Draft>,
        spools: [Spool<'a>; 2],
        columns: Option<ColumnSections<'a>>,
        deadline: Deadline,
    ) -> Result<Self, Failure> {
        let packer = Packer::begin(draft, "rows")?;
        let [heads, terms] = spools;
        Ok(Self {
            packer,
            heads,
            terms,
            columns,
            deadline,
            rows: 0,
            firsts: Writer::default(),
            words: false,
            listing: OpenList::default(),
            last: String::new(),
            block: Writer::default(),
            head: None,
            heading: Writer::default(),
            count: 0,
        })
    }

    pub fn row(&mut self, place: &Place, key: &[u8; 16]) -> Result<(), Failure> {
        if self.rows.is_multiple_of(RANGE) {
            self.firsts.raw(&place.content.to_le_bytes());
        }
        self.rows = self.rows.saturating_add(1);
        self.packer.write(&place.encoded())?;
        self.packer.write(key)
    }

    pub fn term(&mut self, term: &str) -> Result<(), Failure> {
        self.end()?;
        if !std::mem::replace(&mut self.words, true) {
            self.packer.section("hits")?;
        }
        let (heads, hits) = (self.heads.written(), self.packer.written());
        self.listing = OpenList {
            term: Term { text: term.to_owned(), held: 0, heads: heads..heads, hits: hits..hits },
            open: true,
            ..OpenList::default()
        };
        Ok(())
    }

    pub fn posting(&mut self, row: u32, impact: u8) -> Result<(), Failure> {
        let range = row / RANGE;
        if range != self.listing.group.range {
            self.group()?;
            self.listing.group.range = range;
        }
        let group = &mut self.listing.group;
        group.most = group.most.max(impact);
        group.hits.extend([u8::try_from(row % RANGE).unwrap_or(u8::MAX), impact]);
        self.listing.term.held = self.listing.term.held.saturating_add(1);
        Ok(())
    }

    fn group(&mut self) -> Result<(), Failure> {
        let group = std::mem::take(&mut self.listing.group);
        let Some(last) = (group.hits.len() / 2).checked_sub(1) else { return Ok(()) };
        let mut head = Writer::default();
        head.number(u64::from(group.range.saturating_sub(self.listing.before)));
        head.byte(u8::try_from(last).unwrap_or(u8::MAX));
        head.byte(group.most);
        self.listing.before = group.range;
        self.heads.append(&head.finish())?;
        self.packer.write(&group.hits)
    }

    fn end(&mut self) -> Result<(), Failure> {
        self.group()?;
        let listing = std::mem::take(&mut self.listing);
        if !listing.open || listing.term.held == 0 {
            return Ok(());
        }
        let mut term = listing.term;
        (term.heads.end, term.hits.end) = (self.heads.written(), self.packer.written());
        if self.head.is_none() {
            let start = self.terms.written();
            self.head = Some(BlockHead {
                first: term.text.as_str().into(),
                start,
                heads: term.heads.start,
                hits: term.hits.start,
            });
            self.last.clear();
        }
        enter(&mut self.block, &self.last, &term);
        self.last = term.text;
        self.count = self.count.saturating_add(1);
        if self.block.written() >= TERMS_BLOCK { self.close() } else { Ok(()) }
    }

    fn close(&mut self) -> Result<(), Failure> {
        let Some(head) = self.head.take() else { return Ok(()) };
        write_head(&mut self.heading, &head);
        self.terms.append(&std::mem::take(&mut self.block).finish())
    }

    pub fn keyed(mut self) -> Result<Ordered, Failure> {
        self.end()?;
        self.close()?;
        if !self.words {
            self.packer.section("hits")?;
        }
        self.packer.section("heads")?;
        self.heads.pour(&mut self.packer, self.deadline)?;
        self.packer.section("terms")?;
        self.terms.pour(&mut self.packer, self.deadline)?;
        if let Some(columns) = self.columns.take() {
            self.packer.section("column-values")?;
            columns.values.pour(&mut self.packer, self.deadline)?;
            self.packer.section("column-heads")?;
            columns.heads.pour(&mut self.packer, self.deadline)?;
            self.packer.section("columns")?;
            self.packer.write(&columns.directory)?;
        }
        for (tag, bytes) in [("term-heads", self.heading.finish()), ("row-heads", self.firsts.finish())] {
            self.packer.section(tag)?;
            self.packer.write(&bytes)?;
        }
        let mut counts = Writer::default();
        counts.number(u64::from(self.rows));
        counts.number(self.count);
        Ordered::begin(self.packer, KEYS, self.rows, counts.finish())
    }
}
