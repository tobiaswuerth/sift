use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::blames::{FAULTS, HELD};
use crate::credits::{Credit, credit, credited};
use crate::files::replace;
use crate::grounds::{GIT_FOLDER, Grounds, pointed};
use crate::guard_folder::{GUARD_FOLDER, GuardFolder, MOMENT};
use crate::notes::{Caller, Note, reviewer_works};
use crate::posted::{GUARD_PROGRAM, PLACED_RECORD};
use crate::seal::SEALED;
use crate::stamp::STAMP;
use crate::states::{Change, Ground, Look, changes, key, parsed, taken, there, written};
use crate::turns::Clock;

const HASHES: &str = "hashes";
pub const PROOF: &str = "proof";
const GIT_WATCHED: &[&str] = &["config", "info/exclude", "info/private", "info/attributes", "hooks", STAMP];
const OWN_WATCHED: &[&str] = &[GUARD_PROGRAM, PLACED_RECORD, HELD, FAULTS];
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

fn goes(grounds: &Grounds, change: &Change) -> bool {
    let tree = grounds.trees.iter().find(|tree| key(tree) == change.ground);
    tree.is_some_and(|tree| !tree.join(GIT_FOLDER).exists())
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

    fn look(&self, grounds: &Grounds) -> io::Result<Look> {
        let file = self.folder.file(HASHES);
        let known = there(fs::read_to_string(&file))?.and_then(|text| parsed(&text)).unwrap_or_default();
        let taken = taken(&self.watched(grounds), &known)?;
        if taken.read > 0 {
            self.folder.alone(self.clock, || replace(&file, written(&taken.look).as_bytes()))?;
        }
        Ok(taken.look)
    }

    pub fn begin(&self, caller: Caller, id: &str) -> io::Result<()> {
        self.note(caller, id).write(&self.look(&self.grounds())?, self.clock)
    }

    pub fn end_of_reviewer(&self, id: &str) -> io::Result<()> {
        let own = |before: &Look| {
            let changed = changes(before, &self.look(&self.grounds())?);
            self.folder.alone(self.clock, || credit(self.folder, changed.into_iter().map(Credit::from).collect()))
        };
        ended(&self.note(Caller::Reviewer, id), own).map(|_done| ())
    }

    pub fn end_of_agent(&self, id: &str) -> io::Result<Vec<String>> {
        let faults = ended(&self.note(Caller::Agent, id), |before| self.unexplained(before))?;
        Ok(faults.unwrap_or_default().iter().map(Change::place).collect())
    }

    fn unexplained(&self, before: &Look) -> io::Result<Vec<Change>> {
        let since = self.clock.now();
        loop {
            let works = reviewer_works(self.folder)?;
            let grounds = self.grounds();
            let left = self.left(before, &grounds)?;
            let moving = works || left.iter().any(|change| goes(&grounds, change));
            if left.is_empty() || !moving || self.clock.now().saturating_sub(since) >= REVIEWERS_TIME {
                return Ok(left);
            }
            self.clock.rest(MOMENT);
        }
    }

    fn left(&self, before: &Look, grounds: &Grounds) -> io::Result<Vec<Change>> {
        let now = self.look(grounds)?;
        let mut left = changes(before, &now);
        if !left.is_empty() {
            let own = credited(self.folder)?;
            let main = grounds.trees.first().map_or_default(|main| key(main));
            let copied = |change: &Change| {
                let same = now.get(&main).and_then(|states| states.get(&change.path));
                change.came && change.ground != main && same.is_some_and(|held| held.hash == change.hash)
            };
            left.retain(|change| own.get(&change.place()) != Some(&change.hash) && !copied(change));
        }
        Ok(left)
    }
}
