use std::collections::BTreeMap;
use std::iter::successors;

use crate::calls::{Invoked, called, fed_mark, handed_text, listed, naming, parted};
use crate::drafts::Spoken;
use crate::grounds::{Extent, Grounds, Ruling};
use crate::inners::{Inner, ShellText, filled, inners};
use crate::outlets::outlets;
use crate::places::{ranged, spellings};
use crate::reserved::{GIT_ENVIRONMENT, GitWords, git_set, reserved};
use crate::scripts::{Scripted, read_script};
use crate::shell::{ShellStep, expansions, steps, unknown};
use crate::signs::Tongue;
use crate::standings::{Standing, moves};
use crate::typed::type_call;
use crate::writers::{HERE_FOLDER, Target, fed_by_pipe, targets};

const DEEPEST: usize = 8;
const SETTING: &[&str] = &["export", "set", "setx", "declare", "set-item", "si", "new-item", "ni"];
const SET_BY_CALL: &str = "setenvironmentvariable";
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
    lists: BTreeMap<String, Vec<String>>,
    chained: bool,
}

pub struct Walk<'grounds> {
    grounds: &'grounds Grounds,
    depth: usize,
    standing: Standing,
    outer: Vec<Standing>,
    git_set: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum WalkedFor {
    Commands,
    Substitutions,
}

fn sets_git(words: &[String], at: usize, name: &str) -> bool {
    let leading = words.get(..at.saturating_add(1).min(words.len())).unwrap_or_default();
    let setting = SETTING.contains(&name) || words.iter().any(|word| word.to_lowercase().contains(SET_BY_CALL));
    git_set(leading, GitWords::Leading) || (setting && git_set(words, GitWords::OfSetter))
}

fn command_at(steps: &[ShellStep], at: Option<usize>) -> Option<&Spoken> {
    let ShellStep::Command(spoken) = steps.get(at?)? else { return None };
    Some(spoken)
}

fn named_within(steps: &[ShellStep], word: &str) -> Option<Vec<String>> {
    let within = steps.get(unknown(word)?)?.iter().filter_map(|step| match step {
        ShellStep::Command(spoken) => Some(spoken),
        ShellStep::Enter | ShellStep::Leave => None,
    });
    Some(within.flat_map(naming).collect()).filter(|places: &Vec<String>| !places.is_empty())
}

fn handing(steps: &[ShellStep], spoken: &Spoken) -> Handing {
    let pipeline: Vec<&Spoken> =
        successors(command_at(steps, spoken.source), |before| command_at(steps, before.source)).collect();
    let texts = pipeline.iter().flat_map(|before| handed_text(before));
    let mut lists = BTreeMap::new();
    for word in &spoken.words {
        lists.extend(named_within(steps, word).map(|places| (word.clone(), places)));
    }
    Handing {
        places: pipeline.iter().flat_map(|before| listed(before)).collect(),
        texts: spoken.bodies.iter().cloned().chain(texts).collect(),
        lists,
        chained: spoken.chained,
    }
}

impl Handing {
    fn arguments(&self, words: &[String], called: &Invoked) -> Vec<String> {
        let rest = words.get(called.at.saturating_add(1)..).unwrap_or_default();
        let named = |word: &String| self.lists.get(word).cloned().unwrap_or_else(|| vec![word.clone()]);
        let rest: Vec<String> = rest.iter().flat_map(named).collect();
        let leading = words.get(..called.at).unwrap_or_default();
        if called.feeding { filled(&rest, &self.places, &fed_mark(leading)) } else { rest }
    }
}

impl<'grounds> Walk<'grounds> {
    #[must_use]
    pub const fn new(grounds: &'grounds Grounds, standing: Standing) -> Self {
        Self { grounds, depth: 0, standing, outer: Vec::new(), git_set: false }
    }

    const fn footing(&self) -> Footing<'_> {
        Footing { grounds: self.grounds, standing: &self.standing, chained: false }
    }

    pub fn text(&mut self, script: &ShellText) -> Option<Refused> {
        let Some(steps) = steps(&script.text, script.tongue) else { return Some(Refused::Unread) };
        self.walk(&steps, WalkedFor::Commands)
    }

    fn walk(&mut self, steps: &[ShellStep], sought: WalkedFor) -> Option<Refused> {
        let base = self.outer.len();
        steps.iter().find_map(|step| match step {
            ShellStep::Enter => {
                self.outer.push(self.standing.clone());
                None
            }
            ShellStep::Leave => {
                self.standing = self.outer.pop()?;
                None
            }
            ShellStep::Command(_) if sought == WalkedFor::Substitutions && self.outer.len() == base => None,
            ShellStep::Command(spoken) => self.command(steps, spoken),
        })
    }

    fn command(&mut self, steps: &[ShellStep], spoken: &Spoken) -> Option<Refused> {
        let handing = handing(steps, spoken);
        let written: Vec<Target> = spoken.written.iter().map(|word| Target::alone(word)).collect();
        let refused = self
            .call(&parted(&spoken.words), &handing)
            .or_else(|| Footing { chained: spoken.chained, ..self.footing() }.refused(&written));
        refused.or_else(|| spoken.expanded.iter().find_map(|body| self.expanded(body)))
    }

    fn expanded(&mut self, body: &str) -> Option<Refused> {
        let Some(steps) = expansions(body).filter(|_| self.depth < DEEPEST) else { return Some(Refused::Unread) };
        self.depth = self.depth.saturating_add(1);
        let refused = self.walk(&steps, WalkedFor::Substitutions);
        self.depth = self.depth.saturating_sub(1);
        refused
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
        let arguments = handing.arguments(words, &called);
        if called.moved || (moves(name) && arguments.iter().any(|word| ranged(word))) {
            return Some(Refused::Unread);
        }
        if let Some(what) = reserved(name, &arguments) {
            return Some(Refused::Reserved(what));
        }
        let fed: &[String] = if called.feeding || fed_by_pipe(name) { &handing.places } else { &[] };
        let written = [targets(name, &arguments, fed), outlets(name, &arguments, fed), type_call(words)].concat();
        let refused = Footing { chained: handing.chained, ..self.footing() }.refused(&written);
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

    fn script(&mut self, name: &str, script: &str) -> Option<Refused> {
        let Scripted { places, commands, reserved, walked } = read_script(name, script);
        let whole = walked.then(|| HERE_FOLDER.to_owned());
        let held = reserved
            .map(Refused::Reserved)
            .or_else(|| places.iter().find_map(|word| self.footing().held(word, Extent::Alone)))
            .or_else(|| whole.and_then(|here| self.footing().held(&here, Extent::Whole)));
        let started = |said: &Vec<String>| match said.as_slice() {
            [text] => Inner::Started(ShellText { text: text.clone(), tongue: Tongue::Posix }),
            words => Inner::Run(words.to_vec()),
        };
        held.or_else(|| commands.iter().find_map(|said| self.inner(name, &started(said))))
    }
}

struct Footing<'walk> {
    grounds: &'walk Grounds,
    standing: &'walk Standing,
    chained: bool,
}

impl Footing<'_> {
    fn gated(&self, place: &str, extent: Extent) -> Option<Refused> {
        match self.grounds.ruled(place, extent) {
            Ruling::Held(top) => Some(Refused::Gate(top)),
            Ruling::Free | Ruling::Outside => None,
        }
    }

    fn held(&self, word: &str, extent: Extent) -> Option<Refused> {
        self.gated(&self.standing.place(self.grounds, word)?, extent)
    }

    fn strays(&self, word: &str, extent: Extent) -> bool {
        let place = self.standing.told_place(self.grounds, word);
        place.is_some_and(|place| matches!(self.grounds.ruled(&place, extent), Ruling::Outside))
    }

    fn judged(&self, target: &Target, word: &str) -> Option<Refused> {
        let held = self.held(word, target.extent);
        let escaped = || self.held(&word.replace('\\', ""), target.extent);
        let stayed = || self.standing.doubted(word).filter(|_| !self.chained);
        let doubted = || stayed().and_then(|place| self.gated(&place, target.extent));
        let outside = || self.strays(word, target.extent).then(|| Refused::Outside(target.word.clone()));
        held.or_else(escaped).or_else(doubted).or_else(outside)
    }

    fn refused(&self, written: &[Target]) -> Option<Refused> {
        if written.iter().any(|target| ranged(&target.place())) {
            return Some(Refused::Unread);
        }
        written.iter().find_map(|target| spellings(&target.place()).iter().find_map(|word| self.judged(target, word)))
    }
}
