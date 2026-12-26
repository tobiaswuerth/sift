use std::collections::{BTreeMap, BTreeSet};

use syn::visit::{self, Visit};
use syn::{File, Ident, ItemFn, ItemMod, ItemType, ItemUse, Path, Type, UseTree};

use crate::syntax::{Parsed, line};

const SEPARATOR: &str = "::";
const MOST_STEPS: usize = 64;

pub struct Imported {
    pub path: Vec<String>,
    pub alias: String,
    pub line: usize,
}

impl Imported {
    #[must_use]
    pub const fn glob(&self) -> bool {
        self.alias.is_empty()
    }
}

pub fn flatten(tree: &UseTree, prefix: &mut Vec<String>, into: &mut Vec<Imported>) {
    let joined = |head: &[String], last: &Ident| head.iter().cloned().chain([last.to_string()]).collect();
    match tree {
        UseTree::Path(path) => {
            let kept = prefix.len();
            prefix.push(path.ident.to_string());
            flatten(&path.tree, prefix, into);
            prefix.truncate(kept);
        }
        UseTree::Name(name) => {
            let at = line(name.ident.span());
            into.push(Imported { path: joined(prefix, &name.ident), alias: name.ident.to_string(), line: at });
        }
        UseTree::Rename(renamed) => {
            let at = line(renamed.ident.span());
            into.push(Imported { path: joined(prefix, &renamed.ident), alias: renamed.rename.to_string(), line: at });
        }
        UseTree::Glob(glob) => {
            into.push(Imported { path: prefix.clone(), alias: String::new(), line: line(glob.star_token.span) });
        }
        UseTree::Group(group) => group.items.iter().for_each(|item| flatten(item, prefix, into)),
    }
}

#[must_use]
pub fn imports(item: &ItemUse) -> Vec<Imported> {
    let mut found = Vec::new();
    flatten(&item.tree, &mut Vec::new(), &mut found);
    for imported in &mut found {
        if imported.path.last().is_some_and(|last| last == "self") {
            imported.path.pop();
        }
        if imported.alias == "self" {
            imported.alias = imported.path.last().cloned().unwrap_or_default();
        }
    }
    found
}

#[must_use]
pub fn segments(path: &Path) -> Vec<String> {
    path.segments.iter().map(|segment| segment.ident.to_string()).collect()
}

#[must_use]
pub fn canonical(path: &[String]) -> String {
    match path {
        [head, rest @ ..] if !rest.is_empty() && ["core", "alloc"].contains(&head.as_str()) => {
            format!("std{SEPARATOR}{}", rest.join(SEPARATOR))
        }
        _ => path.join(SEPARATOR),
    }
}

fn placed(path: &str) -> Vec<String> {
    let (home, inner) = if let Some((package, inner)) = path.split_once("/src/") {
        (package.strip_prefix("crates/").map_or_else(|| package.to_owned(), |name| format!("sift_{name}")), inner)
    } else if let Some((package, inner)) = path.split_once("/tests/suite/") {
        (format!("{package}/tests"), inner)
    } else {
        (path.to_owned(), "")
    };
    let parts = inner.trim_end_matches(".rs").split('/').filter(|part| !["", "lib", "main", "mod"].contains(part));
    std::iter::once(home).chain(parts.map(str::to_owned)).collect()
}

struct Renamed {
    place: Vec<String>,
    alias: String,
    path: Vec<String>,
}

#[derive(Default)]
struct Aliases {
    place: Vec<String>,
    within: usize,
    modules: BTreeSet<String>,
    named: Vec<Renamed>,
    local: Vec<Renamed>,
}

impl Aliases {
    fn read(file: &File, path: &str) -> Self {
        let mut aliases = Self { place: placed(path), ..Self::default() };
        aliases.modules.insert(aliases.place.join(SEPARATOR));
        aliases.visit_file(file);
        aliases
    }

    fn name(&mut self, alias: String, path: Vec<String>) {
        let place = self.place.clone();
        let into = if self.within == 0 { &mut self.named } else { &mut self.local };
        into.push(Renamed { place, alias, path });
    }
}

impl<'a> Visit<'a> for Aliases {
    fn visit_item_mod(&mut self, item: &'a ItemMod) {
        self.place.push(item.ident.to_string());
        self.modules.insert(self.place.join(SEPARATOR));
        visit::visit_item_mod(self, item);
        self.place.pop();
    }

    fn visit_item_fn(&mut self, item: &'a ItemFn) {
        self.within = self.within.saturating_add(1);
        visit::visit_item_fn(self, item);
        self.within = self.within.saturating_sub(1);
    }

    fn visit_item_use(&mut self, item: &'a ItemUse) {
        for imported in imports(item).into_iter().filter(|imported| !imported.glob()) {
            self.name(imported.alias, imported.path);
        }
    }

    fn visit_item_type(&mut self, item: &'a ItemType) {
        if let Type::Path(named) = item.ty.as_ref()
            && named.qself.is_none()
        {
            self.name(item.ident.to_string(), segments(&named.path));
        }
    }
}

#[derive(Default)]
pub struct Renames {
    homes: BTreeSet<String>,
    modules: BTreeSet<String>,
    named: BTreeMap<String, BTreeSet<Vec<String>>>,
}

impl Renames {
    #[must_use]
    pub fn of(parsed: &[Parsed<'_>]) -> Self {
        let (mut renames, mut read) = (Self::default(), Vec::new());
        for tree in parsed {
            let aliases = Aliases::read(&tree.file, &tree.source.path);
            renames.homes.extend(aliases.place.into_iter().take(1));
            renames.modules.extend(aliases.modules);
            read.extend(aliases.named);
        }
        for one in &read {
            renames.named.entry(joined(&one.place, &one.alias)).or_default();
        }
        for one in read {
            let target = renames.absolute(&one.place, &one.path);
            renames.named.entry(joined(&one.place, &one.alias)).or_default().insert(target);
        }
        renames
    }

    fn beside(&self, place: &[String]) -> BTreeSet<String> {
        let above = joined(place, "");
        let names = self.modules.iter().chain(self.named.keys()).filter_map(|name| name.strip_prefix(&above));
        names.filter(|name| !name.contains(SEPARATOR)).map(str::to_owned).collect()
    }

    fn absolute(&self, place: &[String], path: &[String]) -> Vec<String> {
        let here = path.first().is_some_and(|head| head == "self") && path.get(1).is_some_and(|next| next == "super");
        let path = path.get(usize::from(here)..).unwrap_or_default();
        let (head, rest) = (path.first().map_or("", String::as_str), path.iter().skip(1));
        let ups = path.iter().take_while(|segment| *segment == "super").count();
        let own = joined(place, head);
        match head {
            "crate" => place.iter().take(1).chain(rest).cloned().collect(),
            "self" => place.iter().chain(rest).cloned().collect(),
            "super" => {
                let above = place.len().saturating_sub(ups).max(1);
                place.iter().take(above).chain(path.iter().skip(ups)).cloned().collect()
            }
            _ if self.modules.contains(&own) || self.named.contains_key(&own) => {
                place.iter().chain(path).cloned().collect()
            }
            _ => path.to_vec(),
        }
    }

    fn step(&self, path: &[String]) -> Option<Vec<Vec<String>>> {
        let ends = 1..=path.len();
        ends.into_iter().find_map(|end| {
            let (head, rest) = path.split_at_checked(end)?;
            let targets = self.named.get(&head.join(SEPARATOR))?;
            Some(targets.iter().map(|target| target.iter().chain(rest).cloned().collect()).collect())
        })
    }

    fn followed(&self, path: Vec<String>) -> BTreeSet<Vec<String>> {
        let (mut pending, mut seen, mut ends) = (vec![path], BTreeSet::new(), BTreeSet::new());
        while let Some(reached) = pending.pop() {
            if seen.len() >= MOST_STEPS || !seen.insert(reached.clone()) {
                continue;
            }
            match self.step(&reached) {
                Some(next) => pending.extend(next),
                None => drop(ends.insert(reached)),
            }
        }
        ends
    }
}

fn joined(place: &[String], name: &str) -> String {
    format!("{}{SEPARATOR}{name}", place.join(SEPARATOR))
}

pub struct Resolver<'r> {
    renames: &'r Renames,
    place: Vec<String>,
    beside: BTreeSet<String>,
    local: BTreeMap<String, BTreeSet<Vec<String>>>,
}

impl<'r> Resolver<'r> {
    #[must_use]
    pub fn of(tree: &Parsed<'_>, renames: &'r Renames) -> Self {
        let aliases = Aliases::read(&tree.file, &tree.source.path);
        let mut local: BTreeMap<String, BTreeSet<Vec<String>>> = BTreeMap::new();
        for one in aliases.named.into_iter().chain(aliases.local) {
            local.entry(one.alias).or_default().insert(one.path);
        }
        let place = placed(&tree.source.path);
        Self { renames, beside: renames.beside(&place), place, local }
    }

    fn plain(&self, path: &[String]) -> bool {
        let leading = |head: &String| {
            let known =
                self.local.contains_key(head) || self.beside.contains(head) || self.renames.homes.contains(head);
            known || ["crate", "self", "super"].contains(&head.as_str())
        };
        !path.first().is_some_and(leading)
    }

    fn spelled(&self, path: Vec<String>, through: &[String]) -> Vec<Vec<String>> {
        let Some((head, rest)) = path.split_first() else { return Vec::new() };
        let targets = self.local.get(head).filter(|targets| !through.contains(head) && !targets.contains(&path));
        let Some(targets) = targets else { return vec![path] };
        let through = [through, std::slice::from_ref(head)].concat();
        targets.iter().flat_map(|target| self.spelled([target.as_slice(), rest].concat(), &through)).collect()
    }

    #[must_use]
    pub fn meant(&self, path: &[String]) -> Vec<String> {
        if self.plain(path) {
            return vec![canonical(path)];
        }
        let mut found = Vec::new();
        for spelled in self.spelled(path.to_vec(), &[]) {
            let absolute = self.renames.absolute(&self.place, &spelled);
            let ends = self.renames.followed(absolute.clone());
            if ends.is_empty() || ends.contains(&absolute) {
                found.push(canonical(&spelled));
            } else {
                found.extend(ends.iter().map(|end| canonical(end)));
            }
        }
        found
    }

    #[must_use]
    pub fn resolved(&self, path: &Path) -> Vec<String> {
        let spelled = segments(path);
        if path.leading_colon.is_some() { vec![canonical(&spelled)] } else { self.meant(&spelled) }
    }
}
