use crate::config::Config;
use crate::fault::Fault;
use crate::home::{Home, changeable};
use crate::tokens;

pub fn change<T>(home: &Home, change: impl FnOnce(&mut Config) -> Result<T, Fault>) -> Result<T, Fault> {
    let held = changeable(&home.folder, home.clock.as_ref())?;
    let mut config = home.read()?;
    let before: Vec<String> = config.collections.keys().cloned().collect();
    let changed = change(&mut config)?;
    let gone = before.iter().filter(|name| !config.collections.contains_key(*name));
    let new = config.collections.keys().filter(|name| !before.contains(name));
    tokens::release(home, &held, &gone.chain(new).map(String::as_str).collect::<Vec<_>>())?;
    home.write(&config)?;
    Ok(changed)
}
