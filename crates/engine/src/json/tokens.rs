use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::access::{Credential, Grant, Rights};
use crate::config::check_token_name;
use crate::fault::Fault;
use crate::json::unique::unique;

#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct TokensFile {
    #[serde(deserialize_with = "unique")]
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

fn token(name: &str, file: TokenFile) -> Result<Credential, Fault> {
    check_token_name(name)?;
    let grant = Grant::new(file.collections, Rights::named(&file.rights)?);
    grant
        .and_then(|grant| Credential::stored(grant, file.salt, &file.hash))
        .map_err(|fault| fault.at(format!("the token `{name}`")))
}

pub(crate) fn parsed(bytes: &[u8]) -> Result<BTreeMap<String, Credential>, Fault> {
    let file: TokensFile =
        serde_json::from_slice(bytes).map_err(|error| Fault::Refused(format!("is not a tokens file: {error}")))?;
    let mut tokens: BTreeMap<String, Credential> = BTreeMap::new();
    for (name, entry) in file.tokens {
        let token = token(&name, entry)?;
        if let Some((twin, _)) = tokens.iter().find(|(_, other)| other.sealed_like(&token)) {
            return Err(Fault::Refused(format!(
                "the tokens `{twin}` and `{name}` are one token written twice: keep one of them"
            )));
        }
        tokens.insert(name, token);
    }
    Ok(tokens)
}

fn entry(token: &Credential) -> TokenFile {
    TokenFile {
        collections: token.grant().collections().iter().cloned().collect(),
        rights: token.grant().rights().words().into_iter().map(str::to_owned).collect(),
        salt: token.salt().to_owned(),
        hash: token.hash().to_string(),
    }
}

pub(crate) fn printed(tokens: &BTreeMap<String, Credential>) -> Vec<u8> {
    let file = TokensFile { tokens: tokens.iter().map(|(name, token)| (name.clone(), entry(token))).collect() };
    format!("{:#}\n", json!(file)).into_bytes()
}
