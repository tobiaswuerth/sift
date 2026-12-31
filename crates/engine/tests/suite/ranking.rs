use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use sift_core::time::{Clock, Deadline};
use sift_engine::config::{AgentNamed, ModelChoice, Secret};
use sift_engine::reply::ModelStatus;
use sift_model::package::{Package, Trust};
use sift_store::disk::Disk;
use sift_testkit::clock::{Still, until};
use sift_testkit::encoder::Fake;
use sift_testkit::tiny::{TinyModel, packaged};
use sift_testkit::vouched::hang_up_on;
use sift_testkit::vouched::papers_in;
use sift_testkit::worker::Serving;

use crate::both::unanswering;
use crate::meaning::{fault_of, meant, working};
use crate::rig::{
    NO_OWN_AGENT, PATIENCE, Rig, Tested, Wait, abandoned, answered, modelled_ranker, places, searching, settled,
    status, sync,
};

const NOTES: [(&str, &str); 3] = [
    ("short.md", "amber"),
    ("middle.md", "amber cedar delta ember fjord garnet harbor island juniper"),
    ("long.md", "amber cedar delta ember fjord garnet harbor island juniper kelp lantern"),
];

pub(crate) fn ranker_folder(rig: &Rig) -> Result<(PathBuf, sift_core::hash::ContentHash), Box<dyn std::error::Error>> {
    let folder = packaged(rig.dir.path(), TinyModel::Ranker)?;
    let clock: Arc<dyn Clock> = Arc::<Still>::clone(&rig.clock);
    let deadline = Deadline::within(clock.as_ref(), PATIENCE);
    let name = Package::open(&Disk::from(clock), &folder, Trust::Contents, deadline)?.name();
    Ok((folder, name))
}

pub(crate) fn ranking_agent(key: &str) -> Result<Serving, Box<dyn std::error::Error>> {
    Ok(Serving::start("tok", Fake::new(key))?)
}

pub(crate) fn joined(rig: &Rig, folder: &Path, served: &Serving) -> Result<(), Box<dyn std::error::Error>> {
    let agent = AgentNamed { token: Secret::new("tok"), address: served.address.clone() };
    let certificate = papers_in(rig.dir.path())?.certificate;
    rig.configure(|config| {
        config.ranker = ModelChoice::Package(folder.to_path_buf());
        (config.agent, config.agent_certificate) = (Some(agent), Some(certificate));
    })
}

#[test]
fn a_failed_ranking_model_is_kept_when_another_setting_changes_and_rebuilt_when_the_agent_does() -> Tested {
    let rig = Rig::new()?;
    let notes = rig.folder("notes", &NOTES)?;
    rig.add("notes", &notes)?;
    let (folder, _name) = ranker_folder(&rig)?;
    let place = rig.dir.path().join("away").join(folder.file_name().ok_or("a name")?);
    rig.configure(|config| config.ranker = ModelChoice::Package(place.clone()))?;
    let engine = rig.engine()?;
    sync(&engine, &[], Wait::Words)?;
    settled(&engine);
    let ModelStatus::Failed(reason) = status(&engine)?.ranker else { return Err("a failure".into()) };
    assert!(reason.contains("away"), "{reason}");
    std::fs::create_dir_all(rig.dir.path().join("away"))?;
    std::fs::rename(folder, &place)?;
    rig.configure(|config| config.listen = Some("127.0.0.1:7000".to_owned()))?;
    assert_eq!(status(&engine)?.ranker, ModelStatus::Failed(reason));
    let elsewhere = TcpListener::bind("127.0.0.1:0")?;
    let address = elsewhere.local_addr()?.to_string();
    let agent = AgentNamed::parse(&format!("tok@{address}"))?;
    hang_up_on(elsewhere, usize::MAX);
    rig.configure(|config| config.agent = Some(agent))?;
    let seen = status(&engine)?;
    let far = seen.agents.iter().find(|each| each.agent == address).and_then(|each| each.fault.clone());
    let silent = unanswering(&address, &far.ok_or("the far agent's fault")?);
    let both = format!("{silent}; this machine: {NO_OWN_AGENT}");
    assert_eq!(seen.ranker, ModelStatus::Unanswered(both));
    Ok(())
}

#[test]
fn a_search_is_ordered_by_a_ranker_joined_over_a_worker_address_and_a_new_address_starts_it_anew() -> Tested {
    let rig = Rig::new()?;
    let notes = rig.folder("notes", &NOTES)?;
    rig.add("notes", &notes)?;
    let (folder, _name) = ranker_folder(&rig)?;
    let served = ranking_agent("r")?;
    let engine = Arc::new(rig.engine()?);
    sync(&engine, &[], Wait::Words)?;
    settled(&engine);
    let query = searching(&["amber"], &[], 4_000);
    let before = answered(&engine, &query)?;
    assert_eq!(places(&before), ["notes/short.md:1-1", "notes/middle.md:1-1", "notes/long.md:1-1"]);
    joined(&rig, &folder, &served)?;
    answered(&engine, &query)?;
    modelled_ranker(&engine, |model| matches!(model, ModelStatus::Ready { .. }));
    let after = answered(&engine, &query)?;
    assert_eq!(places(&after).first().copied(), Some("notes/middle.md:1-1"));
    let elsewhere = ranking_agent("r")?;
    joined(&rig, &folder, &elsewhere)?;
    until(|| answered(&engine, &query).is_ok_and(|_| !elsewhere.asked().is_empty()));
    assert_eq!(places(&answered(&engine, &query)?).first().copied(), Some("notes/middle.md:1-1"));
    abandoned(engine);
    Ok(())
}

#[test]
fn a_package_that_stands_for_the_other_kind_of_model_in_the_settings_fails_with_the_line_to_mend() -> Tested {
    let kit = meant()?;
    let (ranker, _name) = ranker_folder(&kit.rig)?;
    kit.rig.configure(|config| {
        config.ranker = config.model.clone();
        config.model = ModelChoice::Package(ranker);
    })?;
    let engine = kit.rig.engine()?;
    let fault = fault_of(&engine)?;
    let file = kit.rig.home.folder.join("sift.toml").display().to_string();
    let named = |section: &str, why: &str| {
        let advice = "write another folder there, or take the line out and run `sift setup`";
        format!("the line `package` under `[{section}]` in {file}: {why}; {advice}")
    };
    let ranks = named("model", "this model ranks and does not encode: it belongs under `[ranker]`");
    assert!(fault.contains(&ranks), "{fault}");
    engine.call(&searching(&["amber"], &[], 4_000))?;
    until(|| status(&engine).is_ok_and(|seen| matches!(seen.ranker, ModelStatus::Failed(_))));
    let encodes = named("ranker", "this model encodes and does not rank: it belongs under `[model]`");
    assert_eq!(status(&engine)?.ranker, ModelStatus::Failed(encodes));
    Ok(())
}

#[test]
fn a_ranking_model_that_cannot_start_shows_as_failed_and_a_search_says_ranking_was_left_out() -> Tested {
    let kit = meant()?;
    let (engine, _served) = working(&kit)?;
    kit.rig.configure(|config| config.ranker = ModelChoice::Package(kit.rig.dir.path().join("no-ranker")))?;
    sync(&engine, &[], Wait::Meaning)?;
    settled(&engine);
    let found = answered(&engine, &searching(&["amber"], &[], 4_000))?;
    let ModelStatus::Failed(failed) = status(&engine)?.ranker else { return Err("a failure".into()) };
    assert!(failed.contains("no-ranker"), "{failed}");
    assert_eq!(found.partial, Some(format!("ranking was left out: {failed}")));
    Ok(())
}
