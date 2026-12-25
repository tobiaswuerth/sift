use sift_model::tokens::Tokens;
use sift_model::unfit::Unfit;

const OPENING_WORDS: &str = "<|begin_of_sentence|>User: <|IMAGE_START|>";
const PICTURE_END: &str = "<|IMAGE_END|>";
const ANSWER_OPENING: &str = "\nAssistant:\n";
const PICTURE_TOKEN: &str = "<|IMAGE_PLACEHOLDER|>";
const END_TOKEN: &str = "</s>";
pub const PLACE_NUMBERS: usize = 3;
pub const MOST_ROWS_WRITING: usize = 256;
pub const MOST_WORDS_A_ROW: usize = 16_384;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadingAsk {
    Text,
    Table,
    Formula,
    Chart,
}

impl ReadingAsk {
    const fn words(self) -> &'static str {
        match self {
            Self::Text => "OCR:",
            Self::Table => "Table Recognition:",
            Self::Formula => "Formula Recognition:",
            Self::Chart => "Chart Recognition:",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReaderPrompt {
    opening: Vec<i64>,
    closing: Vec<i64>,
    picture: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PromptRow {
    pub ids: Vec<i64>,
    pub pictured: Vec<i64>,
    pub places: Vec<[i64; PLACE_NUMBERS]>,
    pub next: i64,
}

fn known(tokens: &Tokens, token: &str) -> Result<i64, Unfit> {
    let missing = || Unfit::Tokens(format!("lacks the token `{token}`, which a reading model's prompt needs"));
    tokens.id_of(token).map(i64::from).ok_or_else(missing)
}

pub fn end_token(tokens: &Tokens) -> Result<i64, Unfit> {
    known(tokens, END_TOKEN)
}

fn far(count: usize) -> i64 {
    i64::try_from(count).unwrap_or(i64::MAX)
}

impl ReaderPrompt {
    pub fn of(tokens: &Tokens, ask: ReadingAsk) -> Result<Self, Unfit> {
        let ids = |text: &str| tokens.plain_ids(text).map(|ids| ids.into_iter().map(i64::from).collect::<Vec<i64>>());
        let closing = format!("{PICTURE_END}{}{ANSWER_OPENING}", ask.words());
        Ok(Self { opening: ids(OPENING_WORDS)?, closing: ids(&closing)?, picture: known(tokens, PICTURE_TOKEN)? })
    }

    #[must_use]
    pub fn row(&self, blocks: [usize; 2]) -> PromptRow {
        let [rows, columns] = blocks;
        let start = far(self.opening.len());
        let after = start.saturating_add(far(rows.max(columns)));
        let seen = rows.saturating_mul(columns);
        let before = (0..start).map(|place| [place; PLACE_NUMBERS]);
        let within = (0..rows).flat_map(|row| (0..columns).map(move |column| [row, column]));
        let within =
            within.map(|[row, column]| [start, start.saturating_add(far(row)), start.saturating_add(far(column))]);
        let behind = (0..far(self.closing.len())).map(|place| [after.saturating_add(place); PLACE_NUMBERS]);
        let picture = std::iter::repeat_n(self.picture, seen);
        let flags = [(self.opening.len(), 0), (seen, 1), (self.closing.len(), 0)];
        PromptRow {
            ids: self.opening.iter().copied().chain(picture).chain(self.closing.iter().copied()).collect(),
            pictured: flags.iter().flat_map(|(count, flag)| std::iter::repeat_n(*flag, *count)).collect(),
            places: before.chain(within).chain(behind).collect(),
            next: after.saturating_add(far(self.closing.len())),
        }
    }
}

fn padded(padding: usize, held: &[i64]) -> impl Iterator<Item = i64> + '_ {
    std::iter::repeat_n(0, padding).chain(held.iter().copied())
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PromptBatch {
    pub tokens: usize,
    pub ids: Vec<i64>,
    pub features: Vec<f32>,
    pub pictured: Vec<i64>,
    pub positions: Vec<i64>,
    pub real: Vec<i64>,
}

impl PromptBatch {
    #[must_use]
    pub fn of(rows: &[PromptRow], seen: &[Vec<f32>], hidden: usize) -> Self {
        let tokens = rows.iter().map(|row| row.ids.len()).max().unwrap_or(0);
        let mut batch = Self { tokens, ..Self::default() };
        let mut numbers: [Vec<i64>; PLACE_NUMBERS] = Default::default();
        for (row, features) in rows.iter().zip(seen) {
            let padding = tokens.saturating_sub(row.ids.len());
            batch.ids.extend(padded(padding, &row.ids));
            batch.pictured.extend(padded(padding, &row.pictured));
            batch.real.extend(std::iter::repeat_n(0, padding).chain(std::iter::repeat_n(1, row.ids.len())));
            for (number, held) in numbers.iter_mut().enumerate() {
                let own: Vec<i64> = row.places.iter().filter_map(|place| place.get(number).copied()).collect();
                held.extend(padded(padding, &own));
            }
            let words = row.pictured.iter().take_while(|flag| **flag == 0).count();
            let behind =
                row.ids.len().saturating_sub(words).saturating_sub(features.len().checked_div(hidden).unwrap_or(0));
            batch.features.extend(std::iter::repeat_n(0.0, padding.saturating_add(words).saturating_mul(hidden)));
            batch.features.extend(features);
            batch.features.extend(std::iter::repeat_n(0.0, behind.saturating_mul(hidden)));
        }
        batch.positions = numbers.concat();
        batch
    }
}

pub struct RowsWriting {
    end: i64,
    next: Vec<i64>,
    last: Vec<i64>,
    ended: Vec<bool>,
    words: Vec<Vec<u32>>,
}

impl RowsWriting {
    #[must_use]
    pub fn begin(rows: &[PromptRow], end: i64) -> Self {
        let count = rows.len().min(MOST_ROWS_WRITING);
        let next = rows.iter().take(MOST_ROWS_WRITING).map(|row| row.next).collect();
        Self { end, next, last: vec![end; count], ended: vec![false; count], words: vec![Vec::new(); count] }
    }

    pub fn note(&mut self, chosen: &[i64]) {
        let rows = self.words.iter_mut().zip(self.ended.iter_mut()).zip(self.last.iter_mut());
        for (((words, ended), last), word) in rows.zip(chosen) {
            *last = *word;
            *ended = *ended || *word == self.end || words.len() >= MOST_WORDS_A_ROW;
            if !*ended {
                words.push(u32::try_from(*word).unwrap_or(u32::MAX));
            }
        }
    }

    #[must_use]
    pub fn done(&self) -> bool {
        self.ended.iter().all(|ended| *ended)
    }

    pub fn step(&mut self, hidden: usize) -> PromptBatch {
        let rows = self.last.len();
        let positions = self.next.repeat(PLACE_NUMBERS);
        self.next.iter_mut().for_each(|place| *place = place.saturating_add(1));
        PromptBatch {
            tokens: 1,
            ids: self.last.clone(),
            features: vec![0.0; rows.saturating_mul(hidden)],
            pictured: vec![0; rows],
            positions,
            real: vec![1; rows],
        }
    }

    #[must_use]
    pub fn words(self) -> Vec<Vec<u32>> {
        self.words
    }
}
