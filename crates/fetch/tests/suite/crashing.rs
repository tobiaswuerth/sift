use std::io;
use std::path::PathBuf;
use std::sync::Arc;

use sift_core::time::Clock;
use sift_fetch::fetch::fetched;
use sift_fetch::progress::Silent;
use sift_fetch::transport::{Served, Transport};
use sift_fetch::unfetched::{Marred, Unfetched};
use sift_model::offered::Provided;
use sift_store::files::Files;
use sift_testkit::clock::Still;
use sift_testkit::memory::Memory;

use crate::fetching::Barred;
use crate::hostile::{Blow, Foldered, harmed, unharmed};
use crate::support::{Meddled, Stocked, Tried, address_of, broken_after, opens_at, replied, stocked};

const RUNS_UNTIL_SETTLED: usize = 3;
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

fn empty(stock: &Stocked) -> Foldered {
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
    let mut last = Err(Unfetched::Busy { package: "no run".to_owned() });
    for _ in 0..RUNS_UNTIL_SETTLED {
        last = run(scene, files, &scene.stock.depot);
        faults.extend(amiss(scene, files));
        if !mismatched(&last) {
            break;
        }
    }
    let wanted = if scene.placed { last == Ok(place) } else { mismatched(&last) };
    if !wanted {
        faults.push(format!("the runs after it ended with {last:?}"));
    }
    let staged = files.memory.faults.paths().iter().filter(|path| path.starts_with(&stage)).count();
    if last.is_ok() && staged > 0 {
        faults.push(format!("{staged} files stay in staging after the package was placed"));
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

fn faults_of(scene: &Scene<'_>) -> Vec<String> {
    let clean = unharmed(scene.base.memory.faults.restarted());
    let mut faults = settled(scene, &clean);
    let changes = clean.memory.faults.changes();
    let blows = (0..changes).flat_map(|at| [Blow::Crash(at), Blow::Refuse(at)]);
    let each = |blow| [Unsettled::Kept, Unsettled::Lost].map(|unsettled| struck(scene, blow, unsettled));
    faults.extend(blows.flat_map(each).flatten());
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

#[test]
fn a_fetch_killed_or_refused_at_any_write_while_it_goes_on_from_held_bytes_places_the_package_next_time() -> Tried<()> {
    let stock = stocked()?;
    let base = half_held(&stock)?;
    assert_eq!(
        faults_of(&Scene { stock: &stock, entry: stock.entry(), base: &base, placed: true }),
        Vec::<String>::new()
    );
    Ok(())
}

#[test]
fn a_fetch_killed_or_refused_at_any_write_while_it_throws_wrong_parts_away_ships_none_of_them() -> Tried<()> {
    let stock = stocked()?;
    let base = wrongly_held(&stock)?;
    assert_eq!(
        faults_of(&Scene { stock: &stock, entry: stock.entry(), base: &base, placed: true }),
        Vec::<String>::new()
    );
    Ok(())
}

#[test]
fn a_package_whose_contents_do_not_give_its_name_never_lies_at_its_place_wherever_the_fetch_is_killed() -> Tried<()> {
    let stock = stocked()?;
    let base = empty(&stock);
    let entry = Provided { hash: OTHER_HASH, ..stock.entry() };
    assert_eq!(faults_of(&Scene { stock: &stock, entry, base: &base, placed: false }), Vec::<String>::new());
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
