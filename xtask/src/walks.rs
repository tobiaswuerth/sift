use std::iter::successors;

use crate::calls::{called, handed_text, listed};
use crate::drafts::Spoken;
use crate::grounds::{Extent, Grounds, Ruling};
use crate::inners::{Inner, ShellText, filled, inners};
use crate::outlets::outlets;
use crate::places::{ranged, spellings};
use crate::reserved::{GIT_ENVIRONMENT, git_setting, reserved};
use crate::scripts::{script_places, script_reserved, type_call};
use crate::shell::{ShellStep, steps};
use crate::standings::Standing;
use crate::writers::{Target, fed_by_pipe, targets};

const DEEPEST: usize = 8;
const SETTING: &[&str] = &["export", "set", "setx", "declare"];
const GIT_PROGRAM: &str = "git";

pub enum Refused {
    Gate(&'static str),
    Reserved(String),
    Outside(String),
    Unread,
}

#[derive(Default)]
struct Handing {
    places: Vec<String>,
    texts: Vec<String>,
}

pub struct Walk<'grounds> {
    grounds: &'grounds Grounds,
    depth: usize,
    standing: Standing,
    outer: Vec<Standing>,
    git_set: bool,
}

fn sets_git(words: &[String], at: usize, name: &str) -> bool {
    let set = words.iter().take(at.saturating_add(1)).any(|word| git_setting(word));
    set || (SETTING.contains(&name) && words.iter().any(|word| git_setting(word)))
}

fn command_at(steps: &[ShellStep], at: Option<usize>) -> Option<&Spoken> {
    let ShellStep::Command(spoken) = steps.get(at?)? else { return None };
    Some(spoken)
}

fn handing(steps: &[ShellStep], spoken: &Spoken) -> Handing {
    let pipeline: Vec<&Spoken> =
        successors(command_at(steps, spoken.source), |before| command_at(steps, before.source)).collect();
    let texts = pipeline.iter().flat_map(|before| handed_text(before));
    Handing {
        places: pipeline.iter().flat_map(|before| listed(before)).collect(),
        texts: spoken.bodies.iter().cloned().chain(texts).collect(),
    }
}

impl<'grounds> Walk<'grounds> {
    #[must_use]
    pub const fn new(grounds: &'grounds Grounds, standing: Standing) -> Self {
        Self { grounds, depth: 0, standing, outer: Vec::new(), git_set: false }
    }

    pub fn text(&mut self, script: &ShellText) -> Option<Refused> {
        let Some(steps) = steps(&script.text, script.tongue) else { return Some(Refused::Unread) };
        steps.iter().find_map(|step| match step {
            ShellStep::Enter => {
                self.outer.push(self.standing.clone());
                None
            }
            ShellStep::Leave => {
                self.standing = self.outer.pop()?;
                None
            }
            ShellStep::Command(spoken) => {
                let written: Vec<Target> = spoken.written.iter().map(|word| Target::alone(word)).collect();
                self.call(&spoken.words, &handing(&steps, spoken)).or_else(|| self.refused(&written))
            }
        })
    }

    fn call(&mut self, words: &[String], handing: &Handing) -> Option<Refused> {
        let Some(called) = called(words) else {
            self.git_set |= sets_git(words, words.len(), "");
            return None;
        };
        let name = called.name.as_str();
        self.git_set |= sets_git(words, called.at, name);
        if name == GIT_PROGRAM && self.git_set {
            return Some(Refused::Reserved(GIT_ENVIRONMENT.to_owned()));
        }
        let rest = words.get(called.at.saturating_add(1)..).unwrap_or_default();
        let arguments = if called.feeding { filled(rest, &handing.places) } else { rest.to_vec() };
        if let Some(what) = reserved(name, &arguments) {
            return Some(Refused::Reserved(what));
        }
        let fed: &[String] = if called.feeding || fed_by_pipe(name) { &handing.places } else { &[] };
        let written = [targets(name, &arguments, fed), outlets(name, &arguments, fed), type_call(words)].concat();
        let refused = self.refused(&written);
        self.standing.follow(self.grounds, name, &arguments);
        refused.or_else(|| inners(name, &arguments, &handing.texts).iter().find_map(|inner| self.inner(name, inner)))
    }

    fn inner(&mut self, name: &str, inner: &Inner) -> Option<Refused> {
        if self.depth >= DEEPEST {
            return Some(Refused::Unread);
        }
        self.depth = self.depth.saturating_add(1);
        let refused = match inner {
            Inner::Evaluated(script) => self.text(script),
            Inner::Started(script) => {
                let standing = self.standing.clone();
                let refused = self.text(script);
                self.standing = standing;
                refused
            }
            Inner::Run(words) => self.call(words, &Handing::default()),
            Inner::Script(script) => self.script(name, script),
            Inner::Hidden => Some(Refused::Unread),
        };
        self.depth = self.depth.saturating_sub(1);
        refused
    }

    fn script(&self, name: &str, script: &str) -> Option<Refused> {
        let held = || script_places(name, script).iter().find_map(|word| self.held(word, Extent::Alone));
        script_reserved(script).map(Refused::Reserved).or_else(held)
    }

    fn held(&self, word: &str, extent: Extent) -> Option<Refused> {
        match self.grounds.ruled(&self.standing.place(self.grounds, word)?, extent) {
            Ruling::Held(top) => Some(Refused::Gate(top)),
            Ruling::Free | Ruling::Outside => None,
        }
    }

    fn strays(&self, word: &str, extent: Extent) -> bool {
        let place = self.standing.told_place(self.grounds, word);
        place.is_some_and(|place| matches!(self.grounds.ruled(&place, extent), Ruling::Outside))
    }

    fn refused(&self, written: &[Target]) -> Option<Refused> {
        if written.iter().any(|target| ranged(&target.word)) {
            return Some(Refused::Unread);
        }
        written.iter().find_map(|target| {
            spellings(&target.place()).iter().find_map(|word| {
                let held = self.held(word, target.extent);
                let escaped = || self.held(&word.replace('\\', ""), target.extent);
                let outside = || self.strays(word, target.extent).then(|| Refused::Outside(target.word.clone()));
                held.or_else(escaped).or_else(outside)
            })
        })
    }
}
