use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use sift_core::time::{Clock, Deadline};
use sift_model::formula::Purpose;
use sift_model::priced::{DevicePriced, FormPriced, MOST_FORMS, ModelPriced, PricedFor, priced};
use sift_model::rung::Rung;
use sift_model::unfit::Unfit;
use sift_proto::worker::{ModelForm, ModelKind};
use sift_store::failure::Failure;
use sift_store::files::Files;
use sift_testkit::clock::Still;
use sift_testkit::memory::{Memory, refuse_a_read};

use crate::parts::Tested;

const PACKAGE: &str = "package";
const CARD_GRAPH: &str = "graphs.gpu/model.onnx";
const CARD: &str = "Fictional GPU 9000";
const BUILT: &str = "fictional-gpu-9000-1.0";
const ROWED: [(ModelKind, Purpose); 2] =
    [(ModelKind::Embedding, Purpose::Embedding), (ModelKind::Ranking, Purpose::Ranking)];
const PAGED: [ModelKind; 4] = [ModelKind::Layout, ModelKind::Lines, ModelKind::Reading, ModelKind::Describing];

struct Shelf {
    files: Memory,
    deadline: Deadline,
}

impl Shelf {
    fn new() -> Self {
        let clock: Arc<dyn Clock> = Arc::new(Still::default());
        let deadline = Deadline::within(clock.as_ref(), Duration::from_secs(60));
        Self { files: Memory::from(clock), deadline }
    }

    fn lay(&self, at: &str, bytes: &[u8]) -> Result<(), Failure> {
        self.files.write(&Path::new(PACKAGE).join(at), bytes)
    }

    fn rung(&self, at: &str, rows: u32) -> Result<(), Failure> {
        let record = format!("{{\"rows\":{rows},\"tokens\":4096}}");
        self.lay(&format!("engines/{BUILT}/{at}/engine.json"), record.as_bytes())
    }

    fn built(&self, rows: u32) -> Result<(), Failure> {
        self.rung(&format!("{rows}x4096"), rows)
    }

    fn priced_on(&self, kind: ModelKind, rows: u32, device: DevicePriced<'_>) -> Result<ModelPriced, Unfit> {
        let model = PricedFor { package: Path::new(PACKAGE), kind, rows, longest: 4096 };
        priced(&self.files, &model, device, self.deadline)
    }

    fn carded(&self, kind: ModelKind) -> Result<ModelPriced, Unfit> {
        self.priced_on(kind, 32, DevicePriced { card: Some(CARD), prepared: false, threads: 4 })
    }

    fn readied(&self, kind: ModelKind) -> Result<ModelPriced, Unfit> {
        self.priced_on(kind, 32, DevicePriced { card: Some(CARD), prepared: true, threads: 4 })
    }

    fn bare(&self, kind: ModelKind, rows: u32, threads: u32) -> Result<ModelPriced, Unfit> {
        self.priced_on(kind, rows, DevicePriced { card: None, prepared: true, threads })
    }
}

fn folder(at: &str) -> String {
    Path::new(PACKAGE).join("engines").join(BUILT).join(at).to_string_lossy().into_owned()
}

fn engine(rows: u32, bytes: u64, each: f64) -> FormPriced {
    let folder = folder(&format!("{rows}x4096"));
    FormPriced { form: ModelForm::Engine { folder }, size: rows, bytes, each }
}

fn reckoned(rows: u32, kind: Purpose) -> u64 {
    Rung { rows, tokens: 4096 }.needs(kind)
}

fn guesses(kind: ModelKind) -> [f64; 3] {
    match kind {
        ModelKind::Embedding | ModelKind::Ranking => [1.0 / 377_695.0, 1.0 / 284_454.0, 1.0 / 1_119.0],
        ModelKind::Layout => [1.0 / 535.0, 1.0, 1.0],
        ModelKind::Lines => [1.0 / 127.0, 2.0, 2.0],
        ModelKind::Reading => [0.02, 20.0, 20.0],
        ModelKind::Describing => [1.0, 90.0, 90.0],
    }
}

#[test]
fn a_card_gets_one_form_for_each_recorded_rung_in_the_order_of_their_rows() -> Tested {
    for (kind, purpose) in ROWED {
        let shelf = Shelf::new();
        shelf.built(16)?;
        shelf.built(4)?;
        shelf.built(32)?;
        let [guess, ..] = guesses(kind);
        let forms = vec![
            engine(4, reckoned(4, purpose), guess),
            engine(16, reckoned(16, purpose), guess),
            engine(32, reckoned(32, purpose), guess),
        ];
        assert_eq!(shelf.carded(kind)?.forms, forms);
    }
    Ok(())
}

#[test]
fn a_page_model_takes_what_its_plans_hold_and_keeps_the_first_guess() -> Tested {
    for kind in PAGED {
        let shelf = Shelf::new();
        shelf.built(1)?;
        shelf.built(2)?;
        for (at, length) in
            [("1x4096/engine.plan", 70), ("1x4096/step/engine.plan", 300), ("1x4096/sight/engine.plan", 200)]
        {
            shelf.lay(&format!("engines/{BUILT}/{at}"), &vec![0; length])?;
        }
        shelf.lay(&format!("engines/{BUILT}/1x4096/context.onnx"), &[0; 9_000])?;
        shelf.lay(&format!("engines/{BUILT}/2x4096/engine.plan"), &[0; 40])?;
        let [guess, ..] = guesses(kind);
        let forms = vec![engine(1, 570, guess), engine(2, 40, guess)];
        assert_eq!(shelf.readied(kind)?.forms, forms);
    }
    Ok(())
}

#[test]
fn a_card_without_recorded_engines_has_no_engine_form() -> Tested {
    let shelf = Shelf::new();
    assert_eq!(shelf.carded(ModelKind::Embedding)?.forms, []);
    shelf.lay("engines/another-card-1.0/4x4096/engine.json", b"{\"rows\":4,\"tokens\":4096}")?;
    shelf.lay(&format!("engines/{BUILT}/4x4096/engine.plan"), &[0; 8])?;
    shelf.lay(&format!("engines/{BUILT}/notarung/engine.json"), b"{}")?;
    for kind in PAGED {
        assert_eq!(shelf.readied(kind)?.forms, []);
    }
    assert_eq!(shelf.carded(ModelKind::Ranking)?.forms, []);
    Ok(())
}

#[test]
fn the_prepared_form_is_added_for_a_model_that_embeds_or_ranks_and_takes_more_rows_than_the_engines() -> Tested {
    for (kind, purpose) in ROWED {
        let shelf = Shelf::new();
        shelf.lay(CARD_GRAPH, b"g")?;
        let [_, guess, _] = guesses(kind);
        let prepared =
            |size: u32| FormPriced { form: ModelForm::Prepared, size, bytes: reckoned(size, purpose), each: guess };
        assert_eq!(shelf.readied(kind)?.forms, [prepared(32)]);
        shelf.built(4)?;
        shelf.built(16)?;
        let forms = shelf.readied(kind)?.forms;
        assert_eq!(forms.iter().map(|form| form.size).collect::<Vec<_>>(), [4, 16, 17]);
        assert_eq!(forms.last(), Some(&prepared(17)));
        assert_eq!(shelf.carded(kind)?.forms.len(), 2);
    }
    Ok(())
}

#[test]
fn a_package_without_the_graph_for_cards_is_given_no_prepared_form() -> Tested {
    let shelf = Shelf::new();
    assert_eq!(shelf.readied(ModelKind::Embedding)?.forms, []);
    shelf.built(4)?;
    let sizes: Vec<u32> = shelf.readied(ModelKind::Embedding)?.forms.iter().map(|form| form.size).collect();
    assert_eq!(sizes, [4]);
    Ok(())
}

#[test]
fn no_rows_still_make_a_form_of_one_row() -> Tested {
    let shelf = Shelf::new();
    shelf.lay(CARD_GRAPH, b"g")?;
    let device = DevicePriced { card: Some(CARD), prepared: true, threads: 1 };
    let forms = shelf.priced_on(ModelKind::Embedding, 0, device)?.forms;
    let one: Vec<_> = forms.iter().map(|form| (form.size, form.bytes)).collect();
    assert_eq!(one, [(1, reckoned(1, Purpose::Embedding))]);
    Ok(())
}

#[test]
fn the_largest_rung_is_priced_and_one_beyond_it_is_refused() -> Tested {
    let shelf = Shelf::new();
    shelf.built(1_024)?;
    let forms = shelf.carded(ModelKind::Embedding)?.forms;
    assert_eq!(
        forms.iter().map(|form| (form.size, form.bytes)).collect::<Vec<_>>(),
        [(1_024, reckoned(1_024, Purpose::Embedding))]
    );
    shelf.built(1_025)?;
    let refused = shelf.carded(ModelKind::Embedding);
    assert!(matches!(refused, Err(Unfit::Record(_))), "{refused:?}");
    Ok(())
}

#[test]
fn no_more_than_the_most_forms_are_told_the_smallest_first() -> Tested {
    let shelf = Shelf::new();
    let most = u32::try_from(MOST_FORMS)?;
    for rows in 1..=most.saturating_add(2) {
        shelf.built(rows)?;
    }
    let sizes: Vec<u32> = shelf.carded(ModelKind::Embedding)?.forms.iter().map(|form| form.size).collect();
    assert_eq!(sizes, (1..=most).collect::<Vec<_>>());
    Ok(())
}

#[test]
fn without_a_card_the_processor_runs_the_graph_on_its_threads() -> Tested {
    let shelf = Shelf::new();
    shelf.lay("package.json", &[b' '; 7])?;
    shelf.lay("graphs.cpu/model.onnx", &[b' '; 40])?;
    shelf.lay("graphs.cpu/weights.safetensors", &[b' '; 60])?;
    shelf.built(4)?;
    for (rows, threads, size, used) in [(0, 0, 1, 1), (3, 6, 3, 6), (8, 1, 8, 1), (100, 2, 8, 2)] {
        for (kind, _) in ROWED {
            let [.., guess] = guesses(kind);
            let form = ModelForm::Graph { threads: used };
            let expected = FormPriced { form, size, bytes: 100, each: guess };
            assert_eq!(shelf.bare(kind, rows, threads)?.forms, [expected]);
        }
    }
    for kind in PAGED {
        let [.., guess] = guesses(kind);
        let expected = FormPriced { form: ModelForm::Graph { threads: 3 }, size: 8, bytes: 100, each: guess };
        assert_eq!(shelf.bare(kind, 1, 3)?.forms, [expected]);
    }
    Ok(())
}

#[test]
fn the_processor_form_takes_the_files_of_the_processor_graph_and_of_its_parts_alone() -> Tested {
    let shelf = Shelf::new();
    for (at, length) in [
        ("package.json", 1),
        ("tokenizer.json", 2),
        ("graphs.gpu/weights.safetensors", 4),
        ("graphs.cpu/model.onnx", 8),
        ("graphs.cpu/step/weights.safetensors", 16),
    ] {
        shelf.lay(at, &vec![0; length])?;
    }
    let bytes: Vec<u64> = shelf.bare(ModelKind::Embedding, 8, 4)?.forms.iter().map(|form| form.bytes).collect();
    assert_eq!(bytes, [24]);
    Ok(())
}

#[test]
fn a_package_without_a_processor_graph_is_unfit_there_and_still_priced_on_a_card_with_engines() -> Tested {
    let shelf = Shelf::new();
    shelf.lay("package.json", &[b' '; 7])?;
    shelf.lay("tokenizer.json", &[b' '; 9])?;
    shelf.built(4)?;
    let unfit = Unfit::Part {
        file: "graphs.cpu".to_owned(),
        what: "holds no graph on this machine, which keeps only what the engine reads of the model".to_owned(),
    };
    let wanted = format!("{:?}", Err::<ModelPriced, _>(unfit));
    for (kind, _) in ROWED {
        assert_eq!(format!("{:?}", shelf.bare(kind, 8, 4)), wanted, "{kind:?}");
    }
    for kind in PAGED {
        let [.., guess] = guesses(kind);
        let unweighed = FormPriced { form: ModelForm::Graph { threads: 4 }, size: 8, bytes: 0, each: guess };
        assert_eq!(shelf.bare(kind, 8, 4)?.forms, [unweighed], "{kind:?}");
    }
    let sizes: Vec<u32> = shelf.carded(ModelKind::Embedding)?.forms.iter().map(|form| form.size).collect();
    assert_eq!(sizes, [4]);
    Ok(())
}

#[test]
fn each_kind_of_model_is_guessed_its_own_load_time() -> Tested {
    let loads = [
        (ModelKind::Embedding, 4),
        (ModelKind::Ranking, 4),
        (ModelKind::Layout, 6),
        (ModelKind::Lines, 6),
        (ModelKind::Reading, 10),
        (ModelKind::Describing, 15),
    ];
    for (kind, seconds) in loads {
        let shelf = Shelf::new();
        shelf.lay("graphs.cpu/model.onnx", b"g")?;
        assert_eq!(shelf.bare(kind, 1, 1)?.load, Duration::from_secs(seconds));
    }
    Ok(())
}

#[test]
fn a_record_that_does_not_tell_is_refused_with_its_fault() -> Tested {
    let cases: [(&str, &[u8], &str); 2] =
        [("engine.json", b"{}", "lacks `rows`"), ("engine.json", b"not json", "engine")];
    for (record, bytes, told) in cases {
        let shelf = Shelf::new();
        shelf.lay(&format!("engines/{BUILT}/4x4096/{record}"), bytes)?;
        let said = shelf.readied(ModelKind::Embedding).map_err(|unfit| unfit.to_string());
        assert!(said.as_ref().is_err_and(|said| said.contains(told)), "{record}: {said:?}");
    }
    Ok(())
}

#[test]
fn a_record_that_cannot_be_read_is_told_as_unreadable() -> Tested {
    let shelf = Shelf::new();
    shelf.built(4)?;
    refuse_a_read(&shelf.files.faults, "engine.json");
    let refused = shelf.carded(ModelKind::Embedding);
    assert!(matches!(refused, Err(Unfit::Unreadable(_))), "{refused:?}");
    Ok(())
}

#[test]
fn a_note_of_a_trial_that_still_lies_beside_an_engine_counts_for_nothing() -> Tested {
    let shelf = Shelf::new();
    shelf.built(4)?;
    shelf.lay(&format!("engines/{BUILT}/4x4096/trial.json"), b"not json")?;
    let [guess, ..] = guesses(ModelKind::Embedding);
    let forms = [engine(4, reckoned(4, Purpose::Embedding), guess)];
    assert_eq!(shelf.carded(ModelKind::Embedding)?.forms, forms);
    Ok(())
}

#[test]
fn the_prepared_form_is_kept_when_there_are_more_engines_than_forms_are_told() -> Tested {
    let shelf = Shelf::new();
    shelf.lay(CARD_GRAPH, b"g")?;
    let most = u32::try_from(MOST_FORMS)?;
    for rows in 1..=most.saturating_add(2) {
        shelf.built(rows)?;
    }
    let forms = shelf.readied(ModelKind::Embedding)?.forms;
    let sizes: Vec<u32> = forms.iter().map(|form| form.size).collect();
    assert_eq!(sizes, (1..most).chain([most.saturating_add(3)]).collect::<Vec<_>>());
    assert_eq!(forms.last().map(|form| form.form.clone()), Some(ModelForm::Prepared));
    Ok(())
}

const READ_IN_A_MILLISECOND: usize = 268_436;

fn read_for(milliseconds: usize) -> Vec<u8> {
    vec![0; READ_IN_A_MILLISECOND.saturating_mul(milliseconds)]
}

const fn guessed(milliseconds: u64) -> Duration {
    Duration::from_secs(4).saturating_add(Duration::from_millis(milliseconds))
}

#[test]
fn a_load_on_a_card_is_guessed_the_time_to_read_its_longest_plan_and_not_what_the_engine_holds() -> Tested {
    for (kind, purpose) in ROWED {
        let shelf = Shelf::new();
        for (rows, milliseconds) in [(4, 3), (16, 2)] {
            shelf.built(rows)?;
            shelf.lay(&format!("engines/{BUILT}/{rows}x4096/engine.plan"), &read_for(milliseconds))?;
        }
        let priced = shelf.carded(kind)?;
        let held: Vec<u64> = priced.forms.iter().map(|form| form.bytes).collect();
        assert_eq!((held, priced.load), (vec![reckoned(4, purpose), reckoned(16, purpose)], guessed(3)));
    }
    Ok(())
}

#[test]
fn a_load_on_the_processor_is_guessed_the_time_to_read_the_weights_of_its_graph() -> Tested {
    let shelf = Shelf::new();
    shelf.lay(CARD_GRAPH, &read_for(9))?;
    shelf.lay("graphs.cpu/weights.safetensors", &read_for(100))?;
    assert_eq!(shelf.bare(ModelKind::Embedding, 8, 4)?.load, guessed(100));
    Ok(())
}

#[test]
fn a_load_of_the_prepared_form_is_guessed_the_time_to_read_the_weights_of_the_cards_graph() -> Tested {
    let shelf = Shelf::new();
    shelf.built(4)?;
    shelf.lay(&format!("engines/{BUILT}/4x4096/engine.plan"), &read_for(3))?;
    shelf.lay(CARD_GRAPH, &read_for(7))?;
    let loads = [shelf.carded(ModelKind::Embedding)?.load, shelf.readied(ModelKind::Embedding)?.load];
    assert_eq!(loads, [guessed(3), guessed(7)]);
    Ok(())
}
