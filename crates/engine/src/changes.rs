use crate::config::{Config, Origin};
use crate::fault::Fault;
use crate::home::{Home, changeable, holds_folder, standing};
use crate::tokens;

pub fn change<T>(home: &Home, change: impl FnOnce(&mut Config) -> Result<T, Fault>) -> Result<T, Fault> {
    changed_without(home, None, change)
}

pub fn remove(home: &Home, name: &str) -> Result<(), Fault> {
    changed_without(home, Some(name), |config| {
        let left =
            || Ok::<bool, Fault>(standing(home)?.fault.is_none() && home.stores()?.iter().any(|store| store == name));
        let known = config.collections.remove(name).is_some() || left()?;
        config.dimensions.remove(name);
        if known { Ok(()) } else { Err(Fault::Refused(format!("there is no collection `{name}`"))) }
    })
}

fn changed_without<T>(
    home: &Home,
    without: Option<&str>,
    change: impl FnOnce(&mut Config) -> Result<T, Fault>,
) -> Result<T, Fault> {
    let held = changeable(&home.folder, home.clock.as_ref())?;
    let mut config = home.read()?;
    let before: Vec<String> = config.collections.keys().cloned().collect();
    let changed = change(&mut config)?;
    let named = before.iter().map(String::as_str).chain(without);
    let mut released: Vec<&str> = named.filter(|name| !config.collections.contains_key(*name)).collect();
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
