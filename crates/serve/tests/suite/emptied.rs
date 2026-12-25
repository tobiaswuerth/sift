use std::fs;
use std::sync::Arc;

use sift_engine::access::Rights;
use sift_engine::call::{Call, Searched, Wait};
use sift_engine::config::{Config, Origin, Remote};
use sift_engine::reply::Reply;

use crate::far::{remote, searched, syncing};
use crate::rig::{Given, Hosted, Rig, Tested, far, granted};

#[test]
fn a_collection_of_another_sift_keeps_its_documents_where_its_folder_was_emptied_or_is_gone() -> Tested {
    let hosted = Hosted::doored()?;
    let given = Given { name: "remote", collections: &["alpha"], rights: Rights { sync: true }, secret: "net-secret" };
    granted(&hosted.rig.home, &given)?;
    let door = Remote { collection: "alpha".to_owned(), ..remote(&hosted.network()?, "net-secret") };
    let near = Rig::new()?;
    let mounted = Config { collections: [("team".to_owned(), Origin::Remote(door))].into(), ..Config::default() };
    near.home.write(&mounted)?;
    let engine = near.engine_with(Arc::new(far()))?;
    let folder = hosted.rig.dir.path().join("data").join("alpha");
    let asked = Call::Search(Searched { collections: vec!["team".to_owned()], ..searched() });
    let untold = "this did not work where the collection is served: whoever runs that sift can see why";
    let kept = || -> Tested {
        let Reply::Synced(synced) = engine.call(&syncing(Wait::Words))? else { return Err("no report".into()) };
        let told: Vec<_> = synced.into_iter().map(|one| (one.name, one.removed, one.fault)).collect();
        assert_eq!(told, [("team".to_owned(), 0, Some(untold.to_owned()))]);
        let Reply::Answer(answer) = engine.call(&asked)? else { return Err("no answer".into()) };
        assert!(answer.hits.iter().any(|hit| hit.at.starts_with("team/vpn.md")), "{answer:?}");
        Ok(())
    };
    for name in ["vpn.md", "mfa.txt"] {
        fs::remove_file(folder.join(name))?;
    }
    kept()?;
    fs::remove_dir_all(&folder)?;
    kept()
}
