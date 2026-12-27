use std::net::TcpListener;

use sift_engine::call::{Call, Wait};
use sift_engine::model::MODEL_LOADING;
use sift_engine::reply::{ModelStatus, Reply};

use crate::meaning::{fault_of, meant, working};
use crate::rig::{Tested, status, sync};

#[test]
fn a_worker_is_called_only_where_the_certificate_named_for_it_or_this_machines_store_vouches_for_it() -> Tested {
    let kit = meant()?;
    let (engine, served) = working(&kit)?;
    let good = kit.rig.home.read()?.worker_certificate;
    let gone = kit.rig.dir.path().join("gone.pem");
    let absent = format!("the certificate named for the model worker {}: ", served.address);
    let unvouched =
        "the certificate it shows is not vouched for by a trusted one (UnknownIssuer): name the certificate";
    for (certificate, why) in [(None, unvouched), (Some(gone), absent.as_str())] {
        kit.rig.configure(|config| config.worker_certificate = certificate)?;
        let fault = fault_of(&engine)?;
        assert!(fault.starts_with("meaning: the model did not start: ") && fault.contains(why), "{fault}");
    }
    assert_eq!(served.asked(), Vec::<u64>::new());
    kit.rig.configure(|config| config.worker_certificate = good)?;
    let synced = sync(&engine, &[], Wait::Meaning)?;
    assert_eq!(synced.first().map(|one| (one.fault.clone(), one.encoded)), Some((None, 3)));
    Ok(())
}

#[test]
fn a_worker_that_nobody_started_yet_is_told_as_one_that_does_not_answer() -> Tested {
    let kit = meant()?;
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let address = listener.local_addr()?.to_string();
    drop(listener);
    kit.rig.serve(&format!("tok@{address}"))?;
    let engine = kit.rig.engine()?;
    let Reply::Loaded(models) = engine.call(&Call::Load(MODEL_LOADING))? else { return Err("a load".into()) };
    let ModelStatus::Unanswered(why) = &models.model else { return Err(format!("{models:?}").into()) };
    let told = format!("the model did not start: the model worker {address} could not be reached: ");
    assert!(why.starts_with(&told), "{why}");
    assert!(why.ends_with("; sift tries again in 30 s, or at once with `sift sync`"), "{why}");
    assert_eq!(status(&engine)?.model, models.model);
    Ok(())
}
