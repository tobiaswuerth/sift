use sift_store::failure::Failure;

use sift_index::lex::Row;

use crate::lexicon::row;
use crate::rig::{LEX_TAGS, Rig, Tested};

const ENTRY: usize = 20;
const KEY: usize = 16;
const GROUP: usize = 1024;

fn keyed(rig: &Rig, name: &str, place: usize, key: [u8; KEY]) -> Result<(), Failure> {
    let mut sections = rig.sections("sound.lex", &LEX_TAGS)?;
    for (tag, bytes) in &mut sections {
        let start = place.saturating_mul(ENTRY);
        if tag == "by-key"
            && let Some(held) = bytes.get_mut(start..start.saturating_add(KEY))
        {
            held.copy_from_slice(&key);
        }
    }
    rig.written(name, &sections)
}

#[test]
fn an_entry_outside_the_keys_its_group_may_hold_is_damaged_wherever_the_read_begins() -> Tested {
    let rig = Rig::new();
    let rows: Vec<Row> = (0..1026_u32).map(|number| row(0, 1, number, &[])).collect();
    rig.lexed("sound.lex", rows)?;
    let (sound, _) = rig.opened("sound.lex")?;
    assert_eq!(sound.keys().at(rig.io(), 1000..1024)?.len(), 24);
    assert_eq!(sound.keys().at(rig.io(), 1025..1026)?.len(), 1);
    assert_eq!(sound.keys().at(rig.io(), 1024..1025)?.len(), 1);
    let cases = [
        ("above-the-next-group.lex", GROUP - 1, [0xff; KEY], 1000..1024_u32),
        ("below-its-group.lex", GROUP + 1, [0; KEY], 1025..1026),
        ("not-its-group-s-first.lex", GROUP, [0xff; KEY], 1024..1025),
    ];
    for (name, place, key, read) in cases {
        keyed(&rig, name, place, key)?;
        let (table, _) = rig.opened(name)?;
        let entries = table.keys().at(rig.io(), read).map(|entries| entries.len());
        assert_eq!(entries, Err(Failure::Damaged(name.into())), "{name}");
    }
    Ok(())
}
