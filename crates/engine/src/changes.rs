use crate::config::{Config, Origin};
use crate::fault::Fault;
use crate::home::{Home, changeable, holds_folder};
use crate::tokens;

pub fn change<T>(home: &Home, change: impl FnOnce(&mut Config) -> Result<T, Fault>) -> Result<T, Fault> {
    let held = changeable(&home.folder, home.clock.as_ref())?;
    let mut config = home.read()?;
    let before: Vec<String> = config.collections.keys().cloned().collect();
    let changed = change(&mut config)?;
    let gone = before.iter().filter(|name| !config.collections.contains_key(*name));
    let mut released: Vec<&str> = gone.map(String::as_str).collect();
    for (name, origin) in config.collections.iter().filter(|(name, _)| !before.contains(name)) {
        if !returned(home, name, origin)? {
            released.push(name);
        }
    }
    tokens::release(home, &held, &released)?;
    home.write(&config)?;
    Ok(changed)
}

fn returned(home: &Home, name: &str, origin: &Origin) -> Result<bool, Fault> {
    match origin {
        Origin::Folder(folder) => holds_folder(home, name, folder),
        Origin::Remote(_) => Ok(false),
    }
}
