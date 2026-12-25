use std::path::Path;

use sift_core::hash::ContentHash;
use sift_model::unfit::Unfit;
use sift_store::files::Files;

use crate::pack::package::{Installing, MakingSteps, PACK_RECIPE, PACK_STAGING, PackRequest, install, make_named};
use crate::pack::place::PackingPlace;
use crate::pack::{PackFault, PackedPackage};
use crate::session::Runtime;

pub(crate) const KIND_REFERENCE: &str = "reference.json";

pub(crate) trait PackageKind {
    fn place(&self, folder: &Path) -> Result<(), PackFault>;
    fn reread(&self, folder: &Path, runtime: &Runtime) -> Result<String, PackFault>;
    fn prove(&self, named: &Path, runtime: &Runtime) -> Result<(), PackFault>;
    fn identity(&self, folder: &Path) -> Result<ContentHash, Unfit>;
    fn listed(&self, folder: &Path) -> Result<Vec<String>, PackFault>;
}

pub(crate) fn assemble_kind(
    files: &dyn Files,
    kind: &dyn PackageKind,
    request: &PackRequest<'_>,
) -> Result<PackedPackage, PackFault> {
    let fill = |folder: &Path| {
        kind.place(folder)?;
        let reference = kind.reread(folder, request.runtime)?;
        let path = folder.join(KIND_REFERENCE);
        files.remove(&path)?;
        Ok(files.write(&path, reference.as_bytes())?)
    };
    let prove = |named: &Path| kind.prove(named, request.runtime);
    let held = |folder: &Path| kind.identity(folder);
    let place = PackingPlace::begin(files, &request.to.join(PACK_STAGING))?;
    let path = place.run(|stage| {
        let made = make_named(files, stage, &MakingSteps { fill: &fill, held: &held, prove: &prove })?;
        let listed = kind.listed(&made.folder)?;
        let mut names: Vec<&str> = listed.iter().map(String::as_str).collect();
        names.push(PACK_RECIPE);
        let target = request.to.join(made.name.to_string());
        install(&Installing { files, names: &names, held: &held }, &made, &target)?;
        Ok(target)
    })?;
    Ok(PackedPackage { path, verdict: String::from("passed") })
}
