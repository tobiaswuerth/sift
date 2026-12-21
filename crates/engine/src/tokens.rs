use std::collections::BTreeMap;

use crate::access::{Credential, Granted};
use crate::config::{check_name, check_token_name};
use crate::fault::Fault;
use crate::home::{Home, TOKENS, changeable};
use crate::json::tokens::{parsed, printed};

pub const TOKENS_FILE: &str = TOKENS;
const NO_KNOWN_COLLECTION: &str = "there is no collection yet: add one with `sift add NAME FOLDER`";

pub fn listed(home: &Home) -> Result<BTreeMap<String, Credential>, Fault> {
    let Some(bytes) = home.get(TOKENS_FILE)? else { return Ok(BTreeMap::new()) };
    parsed(&bytes).map_err(|fault| fault.at(home.folder.join(TOKENS_FILE).display()))
}

fn check_token(home: &Home, token: &Credential) -> Result<(), Fault> {
    if token.collections.is_empty() {
        return Err(Fault::Refused("a token must name at least one collection".to_owned()));
    }
    let config = home.read()?;
    let known: Vec<&str> = config.collections.keys().map(String::as_str).collect();
    for name in &token.collections {
        check_name(name)?;
        if !config.collections.contains_key(name) {
            return Err(Fault::Refused(if known.is_empty() {
                NO_KNOWN_COLLECTION.to_owned()
            } else {
                format!("there is no collection `{name}`: the collections are {}", known.join(", "))
            }));
        }
    }
    Ok(())
}

pub fn add(home: &Home, name: &str, token: Credential) -> Result<Credential, Fault> {
    let _held = changeable(&home.folder, home.clock.as_ref())?;
    check_token_name(name)?;
    check_token(home, &token)?;
    let mut tokens = listed(home)?;
    if tokens.contains_key(name) {
        return Err(Fault::Refused(format!(
            "a token `{name}` exists already: withdraw it first, or pick another name"
        )));
    }
    tokens.insert(name.to_owned(), token.clone());
    home.put(TOKENS_FILE, &printed(&tokens))?;
    Ok(token)
}

pub fn withdraw(home: &Home, name: &str) -> Result<(), Fault> {
    let _held = changeable(&home.folder, home.clock.as_ref())?;
    check_token_name(name)?;
    let mut tokens = listed(home)?;
    tokens.remove(name).ok_or_else(|| Fault::Refused(format!("there is no token `{name}`")))?;
    home.put(TOKENS_FILE, &printed(&tokens))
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
