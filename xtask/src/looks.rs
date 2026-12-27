use std::collections::BTreeSet;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::blames::{FAULTS, HELD};
use crate::credits::{Credit, Excuses, credit, credited};
use crate::files::replace;
use crate::grounds::{GIT_FOLDER, Grounds, pointed, worktree};
use crate::guard_folder::{GUARD_FOLDER, GuardFolder, MOMENT};
use crate::notes::{Caller, NOTE_GONE, Note, reviewer_works};
use crate::places::beneath;
use crate::posted::{GUARD_PROGRAM, PLACED_RECORD};
use crate::seal::SEALED;
use crate::stamp::STAMP;
use crate::states::{Change, Ground, Look, Taken, changes, key, parsed, place_of, taken, written};
use crate::turns::Clock;

const HASHES: &str = "hashes";
pub const PROOF: &str = "proof";
const GIT_WATCHED: &[&str] = &[
    "HEAD",
    "config",
    "config.worktree",
    "shallow",
    "info/exclude",
    "info/private",
    "info/attributes",
    "info/grafts",
    "hooks",
    STAMP,
];
const OWN_WATCHED: &[&str] = &[GUARD_PROGRAM, PLACED_RECORD, HELD, FAULTS];
const SHORT_LIVED: &[io::ErrorKind] = &[io::ErrorKind::PermissionDenied, io::ErrorKind::ResourceBusy];
const GIT_INDEX: &str = "index";
pub const REVIEWERS_TIME: Duration = Duration::from_secs(2);

pub struct Looks<'a> {
    pub root: &'a Path,
    pub temp: PathBuf,
    pub folder: &'a GuardFolder,
    pub clock: &'a dyn Clock,
}

fn registered(tree: &Path) -> Option<PathBuf> {
    let own = tree.join(pointed(&tree.join(GIT_FOLDER)).ok()?);
    own.is_dir().then_some(own)
}

fn half_made(tree: &Path) -> bool {
    registered(tree).is_some_and(|own| !own.join(GIT_INDEX).is_file())
}

fn gone(grounds: &Grounds) -> BTreeSet<String> {
    grounds.trees.iter().filter(|tree| !tree.join(GIT_FOLDER).exists()).map(|tree| key(tree)).collect()
}

fn lent(grounds: &Grounds, stand: &str) -> BTreeSet<String> {
    let main = grounds.trees.first().map_or_default(|main| key(main));
    let stand = key(Path::new(stand));
    let mut found = BTreeSet::new();
    for tree in &grounds.trees {
        let place = key(tree);
        let stood = beneath(&stand, &place).is_some();
        if !stood && beneath(&place, &main).is_some_and(|inner| worktree(&inner)) {
            found.extend(registered(tree).map(|own| key(&own)));
            found.insert(place);
        }
    }
    found
}

fn names(files: &[String], change: &Change) -> bool {
    let place = change.place();
    files.iter().any(|file| beneath(&place_of(Path::new(file)), &place).is_some_and(|below| below.is_empty()))
}

pub struct Ended<'a> {
    pub id: &'a str,
    pub stand: &'a str,
    pub files: Option<&'a [String]>,
}

struct Left {
    changes: Vec<Change>,
    moving: bool,
}

fn ended<T>(note: &Note<'_>, judge: impl FnOnce(&Look) -> io::Result<T>) -> io::Result<Option<T>> {
    let judged = note.read().and_then(|before| before.as_ref().map(judge).transpose());
    note.remove()?;
    judged
}

impl Looks<'_> {
    const fn note<'note>(&'note self, caller: Caller, id: &'note str) -> Note<'note> {
        Note { folder: self.folder, caller, id }
    }

    #[must_use]
    pub fn grounds(&self) -> Grounds {
        Grounds::read(self.root, self.temp.clone())
    }

    fn watched(&self, grounds: &Grounds) -> Vec<Ground> {
        let tops: Vec<String> = SEALED.iter().chain(&[PROOF]).map(|top| (*top).to_owned()).collect();
        let own = OWN_WATCHED.iter().map(|name| format!("{GUARD_FOLDER}/{name}"));
        let shared = GIT_WATCHED.iter().map(|top| (*top).to_owned()).chain(own).collect();
        let whole: Vec<&PathBuf> = grounds.trees.iter().filter(|tree| !half_made(tree)).collect();
        let stamps = whole.iter().filter_map(|tree| registered(tree));
        let stamps = stamps.map(|top| Ground { top, watched: vec![STAMP.to_owned()] });
        let trees = whole.iter().map(|tree| Ground { top: (*tree).clone(), watched: tops.clone() });
        trees.chain(stamps).chain([Ground { top: self.folder.git.clone(), watched: shared }]).collect()
    }

    fn settled(&self, grounds: &Grounds, known: &Look) -> io::Result<Taken> {
        let since = self.clock.now();
        loop {
            let taken = taken(&self.watched(grounds), known);
            let going = taken.as_ref().is_err_and(|error| SHORT_LIVED.contains(&error.kind()));
            if !going || self.clock.now().saturating_sub(since) >= REVIEWERS_TIME {
                return taken;
            }
            self.clock.rest(MOMENT);
        }
    }

    fn look(&self, grounds: &Grounds) -> io::Result<Look> {
        let kept = self.folder.read(HASHES)?.and_then(|bytes| String::from_utf8(bytes).ok());
        let known = kept.and_then(|text| parsed(&text)).unwrap_or_default();
        let taken = self.settled(grounds, &known)?;
        if taken.read > 0 {
            self.folder.alone(self.clock, || replace(&self.folder.file(HASHES), written(&taken.look).as_bytes()))?;
        }
        Ok(taken.look)
    }

    pub fn begin(&self, caller: Caller, id: &str) -> io::Result<()> {
        self.note(caller, id).write(&self.look(&self.grounds())?, self.clock)
    }

    pub fn end_of_reviewer(&self, call: &Ended<'_>) -> io::Result<()> {
        let own = |before: &Look| {
            let grounds = self.grounds();
            let mut changed = changes(before, &self.look(&grounds)?);
            let lent = lent(&grounds, call.stand);
            changed.retain(|change| call.files.is_none_or(|files| names(files, change)));
            let beside = |change: &Change| call.files.is_none() && !change.lost() && lent.contains(&change.ground);
            let (theirs, own): (Vec<Change>, Vec<Change>) = changed.into_iter().partition(beside);
            let theirs = theirs.into_iter().map(|change| Credit::of(change, Excuses::AllButItsAgent));
            let credits = own.into_iter().map(Credit::from).chain(theirs).collect();
            self.folder.alone(self.clock, || credit(self.folder, credits))
        };
        ended(&self.note(Caller::Reviewer, call.id), own).map(|_done| ())
    }

    pub fn end_of_agent(&self, id: &str, stand: &str) -> io::Result<Vec<String>> {
        let faults = ended(&self.note(Caller::Agent, id), |before| self.unexplained(before, stand))?;
        let faults = faults.ok_or_else(|| io::Error::other(NOTE_GONE))?;
        Ok(faults.iter().map(Change::place).collect())
    }

    fn unexplained(&self, before: &Look, stand: &str) -> io::Result<Vec<Change>> {
        let since = self.clock.now();
        loop {
            let Left { changes, moving } = self.left(before, stand)?;
            if changes.is_empty() || !moving || self.clock.now().saturating_sub(since) >= REVIEWERS_TIME {
                return Ok(changes);
            }
            self.clock.rest(MOMENT);
        }
    }

    fn left(&self, before: &Look, stand: &str) -> io::Result<Left> {
        let known = credited(self.folder)?;
        let grounds = self.grounds();
        let now = self.look(&grounds)?;
        let works = reviewer_works(self.folder)?;
        let own = credited(self.folder)?;
        let (gone, lent) = (gone(&grounds), lent(&grounds, stand));
        let main = grounds.trees.first().map_or_default(|main| key(main));
        let copied = |change: &Change| {
            let same = now.get(&main).and_then(|states| states.get(&change.path));
            change.came && change.ground != main && same.is_some_and(|held| held.hash == change.hash)
        };
        let removed =
            |change: &Change| change.lost() && (gone.contains(&change.ground) || lent.contains(&change.ground));
        let excused = |change: &Change| {
            let own = own.get(&change.place()).filter(|credit| credit.hash == change.hash);
            own.is_some_and(|credit| credit.excuses == Excuses::Everybody || lent.contains(&change.ground))
        };
        let mut found = changes(before, &now);
        found.retain(|change| !excused(change) && !copied(change) && !removed(change));
        let moving = works || own != known || found.iter().any(|change| gone.contains(&change.ground));
        Ok(Left { changes: found, moving })
    }
}
