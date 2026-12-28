use sift_engine::config::Config;
use sift_engine::fault::Fault;
use sift_engine::home::{Home, standing};
use sift_model::libraries::ModelRoute;
use sift_model::offered::Provided;
use sift_model::package::Trust;

use crate::arguments::{Away, SetupArguments};
use crate::home::{Abode, home_ready};
use crate::models::{RemoteRun, agent_at, vouched};
use crate::named::Packages;
use crate::setup::console::Console;
use crate::setup::directions::{Course, Scout};
use crate::setup::dwelling::{Dwelling, Housing, Proposal};
use crate::setup::plan::Findings;
use crate::setup::questions::siting;
use crate::setup::siting::Siting;

const ON_THE_GPU: &str = "The GPU runs the models";
const ON_THE_PROCESSOR: &str = "The processor runs the models";
const ELSEWHERE: &str = "Another machine runs the models";
const UNATTENDED: &str = "nobody is here to ask, and nothing was changed: say what runs the models with --device gpu, \
                          --device cpu or --agent TOKEN@HOST:PORT, or take what fits this machine with --defaults";
const AGENT_UNNAMED: &str = "--certificate vouches for an agent, and none is named: give --agent TOKEN@HOST:PORT too";

#[derive(Clone, Copy)]
pub struct Premises<'a> {
    pub housing: Housing<'a>,
    pub entries: &'a [Provided],
    pub scout: &'a Scout<'a>,
}

pub struct Answers {
    dwelling: Dwelling,
    siting: Siting,
}

impl Away {
    fn siting(&self, home: &Home) -> Result<Option<Siting>, Fault> {
        let Some(written) = &self.agent else {
            return if self.certificate.is_some() { Err(Fault::refused(AGENT_UNNAMED)) } else { Ok(None) };
        };
        let certificate = vouched(home, self.certificate.clone())?;
        Ok(Some(Siting::Away(RemoteRun { agent: agent_at(written)?, certificate })))
    }
}

fn mark(console: &mut Console<'_>, findings: &Findings<'_>, siting: &Siting) -> Result<(), Fault> {
    if !console.attended {
        return Ok(());
    }
    let title = |course: Course<'_>| {
        let title = if course.route == ModelRoute::Cpu { ON_THE_PROCESSOR } else { ON_THE_GPU };
        format!("{title}{}", course.why.map_or_default(|why| format!("\n  {why}")))
    };
    let course = findings.plan(siting)?.course;
    console.title(1, &course.map_or_else(|| ELSEWHERE.to_owned(), title))
}

fn sited(console: &mut Console<'_>, findings: &Findings<'_>, flags: &SetupArguments) -> Result<Siting, Fault> {
    let flagged = flags.away.siting(findings.packages.home)?.or_else(|| flags.device.map(Siting::Here));
    let as_set = || Siting::as_set(&findings.config);
    let Some(chosen) = flagged.or_else(|| flags.defaults.then(as_set)) else {
        if console.attended {
            return siting(console, findings);
        }
        return if findings.settled() { Ok(as_set()) } else { Err(Fault::refused(UNATTENDED)) };
    };
    mark(console, findings, &chosen)?;
    Ok(chosen)
}

fn proposed_settings(console: &mut Console<'_>, home: &Home) -> Result<Config, Fault> {
    match standing(home) {
        Ok(standing) => Ok(standing.config),
        Err(fault) => {
            console.say(&fault.to_string())?;
            Ok(Config::default())
        }
    }
}

impl Answers {
    #[must_use]
    pub const fn dwelling(&self) -> &Dwelling {
        &self.dwelling
    }

    pub(crate) const fn siting(&self) -> &Siting {
        &self.siting
    }

    pub fn sought(
        console: &mut Console<'_>,
        premises: Premises<'_>,
        abode: Abode,
        flags: &SetupArguments,
    ) -> Result<Self, Fault> {
        let Premises { housing, entries, scout } = premises;
        let proposal = Proposal::sought(console, housing, abode, flags)?;
        let home = housing(&proposal.folder);
        let config = if proposal.asks {
            proposed_settings(console, &home)?
        } else {
            home_ready(&home.folder)?;
            home.read()?
        };
        let packages = Packages { home: &home, entries, trust: Trust::Name };
        let siting = sited(console, &Findings::over(packages, config, scout), flags)?;
        let dwelling = proposal.settled(console, housing)?;
        Ok(Self { dwelling, siting })
    }
}
