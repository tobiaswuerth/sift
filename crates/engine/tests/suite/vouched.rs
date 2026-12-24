use sift_engine::call::Wait;

use crate::meaning::{fault_of, meant, working};
use crate::rig::{Tested, sync};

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
