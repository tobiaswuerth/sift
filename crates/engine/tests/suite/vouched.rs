use std::net::TcpListener;
use std::sync::Arc;

use sift_engine::call::{Call, Wait};
use sift_engine::engine::Engine;
use sift_engine::models::MODEL_LOADING;
use sift_engine::reply::Reply;
use sift_testkit::encoder::Fake;
use sift_testkit::worker::Serving;

use crate::meaning::meant;
use crate::rig::{Tested, served_by, status, sync};

fn far_fault(engine: &Engine) -> Result<String, Box<dyn std::error::Error>> {
    let shown = status(engine)?.agents.pop().ok_or("the agent the settings name")?;
    Ok(shown.fault.ok_or("a fault of that agent")?)
}

#[test]
fn an_agent_is_called_only_where_the_certificate_named_for_it_or_this_machines_store_vouches_for_it() -> Tested {
    let kit = meant()?;
    let served = Serving::start("tok", Fake::new("m"))?;
    served_by(&kit.rig, &served)?;
    let engine = Arc::new(kit.rig.engine()?);
    let good = kit.rig.home.read()?.agent_certificate;
    let gone = kit.rig.dir.path().join("gone.pem");
    let absent = format!("the certificate named for the agent {}: ", served.address);
    let unvouched =
        "the certificate it shows is not vouched for by a trusted one (UnknownIssuer): name the certificate";
    for (certificate, why) in [(None, unvouched), (Some(gone), absent.as_str())] {
        kit.rig.configure(|config| config.agent_certificate = certificate)?;
        let fault = far_fault(&engine)?;
        assert!(fault.contains(why), "{fault}");
    }
    assert_eq!(served.asked(), Vec::new());
    kit.rig.configure(|config| config.agent_certificate = good)?;
    let synced = sync(&engine, &[], Wait::Meaning)?;
    assert_eq!(synced.first().map(|one| (one.fault.clone(), one.encoded)), Some((None, 3)));
    Ok(())
}

#[test]
fn an_agent_that_nobody_started_yet_is_told_as_one_that_could_not_be_reached() -> Tested {
    let kit = meant()?;
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let address = listener.local_addr()?.to_string();
    drop(listener);
    kit.rig.serve(&format!("tok@{address}"))?;
    let engine = kit.rig.engine()?;
    let Reply::Loaded(_) = engine.call(&Call::Load(MODEL_LOADING))? else { return Err("a load".into()) };
    let why = far_fault(&engine)?;
    assert_eq!(status(&engine)?.agents.pop().map(|shown| shown.refused), Some(false));
    let told = format!("the agent {address} that runs the models could not be reached: ");
    assert!(why.starts_with(&told), "{why}");
    Ok(())
}
