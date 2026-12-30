use std::path::{Path, PathBuf};

use sift_core::fields::FieldValue;
use sift_core::hash::ContentHash;
use sift_core::markup::markdown;
use sift_core::num::far;
use sift_core::passages::Policy;
use sift_core::rows::RowSet;
use sift_core::wire::{Reader, Writer};
use sift_index::scan::Sought;
use sift_index::segment::built;
use sift_index::texts::Texts;
use sift_index::vectors::Vectors;
use sift_index::words::Survey;
use sift_store::failure::Failure;
use sift_store::files::Files;
use sift_store::manifest::vector_name;
use sift_testkit::kit::drafted;
use sift_testkit::seeded::Seeded;

use crate::clustered::clustered_in;
use crate::rig::{LEX_TAGS, Rig, TEXT_TAGS, Tested, lex_path, nearest, text_path};
use crate::vectors::{unit, vectored};
use crate::word_places::places_among;

const ROUNDS: u64 = 600;
const MAGIC_LENGTH: usize = 8;
const LIMITS: [u64; 8] = [0, 1, 127, 128, 65_536, 65_537, 4_294_967_296, u64::MAX];
const VECTOR_TAGS: [&str; 3] = ["head", "bits", "codes"];
const CLUSTERED_TAGS: [&str; 6] = ["head", "centres", "starts", "members", "signs", "codes"];
const FILED: [&str; 5] = ["centres", "starts", "members", "signs", "codes"];

#[derive(Clone, Copy)]
enum Kind {
    Text,
    Lex,
    Vectors,
    Clustered,
}

struct Weak {
    cut: &'static [&'static str],
    noisy: &'static [&'static str],
    counted: &'static [(&'static str, &'static [usize])],
}

impl Kind {
    const fn tags(self) -> &'static [&'static str] {
        match self {
            Self::Text => &TEXT_TAGS,
            Self::Lex => &LEX_TAGS,
            Self::Vectors => &VECTOR_TAGS,
            Self::Clustered => &CLUSTERED_TAGS,
        }
    }

    const fn weak(self) -> Weak {
        match self {
            Self::Text => Weak {
                cut: &["contents", "frame-index", "frames", "marks", "fields", "by-hash", "hash-heads", "hash-sieve"],
                noisy: &["contents", "frame-index", "by-hash", "hash-heads"],
                counted: &[("counts", &[0, 1])],
            },
            Self::Lex => Weak {
                cut: &[
                    "rows",
                    "row-heads",
                    "by-key",
                    "key-heads",
                    "key-sieve",
                    "hits",
                    "heads",
                    "terms",
                    "term-heads",
                    "word-places",
                    "word-place-heads",
                ],
                noisy: &["rows", "row-heads", "by-key", "key-heads", "word-places", "word-place-heads"],
                counted: &[("counts", &[0])],
            },
            Self::Vectors => Weak { cut: &["bits", "codes"], noisy: &["bits", "codes"], counted: &[("head", &[1, 2])] },
            Self::Clustered => Weak { cut: &FILED, noisy: &FILED, counted: &[("head", &[0, 1, 2, 3, 4])] },
        }
    }
}

struct Base {
    kind: Kind,
    path: PathBuf,
    sections: Vec<(String, Vec<u8>)>,
}

fn bases(rig: &Rig) -> Result<Vec<Base>, Box<dyn std::error::Error>> {
    let collection = rig.collection()?;
    let id = collection.fresh();
    let fields = [FieldValue { name: "kind".to_owned(), value: "note".to_owned() }];
    let note = "# Top\nfirst words here\n\n## Inner\nsecond words there\n";
    let drafts = vec![
        drafted(ContentHash::of(b"one"), markdown(note), &fields, Policy::STANDARD),
        drafted(ContentHash::of(b"two"), markdown("# Other\nsome different words\n"), &fields, Policy::STANDARD),
        drafted(ContentHash::of(b"three"), markdown("plain closing words"), &fields, Policy::STANDARD),
    ];
    built(&collection, id, drafts)?;
    let mut seeded = Seeded::new(3);
    let rows: Vec<Vec<f32>> = (0..6).map(|_| unit(&mut seeded, 16)).collect();
    let vector_path = Path::new(crate::rig::FOLDER).join(vector_name(id, 1));
    rig.files.write(&vector_path, &vectored(0, 16, &rows).bytes)?;
    let make = |kind: Kind, path: PathBuf| -> Result<Base, Failure> {
        let sections = rig.sections(&path.to_string_lossy(), kind.tags())?;
        Ok(Base { kind, path, sections })
    };
    let many: Vec<Vec<f32>> = (0..200).map(|_| unit(&mut seeded, 16)).collect();
    let centred_path = Path::new(crate::rig::FOLDER).join(vector_name(id, 2));
    clustered_in(rig, &collection, &centred_path.to_string_lossy(), &many)?;
    Ok(vec![
        make(Kind::Text, text_path(id))?,
        make(Kind::Lex, lex_path(id))?,
        make(Kind::Vectors, vector_path)?,
        make(Kind::Clustered, centred_path)?,
    ])
}

fn exercised(rig: &Rig, kind: Kind, path: &Path) -> Result<(), Failure> {
    let io = rig.io();
    match kind {
        Kind::Text => {
            let texts = Texts::open(io, path)?;
            for number in 0..texts.hashes().count() {
                let content = texts.content(io, number)?.ok_or_else(|| Failure::Missing(path.to_owned()))?;
                texts.marks(io, &content)?;
                texts.fields(io, &content)?;
                texts.raw(io, number)?;
                texts.lines(io, number, 1, content.lines)?;
                texts.hashes().find(io, content.hash.bytes())?;
            }
            Ok(())
        }
        Kind::Lex => {
            let (table, words) = rig.opened(&path.to_string_lossy())?;
            for keyed in table.keyed(io, 0..table.count())? {
                table.keys().find(io, &keyed.key)?;
            }
            let mut terms = words.terms();
            while let Some(text) = terms.peek(io)?.map(|term| term.text.clone()) {
                let rows: Vec<u32> = (0..table.count()).collect();
                let list = words.list(io, &text)?;
                list.map(|list| places_among(io, list, &rows, &Survey::default())).transpose()?;
                terms.take(&text);
            }
            let columns = table.columns();
            for name in columns.names() {
                assert!(columns.holds(&name), "{name}");
                columns.present(io, &name)?;
                let summary = columns.summary(&name).ok_or_else(|| Failure::Missing(path.to_owned()))?;
                assert_eq!(summary.kind.name(), "text", "{name}");
                assert!(summary.listed.len() <= far(summary.distinct), "{name}");
            }
            Ok(())
        }
        Kind::Vectors | Kind::Clustered => probed(rig, path),
    }
}

fn probed(rig: &Rig, path: &Path) -> Result<(), Failure> {
    let io = rig.io();
    let vectors = Vectors::open(io, path, 1)?;
    vectors.bits(io, 0..vectors.rows())?;
    vectors.codes(io, 0..vectors.rows())?;
    vectors.codes_of(io, &[0])?;
    let nothing = RowSet::empty(vectors.rows());
    let sought = Sought { query: &[1.0; 16], keep: 5, barred: &nothing };
    nearest(io, &vectors, &sought).map(drop)
}

fn place(random: &mut Seeded, length: usize) -> usize {
    far(random.below(u64::try_from(length).unwrap_or(0)))
}

fn limit(random: &mut Seeded, real: u64) -> u64 {
    let start = place(random, LIMITS.len());
    LIMITS.iter().cycle().skip(start).copied().find(|candidate| *candidate != real).unwrap_or(real ^ 1)
}

fn recounted(random: &mut Seeded, bytes: &[u8], indexes: &[usize]) -> Vec<u8> {
    let mut reader = Reader::new(bytes);
    let mut numbers = Vec::new();
    while let Ok(number) = reader.number() {
        numbers.push(number);
    }
    let chosen = indexes.get(place(random, indexes.len())).copied().unwrap_or(0);
    let mut writer = Writer::default();
    for (index, number) in numbers.iter().enumerate() {
        writer.number(if index == chosen { limit(random, *number) } else { *number });
    }
    writer.finish()
}

fn noise(random: &mut Seeded, real: usize) -> Vec<u8> {
    let length = place(random, real.saturating_mul(2).saturating_add(8));
    random.bytes(if length == real { length.saturating_add(1) } else { length })
}

fn sectioned(random: &mut Seeded, base: &Base) -> Vec<(String, Vec<u8>)> {
    let weak = base.kind.weak();
    let mut sections = base.sections.clone();
    let tags = base.kind.tags();
    let tag =
        |chooser: &mut Seeded, list: &[&str]| list.get(place(chooser, list.len())).copied().unwrap_or("").to_owned();
    match random.below(4) {
        0 => {
            let dropped = tag(random, tags);
            sections.retain(|(name, _)| *name != dropped);
        }
        1 => {
            let cut = tag(random, weak.cut);
            for (_, bytes) in sections.iter_mut().filter(|(name, _)| *name == cut) {
                bytes.pop();
            }
        }
        2 => {
            let noisy = tag(random, weak.noisy);
            for (_, bytes) in sections.iter_mut().filter(|(name, _)| *name == noisy) {
                *bytes = noise(random, bytes.len());
            }
        }
        _ => {
            let (counted, indexes) = weak.counted.get(place(random, weak.counted.len())).copied().unwrap_or(("", &[]));
            for (_, bytes) in sections.iter_mut().filter(|(name, _)| *name == counted) {
                *bytes = recounted(random, bytes, indexes);
            }
        }
    }
    sections
}

fn whole_file(random: &mut Seeded, bytes: &[u8]) -> Vec<u8> {
    let mut changed = bytes.to_vec();
    match random.below(3) {
        0 => changed.truncate(place(random, bytes.len())),
        1 => {
            let spot = MAGIC_LENGTH.saturating_add(place(random, bytes.len().saturating_sub(MAGIC_LENGTH)));
            let bit = u8::try_from(random.below(8)).unwrap_or(0);
            changed.get_mut(spot).into_iter().for_each(|byte| *byte ^= 1 << bit);
        }
        _ => {
            let count = place(random, 40).saturating_add(1);
            changed.extend(random.bytes(count));
        }
    }
    changed
}

#[test]
fn hostile_segments_are_refused_as_damaged() -> Tested {
    let rig = Rig::new();
    let bases = bases(&rig)?;
    for base in &bases {
        assert_eq!(exercised(&rig, base.kind, &base.path), Ok(()), "{}", base.path.display());
    }
    let mut random = Seeded::new(41);
    for round in 0..ROUNDS {
        let base = bases.get(place(&mut random, bases.len())).ok_or("base")?;
        let name = format!("hostile-{round}");
        if random.below(2) == 0 {
            let sound = rig.io().whole(&base.path)?;
            rig.files.write(Path::new(&name), &whole_file(&mut random, &sound))?;
        } else {
            rig.written(&name, &sectioned(&mut random, base))?;
        }
        let refused = exercised(&rig, base.kind, Path::new(&name));
        assert_eq!(refused, Err(Failure::Damaged(PathBuf::from(&name))), "round {round}, {}", base.path.display());
    }
    Ok(())
}
