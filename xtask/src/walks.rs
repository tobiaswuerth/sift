use std::iter::successors;
use std::mem::replace;

use crate::calls::{called, handed_text, parted};
use crate::drafts::Spoken;
use crate::inners::{Inner, ShellText, inners};
use crate::reserved::{GIT_ENVIRONMENT, GitWords, git_set, reserved};
use crate::scripts::{Scripted, read_script};
use crate::shell::{ShellStep, expansions, steps};
use crate::signs::Tongue;

const DEEPEST: usize = 8;
const SETTING: &[&str] = &["export", "set", "setx", "declare", "set-item", "si", "new-item", "ni"];
const SET_BY_CALL: &str = "setenvironmentvariable";
const GIT_PROGRAM: &str = "git";

pub enum Refused {
    Reserved(String),
    Unread,
}

#[derive(Default)]
pub struct Walk {
    depth: usize,
    nested: usize,
    git_set: bool,
    tongue: Tongue,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum WalkedFor {
    Commands,
    Substitutions,
}

fn sets_git(words: &[String], at: usize, name: &str, tongue: Tongue) -> bool {
    let leading = words.get(..at.saturating_add(1).min(words.len())).unwrap_or_default();
    let setting = SETTING.contains(&name) || words.iter().any(|word| word.to_lowercase().contains(SET_BY_CALL));
    git_set(leading, GitWords::Leading, tongue) || (setting && git_set(words, GitWords::OfSetter, tongue))
}

fn command_at(steps: &[ShellStep], at: Option<usize>) -> Option<&Spoken> {
    let ShellStep::Command(spoken) = steps.get(at?)? else { return None };
    Some(spoken)
}

fn handed_over(steps: &[ShellStep], spoken: &Spoken) -> Vec<String> {
    let pipeline = successors(command_at(steps, spoken.source), |before| command_at(steps, before.source));
    spoken.bodies.iter().cloned().chain(pipeline.flat_map(handed_text)).collect()
}

impl Walk {
    pub fn text(&mut self, script: &ShellText) -> Option<Refused> {
        let Some(steps) = steps(&script.text, script.tongue) else { return Some(Refused::Unread) };
        let outer = replace(&mut self.tongue, script.tongue);
        let refused = self.walk(&steps, WalkedFor::Commands);
        self.tongue = outer;
        refused
    }

    fn walk(&mut self, steps: &[ShellStep], sought: WalkedFor) -> Option<Refused> {
        let base = self.nested;
        steps.iter().find_map(|step| match step {
            ShellStep::Enter => {
                self.nested = self.nested.saturating_add(1);
                None
            }
            ShellStep::Leave => {
                self.nested = self.nested.saturating_sub(1);
                None
            }
            ShellStep::Command(_) if sought == WalkedFor::Substitutions && self.nested == base => None,
            ShellStep::Command(spoken) => self.command(steps, spoken),
        })
    }

    fn command(&mut self, steps: &[ShellStep], spoken: &Spoken) -> Option<Refused> {
        if spoken.unread {
            return Some(Refused::Unread);
        }
        let refused = self.call(&parted(&spoken.words), &handed_over(steps, spoken));
        refused.or_else(|| spoken.expanded.iter().find_map(|body| self.expanded(body)))
    }

    fn expanded(&mut self, body: &str) -> Option<Refused> {
        let Some(steps) = expansions(body) else { return Some(Refused::Unread) };
        self.deeper(|walk| walk.walk(&steps, WalkedFor::Substitutions))
    }

    fn deeper(&mut self, act: impl FnOnce(&mut Self) -> Option<Refused>) -> Option<Refused> {
        if self.depth >= DEEPEST {
            return Some(Refused::Unread);
        }
        self.depth = self.depth.saturating_add(1);
        let refused = act(self);
        self.depth = self.depth.saturating_sub(1);
        refused
    }

    fn call(&mut self, words: &[String], texts: &[String]) -> Option<Refused> {
        let Some(called) = called(words) else {
            self.git_set |= sets_git(words, words.len(), "", self.tongue);
            return None;
        };
        let name = called.name.as_str();
        self.git_set |= sets_git(words, called.at, name, self.tongue);
        if name == GIT_PROGRAM && self.git_set {
            return Some(Refused::Reserved(GIT_ENVIRONMENT.to_owned()));
        }
        let arguments = words.get(called.at.saturating_add(1)..).unwrap_or_default();
        let refused = reserved(name, arguments).map(Refused::Reserved);
        refused.or_else(|| inners(name, arguments, texts).iter().find_map(|inner| self.inner(name, inner)))
    }

    fn inner(&mut self, name: &str, inner: &Inner) -> Option<Refused> {
        self.deeper(|walk| match inner {
            Inner::Text(script) => walk.text(script),
            Inner::Run(words) => walk.call(words, &[]),
            Inner::Script(script) => walk.script(name, script),
            Inner::Hidden => Some(Refused::Unread),
        })
    }

    fn script(&mut self, name: &str, script: &str) -> Option<Refused> {
        let Scripted { commands, reserved } = read_script(name, script);
        let started = |said: &Vec<String>| match said.as_slice() {
            [text] => Inner::Text(ShellText { text: text.clone(), tongue: Tongue::Posix }),
            words => Inner::Run(words.to_vec()),
        };
        let refused = reserved.map(Refused::Reserved);
        refused.or_else(|| commands.iter().find_map(|said| self.inner(name, &started(said))))
    }
}
