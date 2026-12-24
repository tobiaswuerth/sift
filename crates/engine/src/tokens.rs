use std::collections::BTreeMap;

use sift_store::lock::Lock;

use crate::access::{Credential, Grant, Granted};
use crate::config::{Secret, check_token_name, unknown};
use crate::fault::Fault;
use crate::home::{Home, TOKENS, changeable};
use crate::json::tokens::{parsed, printed};
use crate::secret;

const MENDING: &str = "fix the file, or remove it and give the tokens out again with `sift token add`";

pub type Secrets<'a> = &'a mut dyn FnMut() -> Result<String, Fault>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Minted {
    pub secret: Secret,
    pub credential: Credential,
}

pub fn listed(home: &Home) -> Result<BTreeMap<String, Credential>, Fault> {
    let Some(bytes) = home.get(TOKENS)? else { return Ok(BTreeMap::new()) };
    let mended = |fault: Fault| Fault::Refused(format!("{}: {MENDING}", fault.at(home.folder.join(TOKENS).display())));
    parsed(&bytes).map_err(mended)
}

#[must_use]
pub fn fault(home: &Home) -> Option<String> {
    listed(home).err().map(|fault| fault.to_string())
}

fn check_collections(home: &Home, grant: &Grant) -> Result<(), Fault> {
    let config = home.read()?;
    let Some(name) = grant.collections().iter().find(|name| !config.collections.contains_key(*name)) else {
        return Ok(());
    };
    let known: Vec<&str> = config.collections.keys().map(String::as_str).collect();
    Err(unknown(name, &known))
}

pub fn add(home: &Home, name: &str, grant: Grant) -> Result<Minted, Fault> {
    add_from(home, name, grant, &mut secret::fresh)
}

pub fn add_from(home: &Home, name: &str, grant: Grant, fresh: Secrets<'_>) -> Result<Minted, Fault> {
    let _held = changeable(&home.folder, home.clock.as_ref())?;
    check_token_name(name)?;
    check_collections(home, &grant)?;
    let mut tokens = listed(home)?;
    if tokens.contains_key(name) {
        return Err(Fault::Refused(format!(
            "a token `{name}` exists already: withdraw it first, or pick another name"
        )));
    }
    let (secret, salt) = (fresh()?, fresh()?);
    let credential = Credential::sealed(grant, salt, &secret)?;
    tokens.insert(name.to_owned(), credential.clone());
    home.put(TOKENS, &printed(&tokens))?;
    Ok(Minted { secret: Secret::new(secret), credential })
}

pub fn withdraw(home: &Home, name: &str) -> Result<(), Fault> {
    let _held = changeable(&home.folder, home.clock.as_ref())?;
    check_token_name(name)?;
    let mut tokens = listed(home)?;
    tokens.remove(name).ok_or_else(|| Fault::Refused(format!("there is no token `{name}`")))?;
    home.put(TOKENS, &printed(&tokens))
}

pub(crate) fn release(home: &Home, _held: &Lock, gone: &[&str]) -> Result<(), Fault> {
    if gone.is_empty() {
        return Ok(());
    }
    let before = listed(home)?;
    let reaching = |token: &Credential| gone.iter().try_fold(token.clone(), |token, name| token.without(name));
    let kept: BTreeMap<String, Credential> =
        before.iter().filter_map(|(name, token)| Some((name.clone(), reaching(token)?))).collect();
    if kept == before { Ok(()) } else { home.put(TOKENS, &printed(&kept)) }
}

pub fn verified(home: &Home, given: &str) -> Result<Option<Granted>, Fault> {
    let tokens = listed(home)?;
    let mut reached = None;
    for token in tokens.values() {
        let matched = token.matches(given);
        if matched && reached.is_none() {
            reached = Some(token.reach());
        }
    }
    Ok(reached)
}
