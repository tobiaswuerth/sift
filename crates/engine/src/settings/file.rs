use std::collections::BTreeMap;
use std::path::PathBuf;

use sift_model::libraries::ModelRoute;
use toml::{Table, Value};

use crate::config::{Config, ModelChoice, NONE, Origin, Remote, Secret, WorkerAt, check_name};
use crate::fault::Fault;
use crate::settings::table::{NumberSlot, Put, TUNABLES, TextSlot, Tunable};

pub(crate) const COLLECTIONS: &str = "collections";
pub(crate) const ORIGIN_KEYS: [&str; 5] = ["folder", "remote", "token", "collection", "certificate"];
pub(crate) const DIMENSIONS: &str = "dimensions";
const MOST_KEPT: u32 = 65_535;
const ADVICE: &str = "`sift config` lists the settings";
const ROUTES: &str = "give tensorrt, rtx or cpu, or take the line out and run `sift setup`, which finds what this \
                      machine runs";

fn line(text: &str, error: &toml::de::Error) -> usize {
    let start = error.span().map_or(0, |span| span.start);
    let before = text.get(..start).unwrap_or(text);
    before.bytes().filter(|byte| *byte == b'\n').count().saturating_add(1)
}

fn refused(place: &str, reason: &str) -> Fault {
    Fault::Refused(format!("`{place}` {reason}"))
}

struct Mistake {
    said: String,
}

fn mistaken(said: impl Into<String>) -> Mistake {
    Mistake { said: said.into() }
}

fn mistyped(put: &Put) -> Mistake {
    match put {
        Put::Text(_) => mistaken("must be text in quotes"),
        Put::Number(counted) => {
            let range = counted.range();
            mistaken(format!("must be a whole number from {} to {}", range.start(), range.end()))
        }
        Put::Reads(_) => mistaken("must be true or false"),
    }
}

fn spell(config: &mut Config, worded: &TextSlot, text: String) -> Result<(), Mistake> {
    match worded {
        TextSlot::Folder(slot) => *slot(config) = Some(PathBuf::from(text)),
        TextSlot::Package(slot) if text == NONE => *slot(config) = ModelChoice::Without,
        TextSlot::Package(slot) => *slot(config) = ModelChoice::Package(PathBuf::from(text)),
        TextSlot::Worker(slot) => {
            *slot(config) = Some(WorkerAt::parse(&text).map_err(|fault| mistaken(fault.to_string()))?);
        }
        TextSlot::Address => config.listen = Some(text),
        TextSlot::Route => {
            let unknown = || mistaken(format!("is `{text}`: {ROUTES}"));
            config.route = Some(ModelRoute::named(&text).ok_or_else(unknown)?);
        }
    }
    Ok(())
}

fn count(config: &mut Config, counted: &NumberSlot, written: i64) -> Result<(), Mistake> {
    let range = counted.range();
    let fits = (written >= 0).then(|| written.unsigned_abs()).filter(|count| range.contains(count));
    let count =
        fits.ok_or_else(|| mistaken(format!("is {written}: give a number from {} to {}", range.start(), range.end())))?;
    counted.set(config, count);
    Ok(())
}

fn tune(config: &mut Config, tunable: &Tunable, value: Value) -> Result<(), Fault> {
    let set = match (value, &tunable.put) {
        (Value::String(text), _) if text.is_empty() => Err(mistaken("must not be empty")),
        (Value::String(text), Put::Text(worded)) => spell(config, worded, text),
        (Value::Integer(written), Put::Number(counted)) => count(config, counted, written),
        (Value::Boolean(true), Put::Reads(readable)) => {
            config.tuning.unread.take(*readable);
            Ok(())
        }
        (Value::Boolean(false), Put::Reads(readable)) => {
            config.tuning.unread.leave(*readable);
            Ok(())
        }
        (
            Value::String(_)
            | Value::Integer(_)
            | Value::Boolean(_)
            | Value::Float(_)
            | Value::Datetime(_)
            | Value::Array(_)
            | Value::Table(_),
            put,
        ) => Err(mistyped(put)),
    };
    set.map_err(|mistake| refused(&format!("{}.{}", tunable.table, tunable.key), &mistake.said))
}

fn section(config: &mut Config, name: &str, table: Table) -> Result<(), Fault> {
    let known: Vec<&str> = TUNABLES.iter().filter(|tunable| tunable.table == name).map(|tunable| tunable.key).collect();
    if known.is_empty() {
        return Err(refused(name, &format!("is no section of the settings: {ADVICE}")));
    }
    for (key, value) in table {
        let found = TUNABLES.iter().find(|tunable| tunable.table == name && tunable.key == key);
        let tunable = found.ok_or_else(|| {
            refused(&format!("{name}.{key}"), &format!("is no setting: `{name}` holds {}", known.join(", ")))
        })?;
        tune(config, tunable, value)?;
    }
    Ok(())
}

fn texts(name: &str, table: Table) -> Result<BTreeMap<String, String>, Fault> {
    let mut held = BTreeMap::new();
    for (key, value) in table {
        let place = format!("{COLLECTIONS}.{name}.{key}");
        if !ORIGIN_KEYS.contains(&key.as_str()) {
            let known = "a collection holds folder and dimensions, or remote, token, collection and certificate";
            return Err(refused(&place, &format!("is no setting: {known}")));
        }
        let Value::String(text) = value else {
            return Err(refused(&place, "must be text in quotes"));
        };
        if text.is_empty() {
            return Err(refused(&place, "must not be empty"));
        }
        held.insert(key, text);
    }
    Ok(held)
}

fn origin(name: &str, mut held: BTreeMap<String, String>) -> Result<Origin, Fault> {
    let at = format!("{COLLECTIONS}.{name}");
    if let Some(folder) = held.remove("folder") {
        return held.keys().next().map_or_else(
            || Ok(Origin::Folder(PathBuf::from(folder))),
            |key| Err(refused(&at, &format!("holds `folder` and `{key}`: give folder, or remote and token"))),
        );
    }
    let mut wanted = |key: &str| {
        held.remove(key).ok_or_else(|| refused(&at, &format!("lacks `{key}`: give folder, or remote and token")))
    };
    let address = wanted("remote")?;
    let token = Secret::new(wanted("token")?);
    if address.contains('@') {
        return Err(refused(&at, "holds `remote` with an `@`: write it as host:port, and the token as `token`"));
    }
    let collection = held.remove("collection").unwrap_or_else(|| name.to_owned());
    let certificate = held.remove("certificate").map(PathBuf::from);
    check_name(&collection)?;
    Ok(Origin::Remote(Remote { address, token, collection, certificate }))
}

fn collections(config: &mut Config, table: Table) -> Result<(), Fault> {
    for (name, value) in table {
        check_name(&name)?;
        let Value::Table(mut entry) = value else {
            return Err(refused(&format!("{COLLECTIONS}.{name}"), "must be a section of its own"));
        };
        let kept = entry.remove(DIMENSIONS).map(|written| dimensions(&name, &written)).transpose()?;
        let origin = origin(&name, texts(&name, entry)?)?;
        if let Some(kept) = kept {
            local(&name, &origin)?;
            config.dimensions.insert(name.clone(), kept);
        }
        config.collections.insert(name, origin);
    }
    Ok(())
}

fn dimensions(name: &str, written: &Value) -> Result<u32, Fault> {
    let whole = written.as_integer().filter(|number| (1..=i64::from(MOST_KEPT)).contains(number));
    whole.map(|number| u32::try_from(number).unwrap_or(MOST_KEPT)).ok_or_else(|| {
        let place = format!("{COLLECTIONS}.{name}.{DIMENSIONS}");
        refused(&place, &format!("must be a whole number from 1 to {MOST_KEPT}"))
    })
}

fn local(name: &str, origin: &Origin) -> Result<(), Fault> {
    match origin {
        Origin::Folder(_) => Ok(()),
        Origin::Remote(_) => Err(refused(
            &format!("{COLLECTIONS}.{name}"),
            "holds `remote` and `dimensions`: a collection another sift serves keeps what that sift keeps",
        )),
    }
}

fn check_workers(config: &Config) -> Result<(), Fault> {
    let alone = |certificate: &Option<PathBuf>, worker: &Option<WorkerAt>| certificate.is_some() && worker.is_none();
    let table = if alone(&config.worker_certificate, &config.worker) {
        "model"
    } else if alone(&config.ranker_certificate, &config.ranker_worker) {
        "ranker"
    } else if alone(&config.reader_certificate, &config.reader_worker) {
        "reader"
    } else {
        return Ok(());
    };
    let reason = format!("stands without `{table}.worker`: it vouches for that worker, and there is none");
    Err(refused(&format!("{table}.worker_certificate"), &reason))
}

fn check_door(config: &Config) -> Result<(), Fault> {
    let alone = |held: &str, lacking: &str| {
        let reason =
            format!("stands without `door.{lacking}`: a door shows its certificate and proves it with the key");
        Err(refused(&format!("door.{held}"), &reason))
    };
    match (&config.certificate, &config.key) {
        (Some(_), None) => alone("certificate", "key"),
        (None, Some(_)) => alone("key", "certificate"),
        (Some(_), Some(_)) | (None, None) => Ok(()),
    }
}

pub(crate) fn parsed(text: &str) -> Result<Config, Fault> {
    let root: Table = toml::from_str(text).map_err(|error| {
        Fault::Refused(format!("is not a sift configuration: line {}: {}", line(text, &error), error.message()))
    })?;
    let mut config = Config::default();
    for (name, value) in root {
        let Value::Table(table) = value else {
            return Err(refused(&name, &format!("stands outside a section: {ADVICE}")));
        };
        if name == COLLECTIONS {
            collections(&mut config, table)?;
        } else {
            section(&mut config, &name, table)?;
        }
    }
    check_door(&config)?;
    check_workers(&config)?;
    Ok(config)
}
