use sift_agent::devices::DeviceReader;
use sift_agent::known::{CardsRead, DeviceRead, Pricer};
use sift_core::hash::ContentHash;
use sift_model::unfit::Unfit;
use sift_plan::hosting::DevicePlace;
use sift_proto::asks::PackageAt;
use sift_proto::worker::ModelKind;
use sift_testkit::machine::{FakeDevices, FakePricer};

type Tested = Result<(), Box<dyn std::error::Error>>;

#[test]
fn a_fake_pricer_that_refuses_gives_its_reason_instead_of_a_price() -> Tested {
    let device = FakeDevices::default().read().devices.into_iter().next().ok_or("a device")?;
    let folder = "fictional/model".to_owned();
    let package = PackageAt { hash: ContentHash::of(folder.as_bytes()), kind: ModelKind::Embedding, folder };
    let refusing = FakePricer { refused: Some("nothing to price yet".to_owned()), ..FakePricer::default() };
    let refused = refusing.priced(&package, &device).err();
    assert_eq!(refused, Some(Unfit::Config("nothing to price yet".to_owned())));
    Ok(())
}

#[test]
fn fake_devices_give_the_processor_first_and_their_cards_with_the_reading_after_it() {
    let named =
        |place, name: &str| DeviceRead { place, name: name.to_owned(), driver: String::new(), total: 10, free: 5 };
    let (card, processor) = (named(DevicePlace::Card(0), "a card"), named(DevicePlace::Processor, "a processor"));
    let mut devices = FakeDevices::default();
    devices.set(vec![card.clone(), processor.clone()]);
    let first = devices.first();
    assert_eq!((first.devices, first.cards), (vec![processor.clone()], CardsRead::Awaited));
    let read = devices.read();
    assert_eq!((read.devices, read.cards), (vec![card, processor], CardsRead::Done));
}
