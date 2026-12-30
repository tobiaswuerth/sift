use std::collections::HashMap;

use sift_core::num::thin;
use sift_core::place::Place;
use sift_core::rows::RowSet;
use sift_core::time::Deadline;
use sift_core::wire::{Reader, Writer};
use sift_store::container::{Grain, Imprint, Packer};
use sift_store::failure::Failure;
use sift_store::files::Draft;
use sift_store::spool::Spool;

use crate::column_write::ColumnSections;
use crate::packed_places::{POSTING_BYTES, PackedPlaces, PlaceSections, pack};
pub use crate::rows::RANGE;
use crate::rows::{MARKED_ROWS, PLACE_LIST, PLACE_ROWS, Span, Touched, encode_places};
use crate::sorted::{KEYS, Ordered};
use crate::terms::{BlockHead, TERMS_BLOCK, Term, enter, write_head};
use crate::wording::{Rated, Wording};

pub const RULES: u64 = 12;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Marking {
    Plain,
    Marked,
}

impl From<bool> for Marking {
    fn from(marked: bool) -> Self {
        if marked { Self::Marked } else { Self::Plain }
    }
}

pub struct Row {
    pub span: Span,
    pub touched: Touched,
    pub key: [u8; 16],
    pub terms: Wording,
    pub marked: bool,
}

struct PostedRow {
    row: u32,
    impact: u8,
}

#[derive(Default)]
struct PostedTerm {
    posted: Vec<PostedRow>,
    packed: Writer,
}

impl PostedTerm {
    fn post(&mut self, row: u32, term: Rated<'_>) {
        self.posted.push(PostedRow { row, impact: term.impact });
        pack(&mut self.packed, term.places);
    }
}

pub fn write_lex(mut writer: LexWriter<'_>, rows: Vec<Row>) -> Result<Imprint, Failure> {
    let mut lists: HashMap<String, PostedTerm> = HashMap::new();
    let mut keys = Vec::with_capacity(rows.len());
    for (number, row) in rows.into_iter().enumerate() {
        writer.row(&row.span, &row.touched, &row.key, Marking::from(row.marked))?;
        keys.push((row.key, thin(number)));
        for term in row.terms.rated() {
            if let Some(list) = lists.get_mut(term.text) {
                list.post(thin(number), term);
            } else {
                lists.entry(term.text.to_owned()).or_default().post(thin(number), term);
            }
        }
    }
    let mut terms: Vec<(String, PostedTerm)> = lists.into_iter().collect();
    terms.sort_unstable_by(|one, other| one.0.cmp(&other.0));
    for (term, PostedTerm { posted, packed }) in terms {
        writer.term(&term)?;
        let packed = packed.finish();
        let mut places = Reader::new(&packed);
        for PostedRow { row, impact } in posted {
            writer.posting(row, impact, PackedPlaces::taken(&mut places).unwrap_or_default())?;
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
    places: Vec<u8>,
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
    place_rows: Spool<'a>,
    word_places: PlaceSections<'a>,
    marked: Vec<u32>,
    places: HashMap<Place, u32>,
    listed: Vec<Place>,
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
}

impl<'a> LexWriter<'a> {
    pub fn begin(draft: Box<dyn Draft>, spools: [Spool<'a>; 5], deadline: Deadline) -> Result<Self, Failure> {
        Self::opened(draft, spools, None, deadline)
    }

    pub(crate) fn begin_columns(
        draft: Box<dyn Draft>,
        spools: [Spool<'a>; 5],
        columns: ColumnSections<'a>,
        deadline: Deadline,
    ) -> Result<Self, Failure> {
        Self::opened(draft, spools, Some(columns), deadline)
    }

    fn opened(
        draft: Box<dyn Draft>,
        spools: [Spool<'a>; 5],
        columns: Option<ColumnSections<'a>>,
        deadline: Deadline,
    ) -> Result<Self, Failure> {
        let packer = Packer::begin_in(draft, "rows", Grain::Fine)?;
        let [heads, terms, place_rows, places, place_heads] = spools;
        Ok(Self {
            packer,
            heads,
            terms,
            place_rows,
            word_places: PlaceSections { places, heads: place_heads },
            marked: Vec::new(),
            places: HashMap::new(),
            listed: Vec::new(),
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
        })
    }

    pub fn row(&mut self, span: &Span, touched: &Touched, key: &[u8; 16], marking: Marking) -> Result<(), Failure> {
        let number = self.rows;
        if number.is_multiple_of(RANGE) {
            self.firsts.raw(&span.content.to_le_bytes());
        }
        self.rows = number.saturating_add(1);
        if marking == Marking::Marked {
            self.marked.push(number);
        }
        self.packer.write(&span.encoded())?;
        let first = place_id(&mut self.listed, &mut self.places, touched.first.as_ref());
        let last = place_id(&mut self.listed, &mut self.places, touched.last.as_ref());
        let mut bytes = [0_u8; 8];
        let pair = [first, last];
        for (slot, part) in bytes.as_chunks_mut::<4>().0.iter_mut().zip(pair) {
            *slot = part.to_le_bytes();
        }
        self.place_rows.append(&bytes)?;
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

    pub fn posting(&mut self, row: u32, impact: u8, places: PackedPlaces<'_>) -> Result<(), Failure> {
        let range = row / RANGE;
        if range != self.listing.group.range {
            self.group()?;
            self.listing.group.range = range;
        }
        let group = &mut self.listing.group;
        group.most = group.most.max(impact);
        group.hits.extend([u8::try_from(row % RANGE).unwrap_or(u8::MAX), impact]);
        group.places.extend_from_slice(places.bytes());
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
        self.word_places.range(self.packer.written() / POSTING_BYTES, &group.places)?;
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
        let entries = self.packer.written() / POSTING_BYTES;
        self.packer.section_in("heads", Grain::Fine)?;
        self.heads.pour(&mut self.packer, self.deadline)?;
        self.packer.section_in("terms", Grain::Fine)?;
        self.terms.pour(&mut self.packer, self.deadline)?;
        self.word_places.pour(entries, &mut self.packer, self.deadline)?;
        if let Some(columns) = self.columns.take() {
            self.packer.section("column-values")?;
            columns.values.pour(&mut self.packer, self.deadline)?;
            self.packer.section("column-heads")?;
            columns.heads.pour(&mut self.packer, self.deadline)?;
            self.packer.section("columns")?;
            self.packer.write(&columns.directory)?;
        } else {
            let mut directory = Writer::default();
            directory.number(0);
            self.packer.section("columns")?;
            self.packer.write(&directory.finish())?;
        }
        for (tag, bytes) in [("term-heads", self.heading.finish()), ("row-heads", self.firsts.finish())] {
            self.packer.section(tag)?;
            self.packer.write(&bytes)?;
        }
        if !self.listed.is_empty() {
            self.packer.section(PLACE_LIST)?;
            self.packer.write(&encode_places(&self.listed))?;
            self.packer.section_in(PLACE_ROWS, Grain::Fine)?;
            self.place_rows.pour(&mut self.packer, self.deadline)?;
        }
        if !self.marked.is_empty() {
            let mut rows = RowSet::empty(self.rows);
            self.marked.iter().for_each(|row| rows.insert(*row));
            self.packer.section(MARKED_ROWS)?;
            self.packer.write(&rows.encode())?;
        }
        let mut counts = Writer::default();
        counts.number(u64::from(self.rows));
        Ordered::begin(self.packer, KEYS, self.rows, counts.finish())
    }
}

fn place_id(listed: &mut Vec<Place>, index: &mut HashMap<Place, u32>, place: Option<&Place>) -> u32 {
    let Some(place) = place else { return 0 };
    if let Some(number) = index.get(place) {
        return *number;
    }
    let number = thin(listed.len().saturating_add(1));
    listed.push(place.clone());
    index.insert(place.clone(), number);
    number
}
