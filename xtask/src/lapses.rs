use std::collections::{BTreeMap, BTreeSet};

use crate::allowed::Allowed;
use crate::pieces::{Form, Member, Piece, Visible, pieces};
use crate::seal::hashed;
use crate::sources::Source;
use crate::syntax::Parsed;

pub const LAPSED: &str = "speaks of code that changed: read its reason against the code as it is now, and where it no \
                          longer holds, mend the code or the reason first; then the reviewer, to whom a \
                          sub-agent reports it, runs `cargo xtask seal` with the entry's hash set to";
pub const GONE: &str = "speaks of a place that holds no code: remove the entry, or name the place as it is now";
pub const UNHELD: &str = "has a reason that names what no crate holds, so correct the reason:";
const CALL: &str = "()";
const TICK: char = '`';
const CRATE_ROOTS: &[&str] = &["src/lib.rs", "src/main.rs"];

pub struct List<'a> {
    pub file: &'a str,
    pub entries: &'a [Allowed],
}

struct Basis<'p> {
    texts: BTreeSet<&'p str>,
    unheld: Vec<String>,
}

struct Code<'p> {
    places: BTreeMap<&'p str, Vec<&'p Piece<'p>>>,
    named: BTreeMap<&'p str, Vec<&'p Piece<'p>>>,
}

fn last(name: &str) -> &str {
    name.rsplit("::").next().unwrap_or(name)
}

fn below(root: &Source, source: &Source) -> bool {
    let inside = root.path.strip_suffix(".rs").and_then(|folder| source.path.strip_prefix(folder));
    CRATE_ROOTS.contains(&root.within()) || inside.is_some_and(|rest| rest == ".rs" || rest.starts_with('/'))
}

fn constants(reason: &str) -> impl Iterator<Item = &str> {
    let capital = |letter: char| letter.is_ascii_uppercase() || letter.is_ascii_digit() || letter == '_';
    let words = reason.split(|letter: char| !(letter.is_alphanumeric() || letter == '_'));
    words.filter(move |word| word.starts_with(|letter: char| letter.is_ascii_uppercase()) && word.chars().all(capital))
}

fn calls(reason: &str) -> Vec<&str> {
    let mut parts: Vec<&str> = reason.split(CALL).collect();
    parts.pop();
    let named = |letter: char| letter.is_alphanumeric() || letter == '_' || letter == ':';
    parts.into_iter().filter_map(|part| part.rsplit(|letter: char| !named(letter)).next()).collect()
}

fn ticked(reason: &str) -> impl Iterator<Item = &str> {
    let named = |word: &&str| {
        !word.is_empty() && word.chars().all(|letter| letter.is_alphanumeric() || letter == '_' || letter == ':')
    };
    reason.split(TICK).skip(1).step_by(2).filter(named)
}

impl<'p> Code<'p> {
    fn of(pieces: &'p [Piece<'p>]) -> Self {
        let mut code = Self { places: BTreeMap::new(), named: BTreeMap::new() };
        for piece in pieces {
            code.places.entry(piece.place.as_str()).or_default().push(piece);
            code.named.entry(last(&piece.name)).or_default().push(piece);
        }
        code
    }

    fn nearest(&self, form: Form, word: &str, from: &Source) -> Vec<&'p Piece<'p>> {
        let whole = format!("::{word}");
        let fits = |piece: &&&Piece<'_>| {
            piece.form == form && piece.product() && (piece.name == word || piece.name.ends_with(&whole))
        };
        let held = self.named.get(last(word)).into_iter().flatten().filter(fits).copied();
        let (near, far): (Vec<_>, Vec<_>) = held.partition(|piece| piece.source.package() == from.package());
        if near.is_empty() { far } else { near }
    }

    fn users(&self, word: &str, from: &Source) -> Vec<&'p Piece<'p>> {
        let uses = |piece: &&&Piece<'_>| piece.form == Form::Function && piece.product() && piece.words.contains(word);
        let held = self.places.values().flatten().filter(uses).copied();
        let (near, far): (Vec<_>, Vec<_>) = held.partition(|piece| piece.source.package() == from.package());
        if near.is_empty() { far } else { near }
    }

    fn sees(&self, piece: &Piece<'_>, shape: &Piece<'_>, member: &Member) -> bool {
        let near = piece.source.package() == shape.source.package();
        match member.visible {
            Visible::Module => near && below(shape.source, piece.source),
            Visible::Crate => near,
            Visible::Everywhere => {
                let files = self.places.get(piece.source.path.as_str()).into_iter().flatten();
                near || files.into_iter().any(|file| file.words.contains(shape.name.as_str()))
            }
        }
    }

    fn keepers(&self, shape: &Piece<'_>, kind: &str) -> Vec<&'p Piece<'p>> {
        let Some(member) = shape.members.iter().find(|member| member.name == kind) else { return Vec::new() };
        let touches = |piece: &Piece<'_>| member.forms.iter().any(|form| piece.touched.contains(form));
        let keeps = |piece: &&&Piece<'_>| match piece.form {
            Form::Shape => piece.place == shape.place,
            Form::Methods => piece.name == shape.name && piece.source.package() == shape.source.package(),
            Form::Function => touches(piece) && piece.product() && self.sees(piece, shape, member),
            Form::File | Form::Constant => false,
        };
        self.places.values().flatten().filter(keeps).copied().collect()
    }

    fn basis(&self, entry: &Allowed) -> Option<Basis<'p>> {
        let own = self.places.get(entry.place)?;
        let from = own.first()?.source;
        let mut basis = Basis { texts: own.iter().map(|piece| piece.text.as_str()).collect(), unheld: Vec::new() };
        let mut followed: Vec<&Piece<'_>> = own.iter().flat_map(|shape| self.keepers(shape, entry.kind)).collect();
        for word in constants(entry.reason) {
            let held = self.nearest(Form::Constant, word, from);
            basis.unheld.extend((held.is_empty() && word.contains('_')).then(|| word.to_owned()));
            let users = if held.is_empty() { Vec::new() } else { self.users(word, from) };
            followed.extend(held);
            followed.extend(users);
        }
        for word in calls(entry.reason) {
            let held = self.nearest(Form::Function, word, from);
            basis.unheld.extend(held.is_empty().then(|| format!("{word}{CALL}")));
            followed.extend(held);
        }
        followed.extend(ticked(entry.reason).flat_map(|word| self.nearest(Form::Function, word, from)));
        let mut seen = BTreeSet::new();
        while let Some(piece) = followed.pop() {
            if seen.insert(piece.text.as_str()) {
                followed.extend(piece.words.iter().flat_map(|word| self.nearest(Form::Constant, word, piece.source)));
            }
        }
        basis.texts.append(&mut seen);
        Some(basis)
    }

    fn fault(&self, entry: &Allowed) -> Option<String> {
        let Some(basis) = self.basis(entry) else { return Some(GONE.to_owned()) };
        if !basis.unheld.is_empty() {
            return Some(format!("{UNHELD} {}", basis.unheld.join(", ")));
        }
        let hash = hashed(basis.texts.into_iter().collect::<String>().as_bytes());
        (hash != entry.hash).then(|| format!("{LAPSED} {hash}"))
    }
}

#[must_use]
pub fn faults(parsed: &[Parsed<'_>], lists: &[List<'_>]) -> Vec<String> {
    let pieces = pieces(parsed);
    let code = Code::of(&pieces);
    let mut found = Vec::new();
    for list in lists {
        for entry in list.entries {
            let fault = code.fault(entry);
            found.extend(fault.map(|said| format!("{}: {} {} {said}", list.file, entry.place, entry.kind)));
        }
    }
    found
}
