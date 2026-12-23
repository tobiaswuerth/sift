use std::error::Error;

use sift_engine::call::Call;
use sift_engine::home::Home;
use sift_serve::client::Caller;
use sift_serve::wire::printed::{Notice, shown};

use crate::outcome::Outcome;
use crate::start::starter;

pub(crate) fn stop(home: &Home) -> Result<Outcome, Box<dyn Error>> {
    let caller = Caller::new(home.clone(), starter()?);
    let Some(reply) = caller.reach(&Call::Stop)? else { return Ok(Outcome::whole(unneeded(home))) };
    Ok(Outcome::whole(shown(&reply)))
}

fn unneeded(home: &Home) -> String {
    let why = format!("no engine runs for {}", home.folder.display());
    Notice::new().with("stopping", None).with("why", Some(&why)).shown()
}
