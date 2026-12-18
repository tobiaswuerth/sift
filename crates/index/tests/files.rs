use std::fmt::Write;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_core::markup::{markdown, plain};
use sift_core::text::Kind;
use sift_core::time::Deadline;
use sift_core::wire::{Damaged, Writer};
use sift_index::frames::{MOST, restored, squeezed};
use sift_index::lex::{Row, lexed};
use sift_index::lexicon::{Lexicon, Place};
use sift_index::texts::{TextWriter, Texts};
use sift_store::cache::Cache;
use sift_store::container::packed;
use sift_store::failure::Failure;
use sift_store::files::{Files, Io};
use sift_testkit::clock::Still;
use sift_testkit::memory::Memory;

type Tested = Result<(), Box<dyn std::error::Error>>;

struct Kit {
    files: Memory,
    cache: Cache,
    deadline: Deadline,
}

impl Kit {
    fn new() -> Self {
        let clock = Arc::new(Still::default());
        let deadline = Deadline::within(clock.as_ref(), Duration::from_secs(1));
        Self { files: Memory::new(clock), cache: Cache::new(0), deadline }
    }

    fn io(&self) -> Io<'_> {
        Io { files: &self.files, cache: &self.cache, deadline: self.deadline }
    }
}

#[test]
fn a_frame_survives_squeezing_and_a_wrong_one_is_damaged() -> Tested {
    let raw = b"abcabcabcabc the same again abcabcabcabc".repeat(20);
    let packed = squeezed(&raw);
    assert!(packed.len() < raw.len());
    assert_eq!(restored(&packed, u64::try_from(raw.len())?)?, raw);
    assert_eq!(restored(&squeezed(b""), 0)?, b"");
    assert_eq!(restored(&packed, u64::try_from(raw.len())? - 1), Err(Damaged));
    assert_eq!(restored(&packed, u64::try_from(raw.len())? + 1), Err(Damaged));
    assert_eq!(restored(&packed, MOST + 1), Err(Damaged));
    assert_eq!(restored(&[0xff, 0xff, 0xff], 50), Err(Damaged));
    Ok(())
}

fn texts(kit: &Kit) -> Result<Texts, Failure> {
    let mut long = String::new();
    for line in 1..=4000 {
        writeln!(long, "line {line} of the long text").ok();
    }
    let note = markdown("# Top\nfirst\n\n## Inner\nsecond\n");
    let mut writer = TextWriter::default();
    writer.add(&ContentHash::of(b"note"), &note);
    writer.add(&ContentHash::of(b"empty"), &plain(""));
    writer.add(&ContentHash::of(b"long"), &plain(&long));
    kit.files.write(Path::new("one.text"), &writer.finish())?;
    Texts::open(kit.io(), Path::new("one.text"))
}

#[test]
fn texts_are_found_by_their_hash_and_know_their_headings() -> Tested {
    let kit = Kit::new();
    let texts = texts(&kit)?;
    assert_eq!(texts.count(), 3);
    assert_eq!(texts.find(&ContentHash::of(b"long")), Some(2));
    assert_eq!(texts.find(&ContentHash::of(b"absent")), None);
    assert_eq!((texts.hash(0), texts.hash(3)), (Some(ContentHash::of(b"note")), None));
    assert_eq!((texts.length(0), texts.length(1), texts.length(2), texts.length(3)), (5, 0, 4000, 0));
    let kinds: Vec<Kind> = texts.marks(0).iter().map(|mark| mark.block.kind).collect();
    assert_eq!(kinds, [Kind::Heading(1), Kind::Paragraph, Kind::Heading(2), Kind::Paragraph]);
    assert!(texts.marks(1).is_empty() && texts.marks(9).is_empty());
    assert_eq!(texts.under(0, 5), ["Top", "Inner"]);
    assert_eq!(texts.under(0, 2), ["Top"]);
    assert_eq!(texts.under(2, 5).len(), 0);
    Ok(())
}

#[test]
fn texts_are_read_back_by_lines() -> Tested {
    let kit = Kit::new();
    let texts = texts(&kit)?;
    assert_eq!(texts.lines(kit.io(), 0, 1, 99)?, ["# Top", "first", "", "## Inner", "second"]);
    assert_eq!(texts.lines(kit.io(), 0, 2, 2)?, ["first"]);
    assert_eq!(
        texts.lines(kit.io(), 2, 1499, 1501)?.join("|"),
        (1499..=1501).map(|line| format!("line {line} of the long text")).collect::<Vec<_>>().join("|")
    );
    assert_eq!(texts.lines(kit.io(), 2, 4000, 4000)?, ["line 4000 of the long text"]);
    assert_eq!(texts.lines(kit.io(), 2, 1, 4000)?.len(), 4000);
    assert_eq!(texts.lines(kit.io(), 1, 1, 9)?.len(), 0);
    assert_eq!(texts.lines(kit.io(), 7, 1, 9)?.len(), 0);
    assert_eq!(texts.lines(kit.io(), 0, 6, 9)?.len(), 0);
    Ok(())
}

#[test]
fn a_passage_is_read_back_from_where_it_starts_to_where_it_ends_inside_its_lines() -> Tested {
    let kit = Kit::new();
    let texts = texts(&kit)?;
    let place = |first_line, last_line, from, to| Place { content: 0, first_line, last_line, from, to };
    assert_eq!(texts.passage(kit.io(), place(2, 2, 1, 4))?, ["irs"]);
    assert_eq!(texts.passage(kit.io(), place(1, 2, 2, 5))?, ["Top", "first"]);
    assert_eq!(texts.passage(kit.io(), place(4, 5, 3, 0))?, ["Inner", ""]);
    assert_eq!(texts.passage(kit.io(), place(2, 2, 0, 9)), Err(Failure::Damaged("one.text".into())));
    assert_eq!(texts.passage(kit.io(), place(2, 2, 6, 5)), Err(Failure::Damaged("one.text".into())));
    let damaged = Err(Failure::Damaged("one.text".into()));
    assert_eq!(texts.passage(kit.io(), Place { content: 1, ..place(1, 1, 0, 0) }), damaged);
    assert_eq!(texts.passage(kit.io(), place(5, 6, 0, 0)), damaged);
    assert_eq!(texts.passage(kit.io(), place(3, 2, 0, 0)), damaged);
    Ok(())
}

fn text_file(counts: [u64; 3], contents: &[u8], index: &[u8], marks: &[u8]) -> Vec<u8> {
    let mut counted = Writer::default();
    for count in counts {
        counted.number(count);
    }
    packed(&[
        ("counts", &counted.finish()),
        ("contents", contents),
        ("frame-index", index),
        ("frames", b"xx"),
        ("marks", marks),
    ])
}

#[test]
fn a_text_file_whose_lists_do_not_hold_is_damaged() -> Tested {
    let kit = Kit::new();
    let mut content = vec![7_u8; 32];
    content.extend_from_slice(&[1, 0, 1, 0, 0]);
    let frame = [0, 2, 5, 1, 1];
    let cases: [(&str, Vec<u8>); 9] = [
        ("counts", packed(&[("counts", &[1])])),
        ("short content", text_file([1, 0, 0], &[7; 31], &[], &[])),
        ("stray content", text_file([0, 0, 0], &[0], &[], &[])),
        ("stray frame", text_file([0, 0, 0], &[], &[0], &[])),
        ("stray mark", text_file([0, 0, 0], &[], &[], &[0])),
        ("frames past the end", text_file([1, 0, 0], &content, &[], &[])),
        (
            "frame overflow",
            text_file([0, 1, 0], &[], &[0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 1, 1, 0, 1, 1], &[]),
        ),
        ("mark kind", text_file([0, 0, 1], &[], &[], &[9, 1, 1, 0])),
        ("marks past the end", text_file([1, 1, 0], &[vec![7_u8; 32], vec![1, 0, 1, 0, 2]].concat(), &frame, &[])),
    ];
    for (case, bytes) in cases {
        let path = Path::new(case);
        kit.files.write(path, &bytes)?;
        assert_eq!(Texts::open(kit.io(), path).err(), Some(Failure::Damaged(path.to_owned())), "{case}");
    }
    kit.files.write(Path::new("frame"), &text_file([1, 1, 0], &content, &frame, &[]))?;
    let texts = Texts::open(kit.io(), Path::new("frame"))?;
    assert_eq!(texts.lines(kit.io(), 0, 1, 1), Err(Failure::Damaged("frame".into())));
    let mut marked = Writer::default();
    marked.byte(Kind::Heading(1).tag());
    marked.number(1);
    marked.number(1);
    marked.raw(&[2, 0xff, 0xfe]);
    kit.files.write(Path::new("title"), &text_file([0, 0, 1], &[], &[], &marked.finish()))?;
    assert!(Texts::open(kit.io(), Path::new("title")).is_err());
    Ok(())
}

fn rows() -> Vec<Row> {
    let row = |content: u32, line: u32, terms: &[(&str, u8)]| Row {
        place: Place { content, first_line: line, last_line: line + 1, from: line % 7, to: 2 * line },
        terms: terms.iter().map(|(term, impact)| ((*term).to_owned(), *impact)).collect(),
    };
    let mut rows =
        vec![row(0, 1, &[("alpha", 9), ("beta", 3)]), row(0, 3, &[("beta", 200)]), row(1, 1, &[("gamma", 1)])];
    rows.extend(
        (0..300).map(|number| row(2 + number / 100, number, &[("alpha", u8::try_from(number % 250 + 1).unwrap_or(1))])),
    );
    rows
}

#[test]
fn a_word_index_lists_its_rows_and_terms() -> Tested {
    let kit = Kit::new();
    kit.files.write(Path::new("one.lex"), &lexed(rows()))?;
    let lexicon = Lexicon::open(kit.io(), Path::new("one.lex"))?;
    assert_eq!(lexicon.rows(), 303);
    assert_eq!(lexicon.place(1), Some(Place { content: 0, first_line: 3, last_line: 4, from: 3, to: 6 }));
    assert_eq!(lexicon.place(303), None);
    assert_eq!(
        (lexicon.rows_of(0), lexicon.rows_of(1), lexicon.rows_of(3), lexicon.rows_of(9)),
        (0..2, 2..3, 103..203, 303..303)
    );
    assert_eq!(
        (lexicon.held("alpha"), lexicon.held("beta"), lexicon.held("gamma"), lexicon.held("delta")),
        (301, 2, 1, 0)
    );
    assert!(lexicon.list(kit.io(), "delta")?.is_none());
    let beta = lexicon.list(kit.io(), "beta")?.ok_or("beta")?;
    assert_eq!(beta.rows().collect::<Vec<_>>(), [0, 1]);
    assert_eq!(beta.heads.iter().map(|head| (head.range, head.most)).collect::<Vec<_>>(), [(0, 200)]);
    assert_eq!(beta.heads.iter().flat_map(|head| beta.hits(head)).collect::<Vec<_>>(), [(0, 3), (1, 200)]);
    let alpha = lexicon.list(kit.io(), "alpha")?.ok_or("alpha")?;
    assert_eq!(alpha.rows().collect::<Vec<_>>(), [0].into_iter().chain(3..303).collect::<Vec<_>>());
    assert_eq!(
        alpha.heads.iter().map(|head| (head.range, head.most)).collect::<Vec<_>>(),
        [(0, 125), (1, 250), (2, 50)]
    );
    let empty = Lexicon::open(kit.io(), {
        kit.files.write(Path::new("none.lex"), &lexed(Vec::new()))?;
        Path::new("none.lex")
    })?;
    assert_eq!((empty.rows(), empty.held("alpha")), (0, 0));
    Ok(())
}

fn lex_file(rows: &[u8], terms: &[u8], heads: &[u8], hits: &[u8]) -> Vec<u8> {
    packed(&[("rows", rows), ("terms", terms), ("heads", heads), ("hits", hits)])
}

#[test]
fn a_word_index_whose_lists_do_not_hold_is_damaged() -> Tested {
    let kit = Kit::new();
    let term = |text: &str, heads: u8, hits: u8| {
        [vec![u8::try_from(text.len()).unwrap_or(0)], text.as_bytes().to_vec(), vec![1, heads, hits]].concat()
    };
    let cases: [(&str, Vec<u8>); 8] = [
        ("short rows", lex_file(&[1, 0, 1], &[0], &[], &[])),
        ("stray rows", lex_file(&[0, 0], &[0], &[], &[])),
        ("rows out of order", lex_file(&[2, 1, 1, 1, 0, 0, 0, 1, 1, 0, 0], &[0], &[], &[])),
        ("stray terms", lex_file(&[0], &[0, 0], &[], &[])),
        ("terms out of order", lex_file(&[0], &[vec![2], term("b", 0, 0), term("a", 0, 0)].concat(), &[], &[])),
        ("terms twice", lex_file(&[0], &[vec![2], term("a", 0, 0), term("a", 0, 0)].concat(), &[], &[])),
        (
            "heads overflow",
            lex_file(&[0], &[vec![2], term("a", 1, 0), vec![1, b'b', 1], vec![0xff; 9], vec![1, 0]].concat(), &[], &[]),
        ),
        (
            "hits overflow",
            lex_file(&[0], &[vec![2], term("a", 0, 1), vec![1, b'b', 1, 0], vec![0xff; 9], vec![1]].concat(), &[], &[]),
        ),
    ];
    for (case, bytes) in cases {
        let path = Path::new(case);
        kit.files.write(path, &bytes)?;
        assert_eq!(Lexicon::open(kit.io(), path).err(), Some(Failure::Damaged(path.to_owned())), "{case}");
    }
    let lists: [(&str, Vec<u8>, Vec<u8>); 5] = [
        ("hits too short", vec![0, 1, 5], vec![0, 5]),
        ("hits too long", vec![0, 0, 5], vec![0, 5, 1, 5]),
        ("range twice", vec![0, 0, 5, 0, 0, 5], vec![0, 5, 1, 5]),
        ("range overflow", vec![1, 0, 5, 0xff, 0xff, 0xff, 0xff, 0x0f, 0, 5], vec![0, 5, 1, 5]),
        ("head cut", vec![0, 0], vec![0, 5]),
    ];
    for (case, heads, hits) in lists {
        let path = Path::new(case);
        let listed = term("a", u8::try_from(heads.len())?, u8::try_from(hits.len())?);
        kit.files.write(path, &lex_file(&[0], &[vec![1], listed].concat(), &heads, &hits))?;
        let lexicon = Lexicon::open(kit.io(), path)?;
        assert_eq!(lexicon.list(kit.io(), "a").err(), Some(Failure::Damaged(path.to_owned())), "{case}");
    }
    Ok(())
}
