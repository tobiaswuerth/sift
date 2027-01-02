use std::time::Duration;

use sift_model::libraries::{ModelRoute, RTX_PROVIDER_FILE, TENSORRT_PROVIDER_FILE};
use sift_model::priced::FormPriced;
use sift_proto::worker::{ModelForm, ModelKind};

use crate::load_guesses::{longest_load, read_for};
use crate::parts::Tested;
use crate::priced::{PAGED, Shelf, UNPREPARED, begun, guesses, prepared_form};

struct PagePrepared {
    kind: ModelKind,
    graph: &'static str,
    beside: &'static str,
    size: u32,
    bytes: u64,
}

const PREPARED: [PagePrepared; 4] = [
    PagePrepared {
        kind: ModelKind::Layout,
        graph: "graphs.cpu/layout.onnx",
        beside: "graphs.gpu/layout.onnx",
        size: 1,
        bytes: 800 << 20,
    },
    PagePrepared {
        kind: ModelKind::Lines,
        graph: "detector.onnx",
        beside: "letters.json",
        size: 16,
        bytes: 1_200 << 20,
    },
    PagePrepared {
        kind: ModelKind::Reading,
        graph: "graphs.gpu/decoder.onnx",
        beside: "graphs.cpu/decoder.onnx",
        size: 8,
        bytes: 3_400 << 20,
    },
    PagePrepared {
        kind: ModelKind::Describing,
        graph: "graphs.gpu/sight/sight.onnx",
        beside: "graphs.cpu/sight/sight.onnx",
        size: 2,
        bytes: 8_000 << 20,
    },
];

#[test]
fn a_page_model_without_an_engine_for_the_card_is_prepared_there_in_one_size() -> Tested {
    for PagePrepared { kind, graph, size, bytes, .. } in PREPARED {
        let shelf = Shelf::new();
        shelf.lay(graph, b"g")?;
        shelf.lay("engines/another-card-1.0/4x4096/engine.json", b"{\"rows\":4,\"tokens\":4096}")?;
        let [_, each, _] = guesses(kind);
        let form = FormPriced { form: prepared_form(), size, bytes, each, load: begun(kind), preparing: UNPREPARED };
        assert_eq!(shelf.readied(kind)?.forms, [form], "{kind:?}");
        assert_eq!(shelf.carded(kind)?.forms, [], "{kind:?}");
    }
    assert_eq!(PREPARED.map(|one| one.kind), PAGED);
    Ok(())
}

#[test]
fn a_page_model_with_an_engine_for_the_card_is_told_in_both_forms_each_with_its_own_load() -> Tested {
    for PagePrepared { kind, graph, size, .. } in PREPARED {
        let shelf = Shelf::new();
        shelf.lay(graph, &read_for(7))?;
        shelf.built(size)?;
        let engines = shelf.carded(kind)?;
        let told = shelf.readied(kind)?.forms;
        assert_eq!(engines.forms.iter().map(|form| form.size).collect::<Vec<_>>(), [size], "{kind:?}");
        assert_eq!(told.get(..1), Some(engines.forms.as_slice()), "{kind:?}");
        let prepared: Vec<_> = told.iter().skip(1).map(|form| (form.form.clone(), form.size, form.load)).collect();
        let load = begun(kind).saturating_add(Duration::from_millis(7));
        assert_eq!(prepared, [(prepared_form(), size, load)], "{kind:?}");
    }
    Ok(())
}

#[test]
fn a_page_model_is_prepared_from_the_graph_that_the_provider_takes_and_not_without_it() -> Tested {
    for PagePrepared { kind, beside, .. } in PREPARED {
        let shelf = Shelf::new();
        shelf.lay(beside, b"g")?;
        assert_eq!(shelf.readied(kind)?.forms, [], "{kind:?}");
    }
    Ok(())
}

#[test]
fn a_load_of_a_prepared_page_model_is_guessed_the_time_to_read_the_graph_it_is_prepared_from() -> Tested {
    for (PagePrepared { kind, graph, beside, .. }, seconds) in PREPARED.into_iter().zip([6, 6, 10, 15]) {
        let shelf = Shelf::new();
        shelf.lay(beside, &read_for(9))?;
        shelf.lay(graph, &read_for(7))?;
        let guessed = Duration::from_secs(seconds).saturating_add(Duration::from_millis(7));
        assert_eq!(longest_load(&shelf.readied(kind)?), Some(guessed), "{kind:?}");
    }
    Ok(())
}

#[test]
fn a_form_whose_provider_does_not_lie_among_the_libraries_is_withheld_and_the_provider_is_named() -> Tested {
    let (both, [engine, prepared]) =
        ([ModelRoute::TensorRt, ModelRoute::Rtx], [[ModelRoute::TensorRt], [ModelRoute::Rtx]]);
    let (of_engines, of_prepared) = (Some(TENSORRT_PROVIDER_FILE), Some(RTX_PROVIDER_FILE));
    for PagePrepared { kind, graph, .. } in PREPARED {
        let shelf = Shelf::new();
        assert_eq!(shelf.routed(kind, &[])?.withheld, None, "{kind:?}");
        shelf.lay(graph, b"g")?;
        assert_eq!(shelf.routed(kind, &[])?.withheld, of_prepared, "{kind:?}");
        shelf.built(4)?;
        let offered = |routes: &[ModelRoute]| {
            shelf.routed(kind, routes).map(|told| {
                let engines = told.forms.iter().map(|form| matches!(form.form, ModelForm::Engine { .. })).collect();
                (engines, told.withheld)
            })
        };
        let told = [offered(&both)?, offered(&engine)?, offered(&prepared)?, offered(&[])?];
        let expected =
            [(vec![true, false], None), (vec![true], of_prepared), (vec![false], of_engines), (vec![], of_engines)];
        assert_eq!(told, expected, "{kind:?}");
    }
    Ok(())
}
