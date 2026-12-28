use sift_core::hash::ContentHash;
use sift_model::provided::PROVIDED;
use sift_proto::agent::{AgentHeld, HostingStands, HostingTold, MachineState};
use sift_serve::agent::parting::Parting;

fn hosting(package: ContentHash, card: Option<u32>, stands: HostingStands) -> HostingTold {
    HostingTold { package, card, stands, size: 8, bytes: 300, why: "\u{202e}a search\nasks for it\u{7}".to_owned() }
}

fn said(hostings: Vec<HostingTold>, engines: u64, calls: u64) -> String {
    let state = MachineState { devices: Vec::new(), hostings };
    Parting::Held(AgentHeld { state, engines, calls }).said()
}

fn provided(place: usize) -> Result<ContentHash, &'static str> {
    PROVIDED.get(place).and_then(|entry| ContentHash::parsed(entry.hash)).ok_or("a provided model")
}

#[test]
fn an_agent_that_held_nothing_says_so_and_one_that_told_nothing_only_ended() {
    assert_eq!(said(Vec::new(), 0, 0), "the agent ended: it held no model and no engine was joined");
    assert_eq!(Parting::Untold.said(), "the agent ended");
    assert_eq!(Parting::Unneeded.said(), "no agent runs for this folder");
}

#[test]
fn a_model_is_told_by_its_name_or_its_hash_and_by_the_device_it_lay_on() -> Result<(), &'static str> {
    let name = PROVIDED.first().ok_or("a provided model")?.name;
    let own = ContentHash::of(b"a model of one's own");
    let one = said(vec![hosting(provided(0)?, Some(0), HostingStands::In)], 1, 1);
    assert_eq!(
        one,
        format!("the agent ended: it held the model {name} on GPU 0; an engine was joined and a call was cut off")
    );
    let loading = vec![hosting(own, None, HostingStands::In), hosting(provided(0)?, Some(1), HostingStands::Loading)];
    let two = format!("the agent ended: it held the models {own} on the processor and {name} still loading on GPU 1");
    assert_eq!(said(loading.clone(), 0, 0), two);
    assert_eq!(said(loading, 2, 0), format!("{two}; 2 engines were joined"));
    Ok(())
}

#[test]
fn what_an_agent_held_is_told_in_the_same_words_after_another_beginning() {
    let held = Parting::Held(AgentHeld { engines: 1, calls: 1, ..AgentHeld::default() });
    let told = "another ended: an engine was joined and a call was cut off";
    assert_eq!(held.told_after("another ended"), told);
    assert_eq!(Parting::Untold.told_after("another ended"), "another ended");
}

#[test]
fn a_model_that_was_leaving_is_told_as_held_and_one_that_lay_nowhere_is_not() {
    let own = ContentHash::of(b"a model of one's own");
    let leaving = vec![hosting(own, Some(0), HostingStands::Leaving)];
    assert_eq!(said(leaving, 0, 0), format!("the agent ended: it held the model {own} on GPU 0"));
    let hostings = [HostingStands::Out, HostingStands::Awaited].map(|stands| hosting(own, None, stands)).to_vec();
    assert_eq!(said(hostings.clone(), 0, 0), "the agent ended: it held no model and no engine was joined");
    assert_eq!(said(hostings, 1, 3), "the agent ended: an engine was joined and 3 calls were cut off");
}

#[test]
fn a_download_that_the_end_cut_off_is_told_by_the_name_of_its_model() -> Result<(), &'static str> {
    let name = PROVIDED.first().ok_or("a provided model")?.name;
    let own = |number: u8| ContentHash::of(&[number]);
    let coming = |package| hosting(package, None, HostingStands::Fetching);
    let one = said(vec![coming(provided(0)?)], 0, 0);
    assert_eq!(one, format!("the agent ended: the download of {name} was cut off"));
    let beside = said(vec![hosting(own(1), Some(0), HostingStands::In), coming(own(2))], 1, 0);
    let (lay, came) = (own(1), own(2));
    assert_eq!(
        beside,
        format!(
            "the agent ended: it held the model {lay} on GPU 0; the download of {came} was cut off; an engine was \
             joined"
        )
    );
    let many = said((1..=5).map(|number| coming(own(number))).collect(), 0, 0);
    let named = format!("{}, {}, {} and 2 more", own(1), own(2), own(3));
    assert_eq!(many, format!("the agent ended: the downloads of {named} were cut off"));
    Ok(())
}

#[test]
fn a_model_on_several_devices_is_told_once_with_all_of_them() {
    let (own, other) = (ContentHash::of(b"a model of one's own"), ContentHash::of(b"another"));
    let lay = |card| hosting(own, card, HostingStands::In);
    let two = said(vec![lay(Some(0)), lay(Some(1))], 0, 0);
    assert_eq!(two, format!("the agent ended: it held the model {own} on GPU 0 and GPU 1"));
    let mixed = vec![
        lay(Some(0)),
        hosting(other, None, HostingStands::In),
        hosting(own, Some(1), HostingStands::Loading),
        hosting(own, Some(2), HostingStands::Leaving),
    ];
    assert_eq!(
        said(mixed, 0, 0),
        format!(
            "the agent ended: it held the models {own} on GPU 0 and GPU 2 and still loading on GPU 1 and {other} on \
             the processor"
        )
    );
    let many = said((0..64).map(|card| lay(Some(card))).collect(), 0, 0);
    assert_eq!(many, format!("the agent ended: it held the model {own} on GPU 0, GPU 1, GPU 2 and 61 more"));
}

#[test]
fn three_models_are_named_and_the_others_counted() {
    let own = |number: u32| ContentHash::of(&number.to_le_bytes());
    let lay = |number: u32| (0..2).map(move |card| hosting(own(number), Some(card), HostingStands::In));
    let models = |count: u32| (0..count).flat_map(lay).collect::<Vec<_>>();
    let on = |number: u32| format!("{} on GPU 0 and GPU 1", own(number));
    let three = format!("the agent ended: it held the models {}, {} and {}", on(0), on(1), on(2));
    assert_eq!(said(models(3), 0, 0), three);
    let more = format!("the agent ended: it held the models {}, {}, {} and 509 more", on(0), on(1), on(2));
    assert_eq!(said(models(512), 0, u64::MAX), format!("{more}; {} calls were cut off", u64::MAX));
}
