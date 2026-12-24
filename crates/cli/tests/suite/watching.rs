use std::io::{self, Cursor, Write};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::json;
use sift_cli::arguments::{Hardware, SetupArguments};
use sift_cli::setup::Console;
use sift_core::held::locked;
use sift_engine::call::Call;
use sift_engine::fault::Fault;
use sift_fetch::screen::Screen;
use sift_model::formula::Purpose;
use sift_testkit::clock::{Still, Ticking};
use sift_testkit::latch::Latch;
use sift_testkit::tiny::TinyModel;

use crate::rig::{Tested, at};
use crate::routes::{SMALL, with};
use crate::scene::{BRIEF, NO_GPU, Scene, at_step, defaults, on};

const PATIENCE: Duration = Duration::from_secs(5);
const LOOK: Duration = Duration::from_secs(3);
const CLEARED: &str = "\r\u{1b}[K";

struct Watcher {
    awaited: &'static str,
    seen: Latch,
    text: Mutex<String>,
}

struct Eye<'a>(&'a Watcher);

impl Write for Eye<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let mut text = locked(&self.0.text);
        text.push_str(&String::from_utf8_lossy(buf));
        if text.ends_with(self.0.awaited) {
            self.0.seen.release();
        }
        drop(text);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn paced(scene: Scene) -> Scene {
    let clock = Arc::new(Ticking::default());
    clock.tick(LOOK);
    let mut scene = scene;
    scene.counter.home.clock = clock;
    scene
}

fn watched(scene: &Scene, flags: &SetupArguments, awaited: &'static str) -> String {
    let watcher = Watcher { awaited, seen: Latch::default(), text: Mutex::default() };
    let (input, said, told) = (&mut Cursor::new("\n"), &mut Eye(&watcher), &mut Vec::new());
    let console =
        Console { input, said, told, attended: true, screen: Screen::Drawn, invoked: "sift", watched_every: BRIEF };
    let mut unseen = false;
    let ready = scene.led(console, flags, &mut |call: &Call| {
        unseen |= watcher.seen.closed_after(PATIENCE);
        scene.asked(call)
    });
    assert_eq!((ready, unseen), (Ok(true), false), "{}", locked(&watcher.text));
    watcher.text.into_inner().unwrap_or_default()
}

#[test]
fn a_person_sees_how_long_the_gpu_takes_to_prepare_the_models_and_when_that_is_longer_than_usual() -> Tested {
    let scene = paced(with(SMALL)?);
    let first = watched(&scene, &on(Hardware::Gpu), "12 s, longer than usual");
    let looks = ["  3 s of about 9 s", "  6 s of about 9 s", "  9 s of about 9 s", "  12 s, longer than usual"];
    let shown: String = looks.into_iter().flat_map(|look| [CLEARED, look]).collect();
    assert!(first.contains(&format!("  Preparing the models for this GPU\n{shown}{CLEARED}")), "{first}");
    assert!(first.contains(&format!("{CLEARED}  tiny-offered runs on the processor\n")), "{first}");
    let again = watched(&scene, &on(Hardware::Gpu), "3 s of about 6 s");
    assert!(again.contains(&format!("  Preparing the models for this GPU\n{CLEARED}  3 s of about 6 s{CLEARED}")));
    watched(&scene, &on(Hardware::Cpu), "3 s");
    let back = watched(&scene, &on(Hardware::Gpu), "3 s of about 9 s");
    assert!(back.contains("\n3 of 5  Nothing to download\n"), "{back}");
    Ok(())
}

#[test]
fn the_ranking_model_has_a_usual_time_of_its_own() -> Tested {
    let offered = Scene::offering(TinyModel::Ranker, Purpose::Ranking)?;
    let scene = paced(Scene { gpu: with(SMALL)?.gpu, ..offered });
    let shown = watched(&scene, &on(Hardware::Gpu), "3 s of about 10 s");
    assert!(shown.contains(&format!("{CLEARED}  3 s of about 10 s{CLEARED}")), "{shown}");
    Ok(())
}

#[test]
fn on_the_processor_the_time_that_passed_is_shown_without_a_guess() -> Tested {
    let shown = watched(&paced(Scene::begin()?), &on(Hardware::Cpu), "  6 s");
    assert!(shown.contains(&format!("  Starting the models\n{CLEARED}  3 s{CLEARED}  6 s{CLEARED}")), "{shown}");
    Ok(())
}

#[test]
fn a_step_that_was_done_says_how_many_milliseconds_it_took_and_one_that_was_not_says_nothing() -> Tested {
    let (mut scene, clock) = (Scene::begin()?, Arc::new(Still::default()));
    scene.counter.home.clock = Arc::<Still>::clone(&clock);
    for brought in [json!(0), json!(null)] {
        let (input, said, told) = (&mut Cursor::new(""), &mut Vec::new(), &mut Vec::new());
        let console = Console {
            input,
            said,
            told,
            attended: false,
            screen: Screen::Lines,
            invoked: "sift",
            watched_every: BRIEF,
        };
        let ready = scene.led(console, &defaults(), &mut |call: &Call| {
            clock.advance(Duration::from_millis(2500));
            scene.asked(call)
        });
        let lines = String::from_utf8_lossy(told);
        assert_eq!((ready, at(&at_step(&lines, "libraries")?, "/elapsed_ms")), (Ok(true), brought), "{lines}");
        assert_eq!(at(&at_step(&lines, "start")?, "/elapsed_ms"), json!(2500), "{lines}");
        assert_eq!(at(&at_step(&lines, "route")?, "/elapsed_ms"), json!(null), "{lines}");
    }
    Ok(())
}

struct Blot;

impl Write for Blot {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if buf.contains(&b'\r') { Err(io::ErrorKind::BrokenPipe.into()) } else { Ok(buf.len()) }
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn a_wait_that_cannot_be_shown_ends_the_setup_with_the_reason() -> Tested {
    let scene = Scene::begin()?;
    let (input, said, told) = (&mut Cursor::new("\n"), &mut Blot, &mut Vec::new());
    let console =
        Console { input, said, told, attended: true, screen: Screen::Drawn, invoked: "sift", watched_every: BRIEF };
    let ended = scene.led(console, &on(Hardware::Cpu), &mut |call: &Call| scene.asked(call));
    let why = "what setup has to say could not be written";
    assert!(matches!(&ended, Err(Fault::Failed(reason)) if reason.starts_with(why)), "{ended:?}");
    Ok(())
}

fn coloured(flags: &SetupArguments) -> Result<String, Box<dyn std::error::Error>> {
    let scene = Scene::begin()?;
    let (mut said, input, told) = (Vec::new(), &mut Cursor::new("\n"), &mut Vec::new());
    let console = Console {
        input,
        said: &mut said,
        told,
        attended: true,
        screen: Screen::Coloured,
        invoked: "sift",
        watched_every: BRIEF,
    };
    assert_eq!(scene.led(console, flags, &mut |call: &Call| scene.asked(call)), Ok(true));
    Ok(String::from_utf8(said)?)
}

#[test]
fn a_terminal_with_colours_shows_the_header_and_the_titles_in_them() -> Tested {
    let asked = coloured(&on(Hardware::Cpu))?;
    assert!(asked.starts_with("\n\u{1b}[36m     _  __ _\n"), "{asked}");
    let question = "\n\u{1b}[2m1 of 5\u{1b}[0m  \u{1b}[1mWhere should sift keep its data?\u{1b}[0m\n";
    assert!(asked.contains(question), "{asked}");
    let taken = coloured(&defaults())?;
    let reasoned = format!("\u{1b}[1mThe processor runs the models\u{1b}[0m\n  {NO_GPU}");
    assert!(taken.contains(&reasoned), "{taken}");
    Ok(())
}
