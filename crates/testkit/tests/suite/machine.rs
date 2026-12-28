use sift_agent::devices::DeviceReader;
use sift_agent::known::Pricer;
use sift_core::hash::ContentHash;
use sift_model::unfit::Unfit;
use sift_proto::asks::PackageAt;
use sift_proto::worker::ModelKind;
use sift_testkit::machine::{FakeDevices, FakePricer};

type Tested = Result<(), Box<dyn std::error::Error>>;

#[test]
fn a_fake_pricer_that_refuses_gives_its_reason_instead_of_a_price() -> Tested {
    let device = FakeDevices::default().read().into_iter().next().ok_or("a device")?;
    let folder = "fictional/model".to_owned();
    let package = PackageAt { hash: ContentHash::of(folder.as_bytes()), kind: ModelKind::Embedding, folder };
    let refusing = FakePricer { refused: Some("nothing to price yet".to_owned()), ..FakePricer::default() };
    let refused = refusing.priced(&package, &device).err();
    assert_eq!(refused, Some(Unfit::Config("nothing to price yet".to_owned())));
    Ok(())
}
