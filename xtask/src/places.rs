const LOCAL_SHARES: &[&str] = &[
    "//?/unc/localhost/",
    "//?/unc/127.0.0.1/",
    "//./unc/localhost/",
    "//./unc/127.0.0.1/",
    "//?/",
    "//./",
    "//localhost/",
    "//127.0.0.1/",
];
const DRIVE_MOUNTS: &[&str] = &["/cygdrive/", "/mnt/", "/"];
const PROVIDERS: &[&str] = &["microsoft.powershell.core/filesystem::", "filesystem::"];

fn behind<'path>(path: &'path str, lead: &str) -> Option<&'path str> {
    let (head, rest) = path.split_at_checked(lead.len())?;
    head.eq_ignore_ascii_case(lead).then_some(rest)
}

fn drive(rest: &str) -> Option<String> {
    let mut letters = rest.chars();
    let letter = letters.next().filter(char::is_ascii_alphabetic)?;
    let folder = letters.as_str().trim_start_matches(['$', ':']);
    (folder.is_empty() || folder.starts_with('/')).then(|| format!("{letter}:/{folder}"))
}

fn spelled(word: &str) -> String {
    let written = word.replace('\\', "/");
    let within = PROVIDERS.iter().find_map(|provider| behind(&written, provider)).map(str::to_owned);
    let written = within.unwrap_or(written);
    if let Some(rest) = LOCAL_SHARES.iter().find_map(|share| behind(&written, share)) {
        return drive(rest.trim_start_matches('/')).unwrap_or_else(|| written.clone());
    }
    DRIVE_MOUNTS.iter().find_map(|mount| behind(&written, mount).and_then(drive)).unwrap_or(written)
}

fn absolute(word: &str) -> bool {
    word.starts_with(['/', '\\', '~']) || word.chars().nth(1) == Some(':')
}

fn component(part: &str) -> &str {
    if part == ".." { part } else { part.split(':').next().unwrap_or(part).trim_end_matches(['.', ' ']) }
}

fn settled(path: &str) -> String {
    let lead = ["//", "/"].into_iter().find(|lead| path.starts_with(lead)).unwrap_or_default();
    let fixed = usize::from(lead.is_empty());
    let mut parts = path.split('/');
    let mut kept: Vec<&str> = parts.next().filter(|first| !first.is_empty()).into_iter().collect();
    for part in parts.map(component) {
        match part {
            "" => {}
            ".." => kept.truncate(kept.len().saturating_sub(1).max(fixed)),
            named => kept.push(named),
        }
    }
    format!("{lead}{}", kept.join("/"))
}

#[must_use]
pub fn placed(stand: &str, word: &str) -> String {
    let named = spelled(word);
    settled(&if absolute(&named) { named } else { format!("{}/{named}", spelled(stand)) })
}

#[must_use]
pub fn beneath<'place>(place: &'place str, top: &str) -> Option<Vec<&'place str>> {
    let mut parts = place.split('/');
    top.split('/')
        .all(|own| parts.next().is_some_and(|part| part.to_lowercase() == own.to_lowercase()))
        .then(|| parts.collect())
}
