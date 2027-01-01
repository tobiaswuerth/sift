use std::io;
use std::path::PathBuf;
use std::sync::Arc;

use sift_core::time::Clock;
use sift_fetch::progress::Silent;
use sift_fetch::staged::MOST_PARTS;
use sift_fetch::transport::{Served, Transport};
use sift_fetch::unfetched::{Marred, Unfetched};
use sift_model::offered::Provided;
use sift_store::files::Files;
use sift_testkit::clock::Still;
use sift_testkit::memory::Memory;

use crate::fetching::Barred;
use crate::hostile::{Blow, Foldered, harmed, unharmed};
use crate::support::{Meddled, Stocked, Tried, address_of, broken_after, fetched, opens_at, replied, stocked};

const RUNS_UNTIL_SETTLED: usize = 3;
const JOINING_CHANGES: u64 = 2 * 256 + 4;
const JOINING_BLOWS: [u64; 8] = [0, 1, 257, 258, 259, 387, 514, 515];
const OTHER_HASH: &str = "0000000000000000000000000000000000000000000000000000000000000000";

#[derive(Clone, Copy, Debug)]
enum Unsettled {
    Kept,
    Lost,
}

struct Scene<'a> {
    stock: &'a Stocked,
    entry: Provided,
    base: &'a Foldered,
    placed: bool,
}

pub(crate) fn empty(stock: &Stocked) -> Foldered {
    let clock: Arc<dyn Clock> = Arc::<Still>::clone(&stock.clock);
    unharmed(Memory::from(clock))
}

fn run(scene: &Scene<'_>, files: &Foldered, server: &dyn Transport) -> Result<PathBuf, Unfetched> {
    fetched(&scene.stock.fetching_over(server, files), &scene.entry, &mut Silent)
}

fn amiss(scene: &Scene<'_>, files: &Foldered) -> Vec<String> {
    let place = scene.stock.packages.join(scene.entry.hash);
    let paths = files.memory.faults.paths();
    let inside = paths.iter().filter_map(|path| path.strip_prefix(&place).ok());
    let mut placed: Vec<String> = inside.map(|path| path.to_string_lossy().replace('\\', "/")).collect();
    placed.sort_unstable();
    let mut faults = Vec::new();
    if !placed.is_empty() && !opens_at(scene.stock, files, &place) {
        faults.push("what lies at the package's place does not open".to_owned());
    }
    if !placed.is_empty() && placed != scene.stock.names() {
        faults.push(format!("the package's place holds {placed:?}"));
    }
    faults
}

fn settled(scene: &Scene<'_>, files: &Foldered) -> Vec<String> {
    let place = scene.stock.packages.join(scene.entry.hash);
    let stage = scene.stock.staging.join(scene.entry.hash);
    let mismatched = |outcome: &Result<PathBuf, Unfetched>| {
        matches!(outcome, Err(Unfetched::Marred { how: Marred::Mismatched, .. }))
    };
    let mut faults = amiss(scene, files);
    let mut last = Err(Unfetched::Busy { label: "no run".to_owned() });
    for _ in 0..RUNS_UNTIL_SETTLED {
        last = run(scene, files, &scene.stock.depot);
        faults.extend(amiss(scene, files));
        if !scene.placed || !mismatched(&last) {
            break;
        }
    }
    let wanted = if scene.placed { last == Ok(place) } else { mismatched(&last) };
    if !wanted {
        faults.push(format!("the runs after it ended with {last:?}"));
    }
    let staged = files.memory.faults.paths().iter().filter(|path| path.starts_with(&stage)).count();
    if wanted && staged > 0 {
        faults.push(format!("{staged} files stay in staging after the package was placed or refused"));
    }
    faults
}

fn struck(scene: &Scene<'_>, blow: Blow, unsettled: Unsettled) -> Vec<String> {
    let memory = scene.base.memory.faults.restarted();
    if matches!(unsettled, Unsettled::Lost) {
        memory.faults.lose_unsettled_on_restart();
    }
    let hit = harmed(memory, blow);
    let first = run(scene, &hit, &scene.stock.depot);
    let after = unharmed(hit.memory.faults.restarted());
    let told = |fault: String| format!("{blow:?}, unsettled {unsettled:?}, after {first:?}: {fault}");
    settled(scene, &after).into_iter().map(told).collect()
}

fn faults_of(scene: &Scene<'_>, blow_at: fn(u64) -> Blow, unsettled: Unsettled) -> Vec<String> {
    let clean = unharmed(scene.base.memory.faults.restarted());
    let mut faults = settled(scene, &clean);
    let changes = clean.memory.faults.changes();
    faults.extend((0..changes).flat_map(|at| struck(scene, blow_at(at), unsettled)));
    faults
}

fn half_held(stock: &Stocked) -> Tried<Foldered> {
    let target = stock.largest()?;
    let bytes = stock.depot.bytes(target.name)?;
    let half = bytes.get(..bytes.len() / 2).ok_or("half a file")?.to_vec();
    let address = address_of(stock, &target);
    let cutting = Meddled::over(&stock.depot, move |asked| {
        (asked.address == address).then(|| Ok(broken_after(half.clone(), io::ErrorKind::ConnectionReset, "reset")))
    });
    let files = empty(stock);
    let scene = Scene { stock, entry: stock.entry(), base: &files, placed: true };
    let cut = run(&scene, &files, &cutting);
    if !matches!(cut, Err(Unfetched::Marred { how: Marred::Cut { .. }, .. })) {
        return Err(format!("the cut run gave {cut:?}").into());
    }
    Ok(files)
}

fn wrongly_held(stock: &Stocked) -> Tried<Foldered> {
    let target = stock.largest()?;
    let address = address_of(stock, &target);
    let lying = Meddled::over(&stock.depot, move |asked| {
        let wrong = broken_after(vec![0x55; 5], io::ErrorKind::ConnectionReset, "reset");
        let more = replied(Served::Part { from: asked.from }, vec![0x55; 3]);
        (asked.address == address).then(|| Ok(if asked.from == 0 { wrong } else { more }))
    });
    let files = empty(stock);
    let scene = Scene { stock, entry: stock.entry(), base: &files, placed: true };
    let held = [run(&scene, &files, &lying), run(&scene, &files, &lying)];
    if held.iter().any(Result::is_ok) {
        return Err("a lying server placed a package".into());
    }
    Ok(files)
}

fn going_on(blow_at: fn(u64) -> Blow, unsettled: Unsettled) -> Tried<Vec<String>> {
    let stock = stocked()?;
    let base = half_held(&stock)?;
    Ok(faults_of(&Scene { stock: &stock, entry: stock.entry(), base: &base, placed: true }, blow_at, unsettled))
}

#[test]
fn a_fetch_killed_at_any_write_while_it_goes_on_from_held_bytes_places_the_package_next_time() -> Tried<()> {
    assert_eq!(going_on(Blow::Crash, Unsettled::Kept)?, Vec::<String>::new());
    Ok(())
}

#[test]
fn a_fetch_killed_with_its_machine_at_any_write_while_it_goes_on_places_the_package_next_time() -> Tried<()> {
    assert_eq!(going_on(Blow::Crash, Unsettled::Lost)?, Vec::<String>::new());
    Ok(())
}

#[test]
fn a_fetch_refused_at_any_write_while_it_goes_on_from_held_bytes_places_the_package_next_time() -> Tried<()> {
    assert_eq!(going_on(Blow::Refuse, Unsettled::Kept)?, Vec::<String>::new());
    Ok(())
}

#[test]
fn a_fetch_refused_at_any_write_before_its_machine_stops_while_it_goes_on_places_the_package() -> Tried<()> {
    assert_eq!(going_on(Blow::Refuse, Unsettled::Lost)?, Vec::<String>::new());
    Ok(())
}

fn throwing_away(blow_at: fn(u64) -> Blow, unsettled: Unsettled) -> Tried<Vec<String>> {
    let stock = stocked()?;
    let base = wrongly_held(&stock)?;
    Ok(faults_of(&Scene { stock: &stock, entry: stock.entry(), base: &base, placed: true }, blow_at, unsettled))
}

#[test]
fn a_fetch_killed_at_any_write_while_it_throws_wrong_parts_away_ships_none_of_them() -> Tried<()> {
    assert_eq!(throwing_away(Blow::Crash, Unsettled::Kept)?, Vec::<String>::new());
    Ok(())
}

#[test]
fn a_fetch_killed_with_its_machine_at_any_write_while_it_throws_wrong_parts_away_ships_none() -> Tried<()> {
    assert_eq!(throwing_away(Blow::Crash, Unsettled::Lost)?, Vec::<String>::new());
    Ok(())
}

#[test]
fn a_fetch_refused_at_any_write_while_it_throws_wrong_parts_away_ships_none_of_them() -> Tried<()> {
    assert_eq!(throwing_away(Blow::Refuse, Unsettled::Kept)?, Vec::<String>::new());
    Ok(())
}

#[test]
fn a_fetch_refused_at_any_write_before_its_machine_stops_while_it_throws_parts_away_ships_none() -> Tried<()> {
    assert_eq!(throwing_away(Blow::Refuse, Unsettled::Lost)?, Vec::<String>::new());
    Ok(())
}

fn misnamed(blow_at: fn(u64) -> Blow, unsettled: Unsettled) -> Tried<Vec<String>> {
    let stock = stocked()?;
    let base = empty(&stock);
    let entry = Provided { hash: OTHER_HASH, ..stock.entry() };
    Ok(faults_of(&Scene { stock: &stock, entry, base: &base, placed: false }, blow_at, unsettled))
}

#[test]
fn a_package_whose_contents_do_not_give_its_name_never_lies_at_its_place_wherever_the_fetch_is_killed() -> Tried<()> {
    assert_eq!(misnamed(Blow::Crash, Unsettled::Kept)?, Vec::<String>::new());
    Ok(())
}

#[test]
fn a_misnamed_package_never_lies_at_its_place_wherever_the_fetch_and_its_machine_are_killed() -> Tried<()> {
    assert_eq!(misnamed(Blow::Crash, Unsettled::Lost)?, Vec::<String>::new());
    Ok(())
}

#[test]
fn a_package_whose_contents_do_not_give_its_name_never_lies_at_its_place_whichever_write_is_refused() -> Tried<()> {
    assert_eq!(misnamed(Blow::Refuse, Unsettled::Kept)?, Vec::<String>::new());
    Ok(())
}

#[test]
fn a_misnamed_package_never_lies_at_its_place_whichever_write_is_refused_before_its_machine_stops() -> Tried<()> {
    assert_eq!(misnamed(Blow::Refuse, Unsettled::Lost)?, Vec::<String>::new());
    Ok(())
}

#[test]
fn a_file_held_in_parts_needs_room_for_joining_it_and_the_fetch_says_so_before_it_starts() -> Tried<()> {
    let stock = stocked()?;
    let base = half_held(&stock)?;
    let target = stock.largest()?;
    let held = base.memory.length(&stock.stage().join(format!("{}.part0", target.name)))?;
    let staged = |name: &str| base.memory.length(&stock.stage().join(name)).is_ok();
    let arriving: u64 = stock.entry().files.iter().filter(|pin| !staged(pin.name)).map(|pin| pin.length).sum();
    let needed = arriving.saturating_sub(held).saturating_add(target.length);
    let fetch = |free: u64| {
        let little = Barred { inner: &base, shut: PathBuf::new(), free };
        fetched(&stock.fetching_over(&stock.depot, &little), &stock.entry(), &mut Silent)
    };
    let short = needed.saturating_sub(1);
    assert_eq!(fetch(short), Err(Unfetched::Cramped { folder: stock.staging.clone(), needed, free: short }));
    assert_eq!(fetch(needed), Ok(stock.place()));
    Ok(())
}

fn held_in_parts(stock: &Stocked) -> Tried<Foldered> {
    let target = stock.largest()?;
    let place = stock.stage().join(target.name);
    let base = empty(stock);
    for (number, byte) in stock.depot.bytes(target.name)?.iter().take(MOST_PARTS).enumerate() {
        base.memory.write(&stock.stage().join(format!("{}.part{number}", target.name)), &[*byte])?;
    }
    base.memory.settle(place.parent().ok_or("a file without a folder")?)?;
    Ok(base)
}

fn withheld(stock: &Stocked) -> Tried<Meddled<'_>> {
    let address = address_of(stock, &stock.largest()?);
    Ok(Meddled::over(&stock.depot, move |asked| {
        (asked.address == address).then(|| Ok(replied(Served::Refused(503), Vec::new())))
    }))
}

#[test]
fn a_machine_that_stops_before_the_package_is_placed_loses_none_of_its_files() -> Tried<()> {
    let stock = stocked()?;
    let files = empty(&stock);
    let scene = Scene { stock: &stock, entry: stock.entry(), base: &files, placed: true };
    assert_eq!(run(&scene, &files, &stock.depot), Ok(stock.place()));
    let last = files.memory.faults.changes().saturating_sub(1);
    let struck = harmed(empty(&stock).memory, Blow::Crash(last));
    struck.memory.faults.lose_unsettled_on_restart();
    assert!(matches!(run(&scene, &struck, &stock.depot), Err(Unfetched::Stored(_))));
    let after = unharmed(struck.memory.faults.restarted());
    let silent = Meddled::over(&stock.depot, |_asked| None);
    assert_eq!(run(&scene, &after, &silent), Ok(stock.place()));
    assert_eq!(silent.heard(), Vec::<String>::new());
    Ok(())
}

#[test]
fn a_package_that_was_placed_lies_there_after_the_machine_stopped() -> Tried<()> {
    let stock = stocked()?;
    let files = empty(&stock);
    let scene = Scene { stock: &stock, entry: stock.entry(), base: &files, placed: true };
    files.memory.faults.lose_unsettled_on_restart();
    assert_eq!(run(&scene, &files, &stock.depot), Ok(stock.place()));
    let after = unharmed(files.memory.faults.restarted());
    assert!(opens_at(&stock, &after, &stock.place()));
    let left = after.memory.faults.paths().into_iter().filter(|path| path.starts_with(stock.stage())).count();
    assert_eq!(left, 0);
    Ok(())
}

fn joining_changes(scene: &Scene<'_>) -> Tried<Vec<u64>> {
    let clean = unharmed(scene.base.memory.faults.restarted());
    if run(scene, &clean, &withheld(scene.stock)?).is_ok() {
        return Err("a withheld file was fetched".into());
    }
    let begun = clean.memory.faults.changes().checked_sub(JOINING_CHANGES).ok_or("the parts were not joined")?;
    Ok(JOINING_BLOWS.into_iter().map(|step| begun.saturating_add(step)).collect())
}

fn asked_after(scene: &Scene<'_>, blow: Blow, unsettled: Unsettled) -> Tried<Vec<String>> {
    let memory = scene.base.memory.faults.restarted();
    if matches!(unsettled, Unsettled::Lost) {
        memory.faults.lose_unsettled_on_restart();
    }
    let hit = harmed(memory, blow);
    let struck = run(scene, &hit, &withheld(scene.stock)?);
    let next = Meddled::over(&scene.stock.depot, |_| None);
    let outcome = run(scene, &unharmed(hit.memory.faults.restarted()), &next);
    if struck.is_ok() || outcome != Ok(scene.stock.place()) {
        return Err(format!("{blow:?}, {unsettled:?}: {struck:?}, then {outcome:?}").into());
    }
    let address = address_of(scene.stock, &scene.stock.largest()?);
    Ok(next.heard().into_iter().filter(|asked| asked.starts_with(&format!("{address}@"))).collect())
}

fn joined_without_loss(blow_at: fn(u64) -> Blow, unsettled: Unsettled) -> Tried<Vec<String>> {
    let stock = stocked()?;
    let base = held_in_parts(&stock)?;
    let scene = Scene { stock: &stock, entry: stock.entry(), base: &base, placed: true };
    let wanted = [format!("{}@{MOST_PARTS}", address_of(&stock, &stock.largest()?))];
    let mut lost = Vec::new();
    for at in joining_changes(&scene)? {
        let asked = asked_after(&scene, blow_at(at), unsettled)?;
        if asked != wanted {
            lost.push(format!("{:?}: {asked:?}", blow_at(at)));
        }
    }
    Ok(lost)
}

#[test]
fn a_fetch_killed_while_it_joins_parts_loses_none_of_the_bytes_held() -> Tried<()> {
    assert_eq!(joined_without_loss(Blow::Crash, Unsettled::Kept)?, Vec::<String>::new());
    Ok(())
}

#[test]
fn a_fetch_killed_by_a_machine_that_stops_while_it_joins_parts_loses_none_of_the_bytes_held() -> Tried<()> {
    assert_eq!(joined_without_loss(Blow::Crash, Unsettled::Lost)?, Vec::<String>::new());
    Ok(())
}

#[test]
fn a_fetch_refused_a_write_while_it_joins_parts_loses_none_of_the_bytes_held() -> Tried<()> {
    assert_eq!(joined_without_loss(Blow::Refuse, Unsettled::Kept)?, Vec::<String>::new());
    Ok(())
}

#[test]
fn a_fetch_refused_a_write_before_the_machine_stops_loses_none_of_the_bytes_held_while_joining() -> Tried<()> {
    assert_eq!(joined_without_loss(Blow::Refuse, Unsettled::Lost)?, Vec::<String>::new());
    Ok(())
}
