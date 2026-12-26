const ASIDE: &[&str] = &[
    "-itemtype",
    "-type",
    "-value",
    "-inputobject",
    "-encoding",
    "-filter",
    "-include",
    "-exclude",
    "-erroraction",
    "-credential",
    "-stream",
];
const SWITCHES: &[&str] = &["-container", "-force", "-recurse", "-passthru", "-confirm", "-whatif", "-verbose"];
const PATH_OPTIONS: &[&str] = &["-path", "-literalpath", "-filepath", "-pspath"];
const DESTINATIONS: &[&str] = &["-destination", "-destinationpath", "-newname", "--target-directory", "--directory"];
const NAME: &str = "-name";
const LEAST_PREFIX: usize = 4;
const SHORT_OPTION: usize = 2;
const PROMPT_PROGRAMS: &[&str] =
    &["copy", "move", "rmdir", "rd", "del", "erase", "mkdir", "md", "xcopy", "robocopy", "ren", "mklink"];

#[derive(Default)]
pub struct Sorted {
    pub plain: Vec<String>,
    pub first: usize,
    pub into: Option<String>,
    pub name: Option<String>,
}

struct Optioned {
    name: String,
    joined: Option<String>,
}

fn is_parameter(word: &str, among: &[&str]) -> bool {
    let name = word.to_lowercase();
    among.iter().any(|known| *known == name || (name.len() >= LEAST_PREFIX && known.starts_with(&name)))
}

fn optioned(word: &str) -> Optioned {
    let mark = if word.starts_with("--") { '=' } else { ':' };
    let (name, joined) = word.split_once(mark).map_or((word, None), |(name, value)| (name, Some(value)));
    let joined = joined.filter(|value| !value.is_empty()).map(str::to_owned);
    Optioned { name: name.to_owned(), joined }
}

#[must_use]
pub fn option_values(arguments: &[String], long: &[&str]) -> Vec<String> {
    let mut found = Vec::new();
    let mut words = arguments.iter();
    while let Some(word) = words.next() {
        let Optioned { name, joined } = optioned(word);
        if is_parameter(&name, long) {
            found.extend(joined.or_else(|| words.next().cloned()));
        }
    }
    found
}

#[must_use]
pub fn clustered<'word>(word: &'word str, short: char, flags: &str) -> Option<&'word str> {
    let (before, after) = word.strip_prefix('-').filter(|_| !is_powershell(word))?.split_once(short)?;
    before.chars().all(|flag| flags.contains(flag)).then_some(after)
}

#[must_use]
pub fn cluster_values(arguments: &[String], short: char, flags: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut words = arguments.iter();
    while let Some(word) = words.next() {
        match clustered(word, short, flags) {
            Some("") => found.extend(words.next().cloned()),
            Some(value) => found.push(value.to_owned()),
            None => {}
        }
    }
    found
}

fn is_powershell(word: &str) -> bool {
    [ASIDE, SWITCHES, PATH_OPTIONS, DESTINATIONS].iter().any(|known| is_parameter(word, known))
}

fn is_switch(name: &str, word: &str) -> bool {
    PROMPT_PROGRAMS.contains(&name) && word.len() == 2 && word.starts_with('/')
}

fn put_aside(name: &str, aside: &[&str]) -> bool {
    let long = name.len() > SHORT_OPTION && !name.starts_with("--");
    aside.iter().any(|known| *known == name || (long && known.eq_ignore_ascii_case(name)))
}

impl Sorted {
    fn take_plain(&mut self, word: &str) {
        let before = self.plain.len();
        let mut depth = 0_usize;
        let listed = word.split(|letter| {
            depth = match letter {
                '{' => depth.saturating_add(1),
                '}' => depth.saturating_sub(1),
                _ => depth,
            };
            letter == ',' && depth == 0
        });
        self.plain.extend(listed.filter(|item| !item.is_empty()).map(str::to_owned));
        if before == 0 {
            self.first = self.plain.len();
        }
    }

    fn take_option(&mut self, word: &str, words: &mut std::slice::Iter<'_, String>, aside: &[&str]) {
        let Optioned { name, joined } = optioned(word);
        if put_aside(&name, aside) || is_parameter(&name, ASIDE) {
            let _value = joined.or_else(|| words.next().cloned());
        } else if is_parameter(&name, DESTINATIONS) {
            self.into = joined.or_else(|| words.next().cloned());
        } else if name.eq_ignore_ascii_case(NAME) {
            self.name = joined.or_else(|| words.next().cloned());
        } else if let Some(value) = joined.filter(|_| !is_parameter(&name, SWITCHES)) {
            self.take_plain(&value);
        }
    }
}

#[must_use]
pub fn sorted(name: &str, arguments: &[String], aside: &[&str]) -> Sorted {
    let mut found = Sorted::default();
    let mut words = arguments.iter();
    while let Some(word) = words.next() {
        if word == "--" {
            words.by_ref().for_each(|later| found.take_plain(later));
        } else if word.starts_with('-') && word != "-" {
            found.take_option(word, &mut words, aside);
        } else if !is_switch(name, word) {
            found.take_plain(word);
        }
    }
    found
}
