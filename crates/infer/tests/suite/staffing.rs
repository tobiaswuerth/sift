use std::num::NonZeroU32;

use sift_infer::session::staffing::{Staffing, threads};
use sift_model::libraries::ModelRoute;
use sift_proto::message::Message;
use sift_sched::pool::cores;
use sift_testkit::tiny::TinyModel;

use crate::Tested;
use crate::binary::{hello, run};
use crate::rig::{model, model_folder};
use crate::session::runtime;

#[test]
fn the_runtime_gets_the_threads_that_were_named_and_never_more_than_one_for_each_core() -> Tested {
    let given = |most: Option<u32>| {
        let staffing = Staffing { most: most.and_then(NonZeroU32::new) };
        Ok::<_, Box<dyn std::error::Error>>(threads(&staffing.staff(runtime()?)))
    };
    assert_eq!([given(Some(1))?, given(Some(u32::MAX))?, given(None)?], [1, cores(), cores()]);
    Ok(())
}

#[test]
fn a_limit_is_told_on_the_processor_alone() -> Tested {
    let one = Staffing { most: NonZeroU32::new(1) };
    let staffed = one.staff(runtime()?);
    let told = |staffing: Staffing, route: ModelRoute| staffing.told(route, route.word(), &staffed);
    assert_eq!(told(one, ModelRoute::Cpu), "cpu (threads: 1)");
    assert_eq!([told(one, ModelRoute::TensorRt), told(Staffing::default(), ModelRoute::Cpu)], ["tensorrt", "cpu"]);
    Ok(())
}

#[test]
fn a_worker_takes_no_more_threads_than_it_is_told_and_says_how_many() -> Tested {
    let (folder, package, _) = model(TinyModel::Qwen3)?;
    let device = |extra: &[&str]| -> Result<String, Box<dyn std::error::Error>> {
        let ran = run(&model_folder(&folder, &package), extra, &[hello(""), Message::Bye])?;
        let Some(Message::Ready(described)) = ran.messages.first() else { return Err(ran.errors.into()) };
        Ok(described.device.clone())
    };
    assert_eq!(device(&["--threads", "1"])?, "cpu (threads: 1)");
    assert_eq!(device(&["--threads", "4294967295"])?, format!("cpu (threads: {})", cores()));
    assert_eq!(device(&[])?, "cpu");
    let none = run(&model_folder(&folder, &package), &["--threads", "0"], &[])?;
    assert_eq!((none.code, none.messages), (Some(2), Vec::new()));
    assert!(none.errors.contains("invalid value '0' for '--threads <COUNT>'"), "{}", none.errors);
    Ok(())
}
