use toml_edit::{DocumentMut, Item, Table, TableLike, Value};

use crate::config::{Config, Origin};
use crate::fault::Fault;
use crate::settings::file::{COLLECTIONS, DIMENSIONS, LICENCES, ORIGIN_KEYS, parsed};
use crate::settings::table::{Stated, TUNABLES, Tunable};

const WINDOWS_END: &str = "\r\n";
const OPENING: &str = "# sift's settings. A key that is absent has its default: `sift config` lists every key.\n\n";

fn value(stated: Stated) -> Value {
    match stated {
        Stated::Text(text) => Value::from(text),
        Stated::Number(number) => Value::from(i64::try_from(number).unwrap_or(i64::MAX)),
        Stated::Switch(on) => Value::from(on),
    }
}

struct Headed<'a> {
    name: String,
    table: &'a mut dyn TableLike,
}

fn tables(held: &mut dyn TableLike) -> impl Iterator<Item = Headed<'_>> {
    let named = held.iter_mut().map(|(key, item)| (key.get().to_owned(), item));
    named.filter_map(|(name, item)| Some(Headed { name, table: item.as_table_like_mut()? }))
}

fn put(table: &mut dyn TableLike, key: &str, wanted: Option<Value>) {
    match (table.get_mut(key), wanted) {
        (Some(Item::Value(held)), Some(mut fresh)) => {
            *fresh.decor_mut() = held.decor().clone();
            *held = fresh;
        }
        (_, Some(fresh)) => {
            table.insert(key, Item::Value(fresh));
        }
        (_, None) => {
            table.remove(key);
        }
    }
}

fn section() -> Item {
    Item::Table(Table::new())
}

fn implied() -> Item {
    let mut table = Table::new();
    table.set_implicit(true);
    Item::Table(table)
}

fn stated(origin: &Origin, key: &str) -> Option<Value> {
    let text = match (origin, key) {
        (Origin::Folder(folder), "folder") => Some(folder.to_string_lossy().into_owned()),
        (Origin::Remote(remote), "remote") => Some(remote.address.clone()),
        (Origin::Remote(remote), "token") => Some(remote.token.as_str().to_owned()),
        (Origin::Remote(remote), "collection") => Some(remote.collection.clone()),
        (Origin::Remote(remote), "certificate") => {
            remote.certificate.as_ref().map(|file| file.to_string_lossy().into_owned())
        }
        _ => None,
    };
    text.map(Value::from)
}

fn file(held: &mut dyn TableLike, was: &Config, now: &Config) {
    for name in was.collections.keys().filter(|name| !now.collections.contains_key(*name)) {
        held.remove(name);
    }
    let moved = |name: &String| was.collections.get(name) != now.collections.get(name);
    let resized = |name: &String| was.dimensions.get(name) != now.dimensions.get(name);
    for name in now.collections.keys().filter(|name| moved(name) || resized(name)) {
        held.entry(name).or_insert_with(section);
    }
    for inner in tables(held) {
        let Some(origin) = now.collections.get(&inner.name).filter(|_| moved(&inner.name)) else { continue };
        for key in ORIGIN_KEYS {
            put(inner.table, key, stated(origin, key));
        }
    }
    for inner in tables(held).filter(|inner| resized(&inner.name)) {
        let kept = now.dimensions.get(&inner.name).map(|kept| Value::from(i64::from(*kept)));
        put(inner.table, DIMENSIONS, kept);
    }
}

fn accept(root: &mut Table, was: &Config, now: &Config) {
    if was.licences == now.licences {
        return;
    }
    let Some(held) = root.entry(LICENCES).or_insert_with(section).as_table_like_mut() else { return };
    for name in was.licences.keys().chain(now.licences.keys()) {
        let mark = now.licences.get(name);
        if was.licences.get(name) != mark {
            put(held, name, mark.map(Value::from));
        }
    }
}

fn opened(before: Option<&str>, document: &DocumentMut) -> String {
    let written = document.to_string();
    match before {
        None => format!("{OPENING}{}", written.trim_start()),
        Some(text) if text.contains(WINDOWS_END) => {
            let ended = written.replace(WINDOWS_END, "\n").replace('\n', WINDOWS_END);
            if parsed(&ended) == parsed(&written) { ended } else { written }
        }
        Some(_) => written,
    }
}

pub(crate) fn printed(before: Option<&str>, config: &Config) -> Result<String, Fault> {
    let text = before.unwrap_or_default();
    let was = parsed(text)?;
    let mut document = text.parse::<DocumentMut>().map_err(Fault::refused)?;
    let differs = |tunable: &&Tunable| (tunable.stated)(&was) != (tunable.stated)(config);
    let tuned: Vec<&Tunable> = TUNABLES.iter().filter(differs).collect();
    let filed = was.collections != config.collections || was.dimensions != config.dimensions;
    let root = document.as_table_mut();
    for tunable in &tuned {
        root.entry(tunable.table).or_insert_with(section);
    }
    if filed {
        root.entry(COLLECTIONS).or_insert_with(implied);
    }
    accept(root, &was, config);
    for held in tables(root) {
        if filed && held.name == COLLECTIONS {
            file(held.table, &was, config);
        }
        for tunable in tuned.iter().filter(|tunable| tunable.table == held.name) {
            put(held.table, tunable.key, (tunable.stated)(config).map(value));
        }
    }
    Ok(opened(before, &document))
}
