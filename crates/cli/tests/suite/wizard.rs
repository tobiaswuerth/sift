use std::fs;
use std::io::{self, BufRead, BufReader, Cursor, Read, Write};
use std::path::Path;

use serde_json::json;
use sift_cli::arguments::{Hardware, SetupArguments};
use sift_cli::setup::Console;
use sift_core::num::{far, wide};
use sift_engine::call::Call;
use sift_engine::config::{Config, ModelChoice};
use sift_engine::fault::Fault;
use sift_fetch::libraries::labelled;
use sift_fetch::screen::Screen;
use sift_model::libraries::ModelRoute;
use sift_testkit::golden::assert_golden;
use sift_testkit::seeded::Seeded;

use crate::rig::{Tested, text};
use crate::scene::{BRIEF, Scene, at_step, checking, defaults, kept, last, on, states};
use crate::wheels::gpu;

fn equipped() -> Result<Scene, Box<dyn std::error::Error>> {
    Ok(Scene { gpu: Ok(gpu(24, "sm89")), ..Scene::begin()? })
}

fn asked(scene: &Scene, answers: &str) -> crate::scene::Seen {
    scene.run(&SetupArguments::default(), Some(answers))
}

fn golden(name: &str, produced: &str) {
    assert_golden(Path::new(env!("CARGO_MANIFEST_DIR")), name, produced);
}

#[test]
fn a_person_without_a_gpu_takes_what_is_proposed_and_gets_a_sift_that_is_ready_on_the_processor() -> Tested {
    let scene = Scene::begin()?;
    let seen = asked(&scene, "\n\n");
    assert_eq!(seen.ready, Ok(true), "{}", seen.said);
    golden("setup-questions.txt", &seen.said);
    golden("setup-lines.txt", &seen.told);
    assert_eq!(scene.counter.home.read()?, scene.whole());
    let [runtime] = scene.brought(ModelRoute::Cpu)?.try_into().map_err(|found| format!("{found:?}"))?;
    assert_eq!(fs::read_to_string(runtime.join("runtime.bin"))?, "the runtime");
    let again = at_step(&asked(&scene, "\n\n").told, "route")?;
    assert_eq!(again, json!({"step": "route", "route": "cpu", "state": "kept"}));
    Ok(())
}

#[test]
fn a_person_with_a_gpu_chooses_what_runs_the_models_by_its_number_and_sees_what_each_costs() -> Tested {
    let scene = equipped()?;
    let seen = asked(&scene, "1\n\n");
    assert_eq!(seen.ready, Ok(true), "{}", seen.said);
    golden("setup-gpu-questions.txt", &seen.said);
    golden("setup-gpu-lines.txt", &seen.told);
    assert_eq!(scene.counter.home.read()?.route, Some(ModelRoute::TensorRt));
    let [folder] = scene.brought(ModelRoute::TensorRt)?.try_into().map_err(|found| format!("{found:?}"))?;
    assert_eq!(fs::read_to_string(folder.join("licences").join("engine.txt"))?, "You may use the engine.");
    assert_eq!(fs::read_to_string(folder.join("builder_sm89.bin"))?, "a builder for sm89");
    assert!(!folder.join("builder_sm120.bin").try_exists()?);
    Ok(())
}

#[test]
fn a_wrong_answer_is_asked_again_with_the_reason() -> Tested {
    let scene = equipped()?;
    let (file, foreign, chosen) = (scene.place("letter.txt"), scene.place("letters"), scene.place("sift data"));
    fs::write(&file, "a letter")?;
    fs::create_dir(&foreign)?;
    fs::write(foreign.join("letter.txt"), "a letter")?;
    let places = [&file, &foreign, &chosen].map(|place| text(place)).join("\n");
    let seen = asked(&scene, &format!("fast\n4\n2\n~/sift\ny\n{places}\n"));
    assert_eq!(seen.ready, Ok(true), "{}", seen.said);
    for reason in [
        "  `~` stands for your own folder in a shell alone: write the folder out\n",
        "  `y` is no whole path: write the folder out from the top of its disk\n",
        "  `PLACE",
        "letter.txt` is a file, not a folder: give a folder for the home\n",
        "letters holds `letter.txt` but no sift.toml, so it is no sift 4 home: give an empty or new folder\n",
        "  `fast` is no choice: type 1, 2 or 3\n",
        "  `4` is no choice: type 1, 2 or 3\n",
    ] {
        assert!(seen.said.contains(reason), "{reason}: {}", seen.said);
    }
    let settings = fs::read_to_string(chosen.join("sift.toml"))?;
    assert!(settings.contains("device = \"cpu\""), "{settings}");
    Ok(())
}

#[test]
fn a_folder_may_be_written_in_quotes_and_a_single_mark_is_part_of_its_name() -> Tested {
    for (mark, name) in [("\"", "in quotes"), ("'", "in single ones"), ("", "the owners'")] {
        let scene = Scene::begin()?;
        let place = scene.place(name);
        let seen = asked(&scene, &format!("\n{mark}{}{mark}\n", text(&place)));
        assert_eq!((seen.ready, place.join("sift.toml").is_file()), (Ok(true), true), "{}", seen.said);
    }
    Ok(())
}

#[test]
fn a_choice_may_be_written_in_capitals_or_as_the_other_word() -> Tested {
    for (written, route) in [("GPU", ModelRoute::TensorRt), ("processor", ModelRoute::Cpu)] {
        let scene = equipped()?;
        assert_eq!(asked(&scene, &format!("{written}\n\n")).ready, Ok(true), "{written}");
        assert_eq!(scene.counter.home.read()?.route, Some(route), "{written}");
    }
    Ok(())
}

#[test]
fn the_choice_that_is_set_is_proposed_the_next_time() -> Tested {
    for (written, route, proposed) in [("gpu", ModelRoute::TensorRt, "[1]"), ("cpu", ModelRoute::Cpu, "[2]")] {
        let scene = equipped()?;
        assert_eq!(asked(&scene, &format!("{written}\n\n")).ready, Ok(true), "{written}");
        let again = asked(&scene, "\n\n");
        assert!(again.said.contains(&format!("  Your choice {proposed}: ")), "{written}: {}", again.said);
        assert_eq!((again.ready, scene.counter.home.read()?.route), (Ok(true), Some(route)), "{written}");
    }
    Ok(())
}

#[test]
fn a_person_whose_gpu_no_longer_answers_is_told_that_the_gpu_stays_set() -> Tested {
    let scene = equipped()?;
    asked(&scene, "1\n\n");
    let without = Scene { gpu: Scene::begin()?.gpu, ..scene };
    let seen = asked(&without, "\n\n");
    let said = "1 of 5  What runs the models?\n  The GPU is set, and it cannot be offered now: no NVIDIA GPU answers here: \
                nvidia-smi lists none.\n  1  the GPU        nothing to download";
    assert!(seen.said.contains(said), "{}", seen.said);
    assert_eq!((seen.ready, without.counter.home.read()?.route), (Ok(true), Some(ModelRoute::TensorRt)));
    Ok(())
}

#[test]
fn an_input_that_ends_before_the_last_answer_changes_nothing() -> Tested {
    let scene = equipped()?;
    for answers in ["", "\n"] {
        let seen = asked(&scene, answers);
        let said = "the input ended before every question was answered, and nothing was changed: run `sift setup` again, \
                    or give the answers as flags, which `sift setup --help` lists";
        assert_eq!((seen.ready, seen.told), (Err(Fault::Refused(said.to_owned())), String::new()), "{answers:?}");
        assert!(!scene.counter.home.folder.try_exists()?, "{answers:?}");
    }
    assert_eq!(scene.counter.dials.get(), 0);
    Ok(())
}

#[test]
fn only_what_no_flag_answers_is_asked() -> Tested {
    let scene = equipped()?;
    let place = scene.place("data");
    let placed = SetupArguments { data: Some(place), ..SetupArguments::default() };
    for (flags, answers, questions) in [
        (on(Hardware::Cpu), "\n", [true, false]),
        (placed.clone(), "\n", [false, true]),
        (SetupArguments { device: Some(Hardware::Gpu), ..placed }, "", [false, false]),
        (SetupArguments { defaults: true, ..SetupArguments::default() }, "", [false, false]),
    ] {
        let seen = scene.run(&flags, Some(answers));
        let [folder, choice, told] = ["  The folder [", "  Your choice [", "\n2 of 5  sift keeps its data in "]
            .map(|line| seen.said.contains(line));
        assert_eq!((seen.ready, [folder, choice]), (Ok(true), questions), "{flags:?}: {}", seen.said);
        assert_ne!(told, folder, "{flags:?}: {}", seen.said);
    }
    Ok(())
}

#[test]
fn a_person_who_runs_it_again_and_takes_every_default_changes_nothing() -> Tested {
    let scene = equipped()?;
    asked(&scene, "\n\n");
    let (dials, before) = (scene.counter.dials.get(), scene.counter.home.read()?);
    let seen = asked(&scene, "\n\n");
    let kept =
        ["home", "libraries", "libraries", "route", "model", "ranker"].map(|step| format!("[\"{step}\",\"kept\"]"));
    let wanted = [kept.as_slice(), &["[\"start\",\"done\"]".to_owned(), "[\"ready\",null]".to_owned()]].concat();
    let told: Vec<String> = states(&seen.told)?.iter().map(ToString::to_string).collect();
    assert_eq!((seen.ready, told), (Ok(true), wanted));
    assert!(seen.said.contains("\n3 of 5  Nothing to download\n"), "{}", seen.said);
    assert_eq!((scene.counter.dials.get(), scene.counter.home.read()?), (dials, before));
    Ok(())
}

#[test]
fn a_person_who_wants_words_alone_is_told_that_no_model_starts() -> Tested {
    let scene = Scene::begin()?;
    scene.counter.home.write(&Config { model: ModelChoice::Without, ..kept() })?;
    let seen = asked(&scene, "\n\n");
    assert_eq!((seen.ready, seen.loads.len()), (Ok(true), 0), "{}", seen.said);
    assert!(seen.said.contains("\n4 of 5  No model to start\n\n5 of 5  sift is ready\n"), "{}", seen.said);
    assert!(seen.said.contains("\n  Models     none\n"), "{}", seen.said);
    Ok(())
}

#[test]
fn a_check_that_would_only_bring_the_libraries_names_them_and_no_next_call() -> Tested {
    let scene = Scene::begin()?;
    scene.counter.home.write(&Config { model: ModelChoice::Without, ..kept() })?;
    let seen = scene.run(&checking(defaults()), None);
    let libraries = labelled(ModelRoute::Cpu.word());
    assert_eq!(last(&seen.told)?, json!({"step": "ready", "ready": false, "missing": [libraries], "next": null}));
    assert_eq!((seen.ready, scene.brought(ModelRoute::Cpu)?), (Ok(false), Vec::new()));
    Ok(())
}

pub(crate) struct Broken;

impl Read for Broken {
    fn read(&mut self, _into: &mut [u8]) -> io::Result<usize> {
        Err(io::ErrorKind::PermissionDenied.into())
    }
}

impl Write for Broken {
    fn write(&mut self, _from: &[u8]) -> io::Result<usize> {
        Err(io::ErrorKind::BrokenPipe.into())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn heard(
    scene: &Scene,
    input: &mut dyn BufRead,
    said: &mut (dyn Write + Send),
    told: &mut dyn Write,
) -> Result<bool, Fault> {
    let console =
        Console { input, said, told, attended: true, screen: Screen::Lines, invoked: "sift", watched_every: BRIEF };
    scene.led(console, &SetupArguments::default(), &mut |call: &Call| scene.asked(call))
}

#[test]
fn an_answer_that_cannot_be_read_and_a_question_that_cannot_be_written_end_the_setup() -> Tested {
    let scene = Scene::begin()?;
    let unread = heard(&scene, &mut BufReader::new(Broken), &mut Vec::new(), &mut Vec::new());
    assert!(matches!(&unread, Err(Fault::Refused(why)) if why.starts_with("the answer could not be read")));
    let long = heard(&scene, &mut Cursor::new("a".repeat(5000)), &mut Vec::new(), &mut Vec::new());
    let said = "the answer could not be read, and nothing was changed: it is longer than 4096 bytes".to_owned();
    assert_eq!(long, Err(Fault::Refused(said)));
    let mute = heard(&scene, &mut Cursor::new("\n"), &mut Broken, &mut Vec::new());
    assert!(matches!(&mute, Err(Fault::Failed(why)) if why.starts_with("what setup has to say could not be written")));
    Ok(())
}

struct Closing {
    lines: usize,
}

impl Write for Closing {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let ended = String::from_utf8_lossy(buf).matches('\n').count();
        self.lines = self.lines.checked_sub(ended).ok_or(io::ErrorKind::BrokenPipe)?;
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn an_output_that_closes_after_any_line_ends_the_setup_with_the_reason() -> Tested {
    let scene = equipped()?;
    assert_eq!(asked(&scene, "\n\n").ready, Ok(true));
    let whole = asked(&scene, "\n\n");
    let [said, told] = [whole.said, whole.told].map(|text| text.matches('\n').count());
    assert_ne!((said, told), (0, 0));
    for [open, lines] in (0..said).map(|open| [open, told]).chain((0..told).map(|lines| [said, lines])) {
        let (mut screen, mut output) = (Closing { lines: open }, Closing { lines });
        let ended = heard(&scene, &mut Cursor::new("\n\n"), &mut screen, &mut output);
        let why = "what setup has to say could not be written";
        assert!(matches!(&ended, Err(Fault::Failed(reason)) if reason.starts_with(why)), "{open} {lines}: {ended:?}");
    }
    Ok(())
}

#[test]
fn answers_drawn_at_random_are_taken_or_refused_and_a_check_never_changes_anything() -> Tested {
    let scene = equipped()?;
    let mut seeded = Seeded::new(500);
    let place = text(&scene.place("data"));
    let words = [
        "",
        &place,
        "1",
        "2",
        "3",
        "gpu",
        "cpu",
        "worker",
        "tok@models.example.org:7000",
        "keep",
        "no",
        "..",
        "a=b",
        "\u{0}",
        "\"",
        "~",
        "ß",
    ];
    for round in 0..200 {
        let mut answers = String::new();
        for _ in 0..seeded.below(6) {
            answers.push_str(words.get(far(seeded.below(wide(words.len())))).copied().unwrap_or_default());
            answers.push('\n');
        }
        let ready = scene.run(&checking(SetupArguments::default()), Some(&answers)).ready;
        assert!(matches!(ready, Ok(false) | Err(Fault::Refused(_))), "{round}: {ready:?} to {answers:?}");
        assert!(!scene.counter.home.folder.try_exists()?, "{round}: {answers:?}");
        assert!(!scene.place("data").try_exists()?, "{round}: {answers:?}");
    }
    assert_eq!(scene.counter.dials.get(), 0);
    for word in words.into_iter().filter(|word| word.chars().any(char::is_alphanumeric)) {
        assert!(!Path::new(word).try_exists()?, "{word}");
    }
    Ok(())
}
