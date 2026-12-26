use crate::outlets::{FINDING, searched};
use crate::scripts::{FROM_INPUT, interprets, scripts};
use crate::shell::unknown;
use crate::signs::Tongue;

pub const SHELLS: &[&str] = &["sh", "bash", "zsh", "dash", "ksh", "powershell", "pwsh", "cmd"];
const EVALS: &[&str] = &["eval", "iex", "invoke-expression"];
const POSIX_EVAL: &str = "eval";
const STARTING: &[&str] = &["start-process", "saps"];
const RUNNING_OPTIONS: &[&str] = &["-exec", "-execdir", "-ok", "-okdir"];
const RUN_ENDS: &[&str] = &[";", "+"];
const FED_PLACE: &str = "{}";
const POSIX_SHELLS: &[&str] = &["sh", "bash", "zsh", "dash", "ksh"];
const POSIX_VALUED: &[&str] = &["-o", "-O", "+o", "+O", "--rcfile", "--init-file"];
const POWERSHELLS: &[&str] = &["powershell", "pwsh"];
const POWERSHELL_VALUED: &[&str] = &[
    "-executionpolicy",
    "-ex",
    "-ep",
    "-version",
    "-v",
    "-outputformat",
    "-inputformat",
    "-windowstyle",
    "-w",
    "-configurationname",
    "-workingdirectory",
    "-wd",
];
const PROMPT: &str = "cmd";
const PROMPT_SCRIPTS: &[&str] = &["/c", "/k", "/r", "//c", "//k"];
const COMMAND_OPTION: &str = "-command";
const ENCODED_OPTION: &str = "-encodedcommand";
const ENCODED_ALIASES: &[&str] = &["-ec", "-encodedarguments", "-ea"];
const FILE_OPTION: &str = "-file";
const LEAST_OPTION: usize = 2;
const START_VALUED: &[&str] = &[
    "-workingdirectory",
    "-windowstyle",
    "-verb",
    "-credential",
    "-redirectstandardinput",
    "-redirectstandardoutput",
    "-redirectstandarderror",
];
const START_NAMES: &[&str] =
    &["-filepath", "-argumentlist", "-args", "-nonewwindow", "-wait", "-passthru", "-usenewenvironment"];

pub struct ShellText {
    pub text: String,
    pub tongue: Tongue,
}

pub enum Inner {
    Evaluated(ShellText),
    Started(ShellText),
    Run(Vec<String>),
    Script(String),
    Hidden,
}

#[must_use]
pub fn filled(words: &[String], places: &[String], mark: &str) -> Vec<String> {
    let fill = |word: &String| {
        let fed = !places.is_empty() && word.contains(mark);
        if fed { places.iter().map(|place| word.replace(mark, place)).collect() } else { vec![word.clone()] }
    };
    words.iter().flat_map(fill).collect()
}

fn runs(arguments: &[String]) -> Vec<Inner> {
    let (mut found, roots) = (Vec::new(), searched(arguments));
    let mut words = arguments.iter();
    while words.any(|word| RUNNING_OPTIONS.contains(&word.as_str())) {
        let run: Vec<String> = words.by_ref().take_while(|word| !RUN_ENDS.contains(&word.as_str())).cloned().collect();
        found.push(Inner::Run(filled(&run, &roots, FED_PLACE)));
    }
    found
}

fn posix_script(arguments: &[String]) -> Option<Vec<String>> {
    let mut words = arguments.iter();
    while let Some(word) = words.next() {
        if POSIX_VALUED.contains(&word.as_str()) {
            let _value = words.next();
        } else if word.starts_with('-') && !word.starts_with("--") && word.contains('c') {
            return Some(words.next().cloned().into_iter().collect());
        } else if !word.starts_with(['-', '+']) {
            return Some(Vec::new());
        }
    }
    None
}

fn powershell_script(arguments: &[String]) -> Option<Vec<String>> {
    let mut words = arguments.iter();
    while let Some(word) = words.next() {
        let option = word.to_lowercase();
        let shortens = |full: &str| option.len() >= LEAST_OPTION && full.starts_with(&option);
        if POWERSHELL_VALUED.contains(&option.as_str()) {
            let _value = words.next();
        } else if shortens(COMMAND_OPTION) {
            return Some(vec![words.as_slice().join(" ")]).filter(|said| said != &[FROM_INPUT]);
        } else if shortens(FILE_OPTION) {
            return Some(Vec::new());
        } else if option.len() > LEAST_OPTION && POWERSHELL_VALUED.iter().any(|full| full.starts_with(&option)) {
            let _value = words.next();
        } else if !option.starts_with('-') {
            return Some(vec![[std::slice::from_ref(word), words.as_slice()].concat().join(" ")]);
        }
    }
    None
}

fn prompt_script(arguments: &[String]) -> Option<Vec<String>> {
    let mut words = arguments.iter();
    let glued = words.find_map(|word| {
        let said = word.to_lowercase();
        let lead = PROMPT_SCRIPTS.iter().find(|lead| said.starts_with(**lead))?;
        word.get(lead.len()..).map(str::to_owned)
    })?;
    let said: Vec<String> = std::iter::once(glued).chain(words.cloned()).filter(|word| !word.is_empty()).collect();
    Some(vec![said.join(" ")])
}

fn shell_scripts(name: &str, arguments: &[String], texts: &[String]) -> Vec<Inner> {
    if encoded(name, arguments) {
        return vec![Inner::Hidden];
    }
    let tongue = if POSIX_SHELLS.contains(&name) { Tongue::Posix } else { Tongue::PowerShell };
    let script = match name {
        PROMPT => prompt_script(arguments),
        _ if POSIX_SHELLS.contains(&name) => posix_script(arguments),
        _ => powershell_script(arguments),
    };
    let scripts = script.unwrap_or_else(|| texts.to_vec());
    scripts.into_iter().map(|text| Inner::Started(ShellText { text, tongue })).collect()
}

fn encoded(name: &str, arguments: &[String]) -> bool {
    let short = |word: &String| {
        let option = word.to_lowercase();
        ENCODED_ALIASES.contains(&option.as_str())
            || (word.len() >= LEAST_OPTION && ENCODED_OPTION.starts_with(&option))
    };
    POWERSHELLS.contains(&name) && arguments.iter().any(short)
}

fn evaluated(name: &str, arguments: &[String], texts: &[String]) -> Vec<Inner> {
    let tongue = if name == POSIX_EVAL { Tongue::Posix } else { Tongue::PowerShell };
    let said = if arguments.is_empty() { texts.to_vec() } else { vec![arguments.join(" ")] };
    said.into_iter().map(|text| Inner::Evaluated(ShellText { text, tongue })).collect()
}

fn started(arguments: &[String]) -> Inner {
    let mut run = Vec::new();
    let mut words = arguments.iter();
    while let Some(word) = words.next() {
        let option = word.to_lowercase();
        if START_VALUED.contains(&option.as_str()) {
            let _value = words.next();
        } else if !START_NAMES.contains(&option.as_str()) {
            run.extend(word.split([' ', '\t', ',']).filter(|part| !part.is_empty()).map(str::to_owned));
        }
    }
    Inner::Run(run)
}

fn hidden(inner: &Inner) -> bool {
    let text = match inner {
        Inner::Evaluated(script) | Inner::Started(script) => script.text.as_str(),
        Inner::Script(script) => script.as_str(),
        Inner::Run(_) | Inner::Hidden => return false,
    };
    unknown(text.trim()).is_some()
}

#[must_use]
pub fn inners(name: &str, arguments: &[String], texts: &[String]) -> Vec<Inner> {
    let found = match name {
        FINDING => runs(arguments),
        _ if EVALS.contains(&name) => evaluated(name, arguments, texts),
        _ if STARTING.contains(&name) => vec![started(arguments)],
        _ if SHELLS.contains(&name) => shell_scripts(name, arguments, texts),
        _ => {
            let scripts = if interprets(name) { scripts(name, arguments, texts) } else { Vec::new() };
            scripts.into_iter().map(Inner::Script).collect()
        }
    };
    found.into_iter().map(|inner| if hidden(&inner) { Inner::Hidden } else { inner }).collect()
}
