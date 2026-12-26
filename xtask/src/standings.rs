use crate::arguments::sorted;
use crate::grounds::Grounds;
use crate::places::{absolute, placed};
use crate::shell::{HERE, TOP_OF_TREE};

const HOME_FOLDER: &str = "~";
const HOME_FORMS: &[&str] = &["$home", "${home}", "$env:userprofile", "%userprofile%"];
const HERE_FORMS: &[&str] = &[HERE, "$pwd", "${pwd}", "%cd%"];
const NOWHERE: &[&str] = &["", "-", "/dev/null", "/dev/stdout", "/dev/stderr", "/dev/tty", "nul", "$null"];
const VARIABLES: &[char] = &['$', '%', '&', '@'];
const GOING_HOME: &[&str] = &["cd", "chdir"];
const GOING: &[&str] = &["cd", "chdir", "set-location", "sl", "pushd", "push-location"];
const PUSHING: &[&str] = &["pushd", "push-location"];
const RETURNING: &[&str] = &["popd", "pop-location"];
const BACK: &str = "-";

#[derive(Clone)]
pub struct Standing {
    root: String,
    here: Option<String>,
    before: Option<String>,
    left: Vec<Option<String>>,
    stayed: Option<String>,
}

fn behind<'word>(word: &'word str, forms: &[&str]) -> Option<&'word str> {
    let said = word.to_lowercase();
    let form = forms.iter().find(|form| said.starts_with(**form))?;
    word.get(form.len()..)
}

#[must_use]
pub fn moves(name: &str) -> bool {
    GOING.contains(&name) || RETURNING.contains(&name)
}

impl Standing {
    #[must_use]
    pub const fn new(root: String, here: Option<String>) -> Self {
        Self { root, here, before: None, left: Vec::new(), stayed: None }
    }

    fn told(&self, word: &str) -> bool {
        self.here.is_some() || absolute(word) || behind(word, HOME_FORMS).is_some()
    }

    #[must_use]
    pub fn place(&self, grounds: &Grounds, word: &str) -> Option<String> {
        let here = self.here.as_ref().unwrap_or(&self.root);
        if let Some(rest) = behind(word, HOME_FORMS) {
            return Some(format!("{HOME_FOLDER}{rest}"));
        }
        if let Some(rest) = behind(word, HERE_FORMS) {
            return Some(placed(here, &format!(".{rest}")));
        }
        if let Some(rest) = behind(word, &[TOP_OF_TREE]) {
            return grounds.tree(here).map(|tree| placed(&tree, &format!(".{rest}")));
        }
        let hidden = NOWHERE.contains(&word.to_lowercase().as_str()) || word.starts_with(VARIABLES);
        (!hidden).then(|| placed(here, word))
    }

    #[must_use]
    pub fn told_place(&self, grounds: &Grounds, word: &str) -> Option<String> {
        self.place(grounds, word).filter(|_| self.told(word))
    }

    #[must_use]
    pub fn doubted(&self, word: &str) -> Option<String> {
        let relative = !absolute(word) && [HOME_FORMS, HERE_FORMS].iter().all(|forms| behind(word, forms).is_none());
        let named = relative && !NOWHERE.contains(&word.to_lowercase().as_str()) && !word.starts_with(VARIABLES);
        self.stayed.as_ref().filter(|_| named).map(|stayed| placed(stayed, word))
    }

    pub fn follow(&mut self, grounds: &Grounds, name: &str, arguments: &[String]) {
        if RETURNING.contains(&name) {
            self.here = self.left.pop().unwrap_or_else(|| self.here.clone());
        }
        let home = GOING_HOME.contains(&name).then(|| HOME_FOLDER.to_owned());
        let named = sorted(name, arguments, &[]).plain.pop().or(home);
        let Some(to) = named.filter(|_| GOING.contains(&name)) else { return };
        let next = if to == BACK { self.before.take() } else { self.told_place(grounds, &to) };
        if PUSHING.contains(&name) {
            self.left.push(self.here.clone());
        }
        let missing = next.as_ref().is_some_and(|place| !grounds.lies(place));
        let from = self.stayed.take().or_else(|| self.here.clone()).unwrap_or_else(|| self.root.clone());
        self.stayed = missing.then_some(from);
        self.before = std::mem::replace(&mut self.here, next);
    }
}
