use std::fs;
use std::io::{self, Cursor, Read};

use serde_json::json;
use sift_cli::arguments::SetupArguments;
use sift_fetch::transport::{Arrival, Served};

use crate::named::{OFFERED_NAME, Serving};
use crate::rig::{Tested, at};
use crate::scene::{Scene, at_step, defaults, kept, last, states, verifying};
use crate::wheels::{self, libraries_alone};

#[test]
fn a_package_that_is_here_is_trusted_by_its_name_and_read_whole_and_brought_anew_on_request() -> Tested {
    let scene = Scene::begin()?;
    assert_eq!((scene.run(&defaults(), None).ready, scene.counter.dials.get()), (Ok(true), 1));
    let pin = scene.counter.depot.entry().files.iter().find(|pin| pin.name.contains("onnx")).ok_or("a graph")?;
    let altered = scene.counter.resting_place().join(pin.name);
    let whole = fs::read(&altered)?;
    let mut bytes = whole.clone();
    *bytes.last_mut().ok_or("an empty file")? ^= 1;
    fs::write(&altered, &bytes)?;
    let trusting = scene.run(&SetupArguments::default(), None);
    assert_eq!((trusting.ready, scene.counter.dials.get()), (Ok(true), 1));
    let told = scene.run(&verifying(SetupArguments::default()), None);
    assert_eq!((told.ready, scene.counter.dials.get()), (Ok(true), 2));
    let wanted = [
        json!(["home", "kept"]),
        json!(["libraries", "kept"]),
        json!(["route", "kept"]),
        json!(["download", "brought"]),
        json!(["model", "kept"]),
        json!(["ranker", "kept"]),
        json!(["reader", "kept"]),
        json!(["start", "done"]),
        json!(["ready", null]),
    ];
    assert_eq!(states(&told.told)?, wanted);
    assert_eq!(fs::read(&altered)?, whole);
    Ok(())
}

#[test]
fn an_altered_package_stays_until_a_whole_one_takes_its_place() -> Tested {
    let mut scene = Scene::begin()?;
    scene.run(&defaults(), None);
    let place = scene.counter.resting_place();
    let pin = scene.counter.depot.entry().files.iter().find(|pin| pin.name.contains("onnx")).ok_or("a graph")?;
    fs::write(place.join(pin.name), "altered")?;
    scene.serving = |_, _| Ok(turned(Served::Refused(503)));
    let told = scene.run(&verifying(SetupArguments::default()), None);
    assert_eq!((told.ready, at(&at_step(&told.told, "download")?, "/state")), (Ok(false), json!("failed")));
    assert_eq!(fs::read(place.join(pin.name))?, b"altered");
    assert_eq!((told.loads, scene.counter.home.read()?), (Vec::new(), scene.whole()));
    assert_eq!(at(&last(&told.told)?, "/next"), json!("sift setup --verify"));
    let watched = scene.run(&verifying(defaults()), Some("\n\n"));
    assert!(watched.said.contains("What came is kept; `sift setup --verify` goes on from there"), "{}", watched.said);
    Ok(())
}

struct Silence;

impl Read for Silence {
    fn read(&mut self, _into: &mut [u8]) -> io::Result<usize> {
        Err(io::ErrorKind::TimedOut.into())
    }
}

fn served(body: impl Read + Send + 'static) -> Arrival {
    Arrival { answered: Served::Whole, body: Box::new(body) }
}

pub(crate) fn turned(answered: Served) -> Arrival {
    Arrival { answered, body: Box::new(io::empty()) }
}

#[test]
fn a_download_that_fails_is_told_with_its_reason_and_the_next_call_brings_it() -> Tested {
    let mut scene = Scene { serving: libraries_alone, ..Scene::begin()? };
    scene.run(&defaults(), None);
    let failing: [(Serving, &str); 5] = [
        (|_, _| Ok(served(io::empty())), "the connection ended after 0 of "),
        (|_, _| Ok(served(Silence)), "the server sent nothing of `"),
        (
            |_, asked| {
                let length = usize::try_from(asked.length).unwrap_or_default();
                Ok(served(Cursor::new(vec![0; length.saturating_add(1)])))
            },
            "the server sent more than the ",
        ),
        (|_, _| Ok(turned(Served::Moved("http://mirror.example.org/a".to_owned()))), "was sent on to `http://mirror"),
        (|_, _| Ok(turned(Served::Refused(404))), "the server answered 404 for `"),
    ];
    for (serving, reason) in failing {
        scene.serving = serving;
        let seen = scene.run(&defaults(), None);
        assert_eq!((seen.ready, scene.counter.home.read()?), (Ok(false), kept()), "{reason}");
        let failed = at_step(&seen.told, "download")?;
        assert_eq!(at(&failed, "/elapsed_ms"), json!(0), "{reason}");
        assert_eq!(at(&failed, "/state"), json!("failed"));
        assert!(at(&failed, "/why").as_str().is_some_and(|why| why.contains(reason)), "{reason}: {failed}");
        assert_eq!(at(&last(&seen.told)?, "/missing"), json!([OFFERED_NAME]), "{reason}");
        assert!(!scene.counter.resting_place().try_exists()?, "{reason}");
    }
    scene.serving = wheels::served;
    let seen = scene.run(&SetupArguments::default(), None);
    assert_eq!((seen.ready, scene.counter.home.read()?), (Ok(true), scene.whole()));
    Ok(())
}
