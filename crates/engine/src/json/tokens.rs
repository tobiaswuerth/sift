use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::access::{Credential, Rights};
use crate::config::check_token_name;
use crate::fault::Fault;

const SEARCH: &str = "search";
const READ: &str = "read";
const SYNC: &str = "sync";

#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct TokensFile {
    tokens: BTreeMap<String, TokenFile>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct TokenFile {
    collections: Vec<String>,
    rights: Vec<String>,
    salt: String,
    hash: String,
}

fn rights(words: &[String]) -> Result<Rights, Fault> {
    let mut sync = false;
    for word in words {
        match word.as_str() {
            SEARCH | READ => {}
            SYNC => sync = true,
            other => {
                return Err(Fault::Refused(format!(
                    "`{other}` is no right: the rights are {SEARCH}, {READ} and {SYNC}"
                )));
            }
        }
    }
    Ok(Rights { sync })
}

fn words(rights: Rights) -> Vec<&'static str> {
    if rights.sync { vec![SEARCH, READ, SYNC] } else { vec![SEARCH, READ] }
}

fn token(name: &str, file: TokenFile) -> Result<Credential, Fault> {
    check_token_name(name)?;
    if file.collections.is_empty() {
        return Err(Fault::Refused(format!("the token `{name}` names no collection: give at least one")));
    }
    if file.salt.is_empty() || file.hash.is_empty() {
        return Err(Fault::Refused(format!("the token `{name}` lacks its salt or hash")));
    }
    Ok(Credential { collections: file.collections, rights: rights(&file.rights)?, salt: file.salt, hash: file.hash })
}

pub(crate) fn parsed(bytes: &[u8]) -> Result<BTreeMap<String, Credential>, Fault> {
    let file: TokensFile =
        serde_json::from_slice(bytes).map_err(|error| Fault::Refused(format!("is not a tokens file: {error}")))?;
    let mut tokens = BTreeMap::new();
    for (name, entry) in file.tokens {
        let token = token(&name, entry)?;
        tokens.insert(name, token);
    }
    Ok(tokens)
}

pub(crate) fn printed(tokens: &BTreeMap<String, Credential>) -> Vec<u8> {
    let file = TokensFile {
        tokens: tokens
            .iter()
            .map(|(name, token)| {
                let entry = TokenFile {
                    collections: token.collections.clone(),
                    rights: words(token.rights).into_iter().map(str::to_owned).collect(),
                    salt: token.salt.clone(),
                    hash: token.hash.clone(),
                };
                (name.clone(), entry)
            })
            .collect(),
    };
    format!("{:#}\n", json!(file)).into_bytes()
}
