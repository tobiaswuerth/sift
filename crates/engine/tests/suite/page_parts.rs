use std::path::Path;
use std::sync::Arc;

use sift_core::hash::ContentHash;
use sift_core::time::{Clock, Deadline};
use sift_engine::config::ModelChoice;
use sift_engine::engine::{Engine, Options};
use sift_model::package::Trust;
use sift_model::reading_folder::ReadingFolder;
use sift_proto::asks::{EngineAsk, PackageAt};
use sift_proto::worker::ModelKind;
use sift_store::disk::Disk;
use sift_testkit::clock::Still;
use sift_testkit::reading_models::{describer_stub, lay_stubs, lines_stub};

use crate::rig::{PATIENCE, Rig, Tested, Unplugged, options, status};
use crate::toldagent::ToldAgent;

fn at(hash: ContentHash, kind: ModelKind, folder: &Path) -> PackageAt {
    PackageAt { hash, kind, folder: folder.to_string_lossy().into_owned() }
}

fn named(folder: &Path) -> Result<ContentHash, Box<dyn std::error::Error>> {
    let name = folder.file_name().and_then(|name| name.to_str()).ok_or("a named package")?;
    Ok(ContentHash::parsed(name).ok_or("a hash for a name")?)
}

#[test]
fn a_reading_model_with_a_line_model_and_a_describer_tells_the_agent_of_each_of_them() -> Tested {
    let rig = Rig::new()?;
    let clock: Arc<dyn Clock> = Arc::<Still>::clone(&rig.clock);
    let (files, folder) = (Disk::from(Arc::clone(&clock)), rig.dir.path().join("readers"));
    lay_stubs(&files, &folder, "one")?;
    lines_stub(&files, &folder, "one")?;
    describer_stub(&files, &folder, "one")?;
    rig.configure(|config| config.reader = ModelChoice::Package(folder.clone()))?;
    let deadline = Deadline::within(clock.as_ref(), PATIENCE);
    let found = ReadingFolder::open(&files, &folder, Trust::Contents, deadline)?;
    let lines = found.lines().ok_or("a line model")?;
    let describer = found.describer().ok_or("a describing model")?;
    let agent = ToldAgent::default();
    let chosen = Options { agent: agent.own(), ..options(&rig) };
    let engine = Engine::open(rig.home, chosen, Arc::new(Unplugged))?;
    status(&engine)?;
    let uses: Vec<EngineAsk> = agent.heard().into_iter().filter(|ask| matches!(ask, EngineAsk::Uses { .. })).collect();
    let naming = |model, package, beside| EngineAsk::Uses { model, package, beside };
    let expected = [
        naming(
            1,
            at(named(found.layout())?, ModelKind::Layout, found.layout()),
            Some(at(named(lines)?, ModelKind::Lines, lines)),
        ),
        naming(2, at(found.name(), ModelKind::Reading, found.reader()), None),
        naming(3, at(named(describer)?, ModelKind::Describing, describer), None),
    ];
    assert_eq!(uses, expected);
    Ok(())
}
