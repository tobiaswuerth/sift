use std::error::Error;

use sift_engine::call::Call;
use sift_engine::door;
use sift_engine::fault::Fault;
use sift_engine::home::Home;
use sift_serve::client::Caller;
use sift_serve::wire::printed::{Notice, shown};
use sift_store::failure::Failure;
use sift_store::lock::Lock;

use crate::outcome::Outcome;
use crate::start::starter;

pub(crate) fn stop(home: &Home) -> Result<Outcome, Box<dyn Error>> {
    let caller = Caller::new(home.clone(), starter()?);
    let Some(reply) = caller.reach(&Call::Stop)? else { return Ok(Outcome::whole(unstopped(home)?)) };
    Ok(Outcome::whole(shown(&reply)))
}

fn unstopped(home: &Home) -> Result<String, Fault> {
    let folder = home.folder.display();
    if door::found(home).is_some() && matches!(Lock::hold(&home.folder), Err(Failure::Owned(_))) {
        return Err(Fault::Refused(format!(
            "an engine holds {folder}, but its door does not answer as this sift's does: it may be an older sift that \
             still runs: end its process"
        )));
    }
    Ok(Notice::new().with("stopping", None).with("why", Some(&format!("no engine runs for {folder}"))).shown())
}
