use std::cell::RefCell;
use std::fs;
use std::io::{BufRead, Lines};
use std::path::Path;
use std::sync::Arc;

use sift_core::hash::ContentHash;
use sift_core::time::Clock;
use sift_encode::dial::{AgentAt, dialled};
use sift_encode::link::Wires;
use sift_model::offered::Provided;
use sift_model::provided::PROVIDED;
use sift_proto::agent::{AgentTold, HostingStands, HostingTold, MachineState};
use sift_proto::asks::{EngineAsk, PackageAt};
use sift_proto::stream::{receive, send};
use sift_proto::worker::{ModelKind, VERSION};
use sift_reach::dial::Dialer;
use sift_testkit::clock::{Still, until};
use sift_tls::trust::Trusted;

use crate::agent::{Listening, agent_in, assert_says_where_it_listens, listening, papers};
use crate::rig::{Sandbox, Tested, end_agent, sandbox, set_section, text};

const UNFETCHED: &str = "the model's files could not be fetched to the agent's machine";
const ANEW: &str = "end the engine with `sift stop`, and its next call has them fetched anew";
const ROOTLESS: &str = "this machine's store of trusted certificates gave none (";
const COMING: &str = "its files are being fetched to the agent's machine";
const NO_PACKAGE: &str = "the agent holds no files of that model, and it is none that sift provides: put its folder, \
                          named by its hash, into the agent's folder of models' files, then end the agent on its machine \
                          with `sift agent --end` and start it again";
#[cfg(windows)]
const OVERLONG: usize = 20_000;
#[cfg(unix)]
const OVERLONG: usize = 100_000;

struct FarEngine(Wires);

impl FarEngine {
    fn joined(kit: &Sandbox, address: String) -> Result<Self, Box<dyn std::error::Error>> {
        let [certificate, _] = papers(kit)?;
        let trusted = Trusted::read(&fs::read(&certificate)?, Path::new(&certificate))?;
        let clock: Arc<dyn Clock> = Arc::new(Still::default());
        let at = AgentAt { address, trusted: Some(trusted) };
        let mut far = Self(dialled(&Dialer::timed(Arc::clone(&clock)), &at, &clock)?);
        let token = fs::read_to_string(agent_in(kit).join("agent.token"))?.trim().to_owned();
        far.asks(&EngineAsk::Join { version: VERSION, token, engine: "far".to_owned() })?;
        Ok(far)
    }

    fn asks(&mut self, ask: &EngineAsk) -> std::io::Result<()> {
        send(&mut self.0.to, ask)
    }

    fn uses(&mut self, model: u32, hash: ContentHash) -> std::io::Result<()> {
        let package = PackageAt { hash, kind: ModelKind::Embedding, folder: "/elsewhere".to_owned() };
        self.asks(&EngineAsk::Uses { model, package, beside: None })
    }

    fn state(&mut self) -> Result<MachineState, Box<dyn std::error::Error>> {
        self.asks(&EngineAsk::Status)?;
        loop {
            let told = receive::<AgentTold>(&mut self.0.from)?.ok_or("the agent hung up")?;
            if let AgentTold::State(state) = told {
                return Ok(state);
            }
        }
    }

    fn hosting_once(
        &mut self,
        wanted: impl Fn(&HostingTold) -> bool,
    ) -> Result<HostingTold, Box<dyn std::error::Error>> {
        let found = RefCell::new(None);
        let far = RefCell::new(self);
        until(|| {
            let state = far.borrow_mut().state();
            let hosting = state.map(|state| state.hostings.into_iter().find(|one| wanted(one)));
            let done = !matches!(hosting, Ok(None));
            if done {
                *found.borrow_mut() = Some(hosting);
            }
            done
        });
        let hosting = found.into_inner().ok_or("a state")??;
        Ok(hosting.ok_or("a hosting")?)
    }
}

struct Served {
    far: FarEngine,
    agent: Listening,
}

fn served(kit: &Sandbox, packages: &str) -> Result<Served, Box<dyn std::error::Error>> {
    set_section(&kit.home, "agent", &format!("packages = '{packages}'"))?;
    let mut agent = listening(kit, "127.0.0.1:0")?;
    let address = assert_says_where_it_listens(kit, &mut agent)?;
    until(|| agent_in(kit).join("agent.door").is_file());
    let mut far = FarEngine::joined(kit, address)?;
    let far_cell = RefCell::new(&mut far);
    until(|| far_cell.borrow_mut().state().map_or(true, |state| !state.devices.is_empty()));
    Ok(Served { far, agent })
}

fn provided() -> Result<(&'static Provided, ContentHash), Box<dyn std::error::Error>> {
    let entry = PROVIDED.first().ok_or("a provided model")?;
    Ok((entry, ContentHash::parsed(entry.hash).ok_or("its hash")?))
}

fn line(said: &mut Lines<impl BufRead>) -> Result<String, Box<dyn std::error::Error>> {
    Ok(said.next().ok_or("a line")??)
}

#[test]
fn a_far_engines_provided_model_is_fetched_and_a_fetch_that_fails_is_told_with_its_reason() -> Tested {
    let kit = sandbox()?;
    let packages = kit.root.join("shelf");
    let (entry, hash) = provided()?;
    let mut served = served(&kit, &text(&packages))?;
    served.far.uses(1, hash)?;
    let begun = format!("sift: fetching the files of {} into {}", entry.name, packages.display());
    assert_eq!(line(&mut served.agent.said)?, begun);
    let failed = line(&mut served.agent.said)?;
    let lead = format!("sift: the files of {} could not be fetched: ", entry.name);
    let why = failed.strip_prefix(&lead).ok_or_else(|| failed.clone())?;
    assert!(why.starts_with(ROOTLESS), "{why}");
    let hosting = served.far.hosting_once(|one| one.stands != HostingStands::Fetching)?;
    assert_eq!(
        (hosting.package, hosting.stands, hosting.why),
        (hash, HostingStands::Out, format!("{UNFETCHED}: {why}; {ANEW}"))
    );
    Ok(())
}

#[test]
fn a_second_ask_for_a_package_whose_fetch_runs_starts_no_second_fetch() -> Tested {
    let kit = sandbox()?;
    let packages = text(&kit.root.join("p".repeat(OVERLONG)));
    let (entry, hash) = provided()?;
    let mut served = served(&kit, &packages)?;
    served.far.uses(1, hash)?;
    served.far.uses(2, hash)?;
    let hosting = served.far.hosting_once(|one| one.package == hash)?;
    assert_eq!((hosting.stands, hosting.why.as_str()), (HostingStands::Fetching, COMING));
    let begun = format!("sift: fetching the files of {} into {packages}", entry.name);
    assert_eq!(line(&mut served.agent.said)?, begun);
    let lead = format!("sift: the files of {} could not be fetched: ", entry.name);
    let failed = line(&mut served.agent.said)?;
    assert!(failed.starts_with(&lead), "{failed}");
    served.far.hosting_once(|one| one.stands == HostingStands::Out)?;
    end_agent(&agent_in(&kit))?;
    let rest = served.agent.said.collect::<Result<Vec<_>, _>>()?;
    assert_eq!(rest, Vec::<String>::new());
    Ok(())
}

#[test]
fn a_package_that_no_release_provides_is_absent_for_a_far_engine_and_nothing_is_fetched() -> Tested {
    let kit = sandbox()?;
    let packages = kit.root.join("shelf");
    let hash = ContentHash::of(b"a model nobody provides");
    let mut served = served(&kit, &text(&packages))?;
    served.far.uses(1, hash)?;
    let hosting = served.far.hosting_once(|one| one.package == hash)?;
    assert_eq!((hosting.stands, hosting.why.as_str()), (HostingStands::Out, NO_PACKAGE));
    end_agent(&agent_in(&kit))?;
    let rest = served.agent.said.collect::<Result<Vec<_>, _>>()?;
    assert_eq!(rest, Vec::<String>::new());
    assert!(!packages.exists());
    Ok(())
}
