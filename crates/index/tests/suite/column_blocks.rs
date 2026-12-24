use sift_core::filter::{Op, Operand, passes};
use sift_core::num::wide;
use sift_core::wire::{Damaged, Reader, Writer};
use sift_index::segment::Derived;
use sift_store::failure::Failure;
use sift_testkit::seeded::Seeded;

use crate::columns::{ALL_TAGS, built_file, draft, field, holding};
use crate::damaged_columns::{crafted, damaged_file};
use crate::rig::{Rig, Tested};

const NUMBERS_READ: [(Op, &str); 8] = [
    (Op::Is, "10"),
    (Op::Is, "20"),
    (Op::Is, "1*"),
    (Op::Is, "abc"),
    (Op::Below, "11"),
    (Op::AtMost, "10"),
    (Op::Above, "19"),
    (Op::AtLeast, "20"),
];
const NUMBERS_SKIPPED: [(Op, &str); 6] =
    [(Op::Is, "5"), (Op::Is, "25"), (Op::Below, "10"), (Op::AtMost, "9"), (Op::Above, "20"), (Op::AtLeast, "21")];
const DATE_BLOCKS: usize = 30;
const HALF_A_BLOCK: usize = 64;
const DATES_READ: [(Op, &str); 7] = [
    (Op::Above, "2024-05-10"),
    (Op::Is, "2024-05-20"),
    (Op::Is, "2024-05-20t08"),
    (Op::AtLeast, "2024-05-20t08:30"),
    (Op::Below, "2024-05"),
    (Op::Is, "2024"),
    (Op::Above, "2024-05t09:00"),
];
const DATES_SKIPPED: [(Op, &str); 4] =
    [(Op::Above, "2024-05-20"), (Op::Is, "2024-05-20t08:31"), (Op::Below, "2024-04"), (Op::Is, "2025-01")];
const WORDS_READ: [(Op, &str); 2] = [(Op::Is, "n"), (Op::AtLeast, "p")];
const WORDS_SKIPPED: [(Op, &str); 2] = [(Op::Is, "a"), (Op::Is, "z")];

struct Head {
    class: u8,
    gap: u32,
    span: u32,
    offset: u64,
    length: u64,
    min: String,
    max: String,
}

fn heads_of(bytes: &[u8]) -> Result<Vec<Head>, Damaged> {
    let mut reader = Reader::new(bytes);
    let mut found = Vec::new();
    while !reader.is_empty() {
        found.push(Head {
            class: reader.byte()?,
            gap: reader.small()?,
            span: reader.small()?,
            offset: reader.number()?,
            length: reader.number()?,
            min: reader.text()?.to_owned(),
            max: reader.text()?.to_owned(),
        });
    }
    Ok(found)
}

fn bytes_of(heads: &[Head]) -> Vec<u8> {
    let mut writer = Writer::default();
    for head in heads {
        writer.byte(head.class);
        writer.number(u64::from(head.gap));
        writer.number(u64::from(head.span));
        writer.number(head.offset);
        writer.number(head.length);
        writer.text(&head.min);
        writer.text(&head.max);
    }
    writer.finish()
}

fn valued(values: &[String]) -> Vec<Derived> {
    values.iter().enumerate().map(|(number, value)| draft(number, &[field("a", value)])).collect()
}

fn numbered(from: u32, to: u32) -> Vec<String> {
    (from..=to).map(|number| number.to_string()).collect()
}

fn section(rig: &Rig, path: &str, tag: &str) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    let sections = rig.sections(path, &ALL_TAGS)?;
    Ok(sections.into_iter().find(|(name, _)| name == tag).map(|(_, bytes)| bytes).ok_or("the section")?)
}

struct Unreadable {
    rig: Rig,
    path: String,
}

impl Unreadable {
    fn of(values: &[String]) -> Result<Self, Box<dyn std::error::Error>> {
        let rig = Rig::new();
        let (_, _, sound) = built_file(&rig, valued(values))?;
        let length = section(&rig, &sound, "column-values")?.len();
        let path = damaged_file(&rig, &sound, "column-values", "unreadable", &vec![0xff; length])?;
        Ok(Self { rig, path })
    }

    fn matched(&self, op: Op, wanted: &Operand) -> Result<Option<u32>, Failure> {
        let (rows, _) = self.rig.opened(&self.path)?;
        let found = rows.columns().matching(self.rig.io(), "a", op, wanted)?;
        Ok(found.map(|set| set.count()))
    }

    fn assert_read(&self, op: Op, wanted: &Operand) {
        let refused = Err(Failure::Damaged(self.path.as_str().into()));
        assert_eq!(self.matched(op, wanted), refused, "{op:?} {wanted:?}");
    }

    fn assert_skipped(&self, op: Op, wanted: &Operand) {
        assert_eq!(self.matched(op, wanted), Ok(Some(0)), "{op:?} {wanted:?}");
    }
}

fn written(wanted: &str) -> Operand {
    Operand::Written(wanted.to_owned())
}

fn quoted(wanted: &str) -> Operand {
    Operand::Quoted(wanted.to_owned())
}

#[test]
fn a_block_of_numbers_is_read_only_when_its_range_can_hold_a_match() -> Tested {
    let unreadable = Unreadable::of(&numbered(10, 20))?;
    for (op, wanted) in NUMBERS_READ {
        unreadable.assert_read(op, &written(wanted));
    }
    for (op, wanted) in NUMBERS_SKIPPED {
        unreadable.assert_skipped(op, &written(wanted));
    }
    unreadable.assert_read(Op::Is, &quoted("5"));
    Ok(())
}

#[test]
fn a_block_of_words_is_read_only_when_its_range_can_hold_a_match() -> Tested {
    let words: Vec<String> = ["m", "n", "o", "p"].map(str::to_owned).to_vec();
    let unreadable = Unreadable::of(&words)?;
    for (op, wanted) in WORDS_READ {
        unreadable.assert_read(op, &quoted(wanted));
        unreadable.assert_read(op, &written(wanted));
    }
    for (op, wanted) in WORDS_SKIPPED {
        unreadable.assert_skipped(op, &quoted(wanted));
        unreadable.assert_skipped(op, &written(wanted));
    }
    unreadable.assert_skipped(Op::Below, &written("a*"));
    unreadable.assert_read(Op::Is, &written("7"));
    Ok(())
}

#[test]
fn a_block_of_mixed_kinds_is_read_for_every_written_value_and_by_its_range_for_a_quoted_one() -> Tested {
    let mixed: Vec<String> = ["7", "seven"].map(str::to_owned).to_vec();
    let unreadable = Unreadable::of(&mixed)?;
    unreadable.assert_read(Op::Is, &written("100"));
    unreadable.assert_read(Op::Is, &written("zebra"));
    unreadable.assert_read(Op::Is, &quoted("seven"));
    unreadable.assert_skipped(Op::Is, &quoted("zebra"));
    Ok(())
}

#[test]
fn a_block_of_dates_of_unlike_length_is_skipped_only_when_no_date_of_it_can_match() -> Tested {
    let dates = ["2024-05", "2024-05-20", "2024-05-20t08:30", "2024-04"].map(str::to_owned).to_vec();
    let unreadable = Unreadable::of(&dates)?;
    for (op, wanted) in DATES_READ {
        unreadable.assert_read(op, &written(wanted));
    }
    for (op, wanted) in DATES_SKIPPED {
        unreadable.assert_skipped(op, &written(wanted));
    }
    Ok(())
}

fn numbers_under(random: &mut Seeded, most: u64, mark: &str) -> String {
    let count = random.below(most).saturating_add(1);
    (0..count).map(|_| random.below(3).to_string()).collect::<Vec<_>>().join(mark)
}

fn dated(random: &mut Seeded) -> String {
    let day = format!("2024-{}", numbers_under(random, 3, "-"));
    if random.below(2) == 0 { day } else { format!("{day}t{}", numbers_under(random, 3, ":")) }
}

fn alternating<T: Clone>(pairs: &[[T; 2]]) -> Vec<T> {
    pairs.iter().flat_map(|pair| (0..HALF_A_BLOCK).flat_map(|_| pair.clone())).collect()
}

#[test]
fn a_filter_on_dates_finds_in_blocks_what_it_finds_value_by_value() -> Tested {
    let mut random = Seeded::new(336);
    let pairs: Vec<[String; 2]> = (0..DATE_BLOCKS).map(|_| [dated(&mut random), dated(&mut random)]).collect();
    let rig = Rig::new();
    let (rows, _, _) = built_file(&rig, valued(&alternating(&pairs)))?;
    for _ in 0..DATE_BLOCKS {
        let wanted = written(&dated(&mut random));
        for op in [Op::Is, Op::Below, Op::AtMost, Op::Above, Op::AtLeast] {
            let found = rows.columns().matching(rig.io(), "a", op, &wanted)?;
            let passing: Vec<[bool; 2]> =
                pairs.iter().map(|pair| pair.each_ref().map(|value| passes(op, value, &wanted))).collect();
            let held: Vec<u32> =
                (0_u32..).zip(alternating(&passing)).filter(|(_, passes)| *passes).map(|(row, _)| row).collect();
            assert_eq!(found, Some(holding(rows.count(), &held)), "{op:?} {wanted:?}");
        }
    }
    Ok(())
}

#[test]
fn a_pattern_finds_its_values_in_a_block_whose_range_lies_beside_the_pattern_s_letters() -> Tested {
    let rig = Rig::new();
    let (rows, _, _) = built_file(&rig, valued(&["note1".to_owned(), "note2".to_owned()]))?;
    let found = rows.columns().matching(rig.io(), "a", Op::Is, &Operand::Written("no*".to_owned()))?;
    assert_eq!(found, Some(holding(rows.count(), &[0, 1])));
    Ok(())
}

struct Recast<'a> {
    rig: &'a Rig,
    sound: &'a str,
    held: u64,
}

impl Recast<'_> {
    fn asked(&self, name: &str, heads: &[u8]) -> Result<Result<Option<u32>, Failure>, Box<dyn std::error::Error>> {
        let values = wide(section(self.rig, self.sound, "column-values")?.len());
        let headed = damaged_file(self.rig, self.sound, "column-heads", name, heads)?;
        let directory = crafted(&[(0, 1, self.held)], wide(heads.len()), values);
        let recast = damaged_file(self.rig, &headed, "columns", name, &directory)?;
        let (rows, _) = self.rig.opened(&recast)?;
        let found = rows.columns().matching(self.rig.io(), "a", Op::Is, &written("5"));
        Ok(found.map(|set| set.map(|set| set.count())).map_err(|_refused| Failure::Damaged(name.into())))
    }
}

#[test]
fn block_heads_that_disagree_with_their_column_are_refused_though_no_block_is_read() -> Tested {
    let rig = Rig::new();
    let (_, _, sound) = built_file(&rig, valued(&numbered(10, 20)))?;
    let heads = section(&rig, &sound, "column-heads")?;
    let recast = Recast { rig: &rig, sound: &sound, held: 11 };
    assert_eq!(recast.asked("sound", &heads)?, Ok(Some(0)));
    let one = |change: &dyn Fn(&mut Head)| -> Result<Vec<u8>, &'static str> {
        let mut parsed = heads_of(&heads).map_err(|Damaged| "sound heads")?;
        parsed.iter_mut().for_each(change);
        Ok(bytes_of(&parsed))
    };
    let mut trailing = heads.clone();
    trailing.push(0);
    let cases = [
        ("trailing", trailing),
        ("ends-early", one(&|head| head.length -= 1)?),
        ("starts-late", one(&|head| (head.offset, head.length) = (1, head.length - 1))?),
        ("more-rows", one(&|head| head.span += 1)?),
        ("fewer-rows", one(&|head| head.span -= 1)?),
        ("later-rows", one(&|head| head.gap += 1)?),
    ];
    for (name, bytes) in cases {
        assert_eq!(recast.asked(name, &bytes)?, Err(Failure::Damaged(name.into())), "{name}");
    }
    Ok(())
}

#[test]
fn a_block_that_claims_more_rows_than_a_block_holds_is_refused_though_the_rows_add_up() -> Tested {
    let rig = Rig::new();
    let (_, _, sound) = built_file(&rig, valued(&numbered(1000, 1128)))?;
    let heads = section(&rig, &sound, "column-heads")?;
    let parsed = heads_of(&heads).map_err(|Damaged| "sound heads")?;
    let [first, second] = parsed.as_slice() else { return Err("two blocks".into()) };
    assert_eq!((first.span, second.span), (128, 1));
    let recast = Recast { rig: &rig, sound: &sound, held: 129 };
    assert_eq!(recast.asked("sound", &heads)?, Ok(Some(0)));
    let whole = first.length + second.length;
    let all = Head {
        class: first.class,
        gap: 0,
        span: 129,
        offset: 0,
        length: whole,
        min: first.min.clone(),
        max: second.max.clone(),
    };
    let none = Head { class: 1, gap: 0, span: 0, offset: whole, length: 0, min: String::new(), max: String::new() };
    assert_eq!(recast.asked("one-of-all", &bytes_of(&[all, none]))?, Err(Failure::Damaged("one-of-all".into())));
    Ok(())
}

#[test]
fn days_written_without_marks_are_found_in_blocks_of_any_kind_as_a_comparison_finds_them() -> Tested {
    let days = ["20240516", "20240517", "2024-05-16", "2024-05-17t0900", "20240517t101500", "20240518t0000"];
    let blocks = [&["20240516", "20240517"][..], &["20240517t101500", "2024-05-17t09:00"], &days];
    let held: Vec<&str> = blocks.iter().flat_map(|block| block.iter().copied().cycle().take(128)).collect();
    let drafts = held.iter().enumerate().map(|(row, day)| draft(row, &[field("day", day)])).collect();
    let rig = Rig::new();
    let (rows, _, _) = built_file(&rig, drafts)?;
    let columns = rows.columns();
    for text in days.into_iter().chain(["2024-05-17", "2024-05", "20240517t1200", "20240515", "20250101t0000"]) {
        for op in [Op::Is, Op::Below, Op::AtMost, Op::Above, Op::AtLeast] {
            let wanted = Operand::Written(text.to_owned());
            let passing = held.iter().zip(0_u32..).filter(|(day, _)| passes(op, day, &wanted));
            let passing: Vec<u32> = passing.map(|(_, row)| row).collect();
            let found = columns.matching(rig.io(), "day", op, &wanted)?;
            assert_eq!(found, Some(holding(384, &passing)), "{op:?} {text}");
        }
    }
    Ok(())
}
