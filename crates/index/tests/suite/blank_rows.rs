use std::path::{Path, PathBuf};

use sift_core::rows::RowSet;
use sift_index::snapshot::vectorless;
use sift_index::vectors::Vectors;
use sift_store::failure::Failure;
use sift_testkit::seeded::Seeded;

use crate::refiled::{Arrangement, Stocking, blanked, stocked_with, thinned, zeros};
use crate::rig::{Rig, Tested};
use crate::vectors::{open, unit, vectored};

const WIDTH: usize = 16;

fn listed(rows: u32, blank: &[u32]) -> Vec<u8> {
    let mut set = RowSet::empty(rows);
    for row in blank {
        set.insert(*row);
    }
    set.encode()
}

fn list(rig: &Rig, name: &str) -> Result<Vec<u8>, Failure> {
    Ok(rig.sections(name, &["blanks"])?.pop().map_or_else(Vec::new, |held| held.1))
}

#[test]
fn a_file_lists_its_rows_of_zeros() -> Tested {
    let rig = Rig::new();
    let sound = unit(&mut Seeded::new(61), WIDTH);
    let rows = [vec![0.0; WIDTH], sound.clone(), sound.clone(), vec![0.0; WIDTH], sound];
    open(&rig, "mixed", &vectored(40, 16, &rows))?;
    assert_eq!(list(&rig, "mixed")?, listed(5, &[0, 3]));
    Ok(())
}

#[test]
fn a_file_without_a_row_of_zeros_holds_no_list_of_them() -> Tested {
    let rig = Rig::new();
    open(&rig, "sound", &vectored(0, 16, &[unit(&mut Seeded::new(62), WIDTH)]))?;
    assert_eq!(list(&rig, "sound"), Err(Failure::Damaged(PathBuf::from("sound"))));
    Ok(())
}

#[test]
fn a_part_names_the_rows_of_zeros_that_a_document_still_holds() -> Tested {
    let codes = vec![blanked(&mut Seeded::new(63), 700)];
    let zeros = zeros(&codes.concat());
    let halves = Stocking { sizes: &[700], cuts: &[300], width: 8, arrangement: Arrangement::Plain };
    let stock = stocked_with(halves, codes)?;
    let part = stock.parts.first().ok_or("part")?;
    assert_eq!(vectorless(part).collect::<Vec<u32>>(), zeros);
    let living: Vec<u32> = zeros.iter().copied().filter(|row| row % 2 == 1).collect();
    assert_eq!((zeros.len(), living.len()), (140, 70));
    assert_eq!(vectorless(&thinned(part, |row| row % 2 == 0)).collect::<Vec<u32>>(), living);
    Ok(())
}

#[test]
fn a_list_of_rows_of_zeros_that_does_not_fit_the_file_is_refused_as_damage() -> Tested {
    let rig = Rig::new();
    let sound = unit(&mut Seeded::new(64), WIDTH);
    open(&rig, "whole", &vectored(0, 16, &[vec![0.0; WIDTH], sound, vec![0.0; WIDTH]]))?;
    let mut held = rig.sections("whole", &["head", "bits", "codes", "blanks"])?;
    let (fitting, mut longer) = (listed(3, &[1]), listed(3, &[1]));
    longer.push(0);
    for (name, list) in [("kept", fitting), ("fewer", listed(2, &[1])), ("more", listed(4, &[1])), ("long", longer)] {
        held.last_mut().ok_or("blanks")?.1 = list;
        rig.written(name, &held)?;
        let refused = Vectors::open(rig.io(), Path::new(name), 1).err();
        assert_eq!(refused, (name != "kept").then(|| Failure::Damaged(PathBuf::from(name))), "{name}");
    }
    Ok(())
}
