use std::path::Path;

use sift_store::failure::Failure;
use sift_store::files::Io;
use sift_store::layer_writing::LayerWriting;
use sift_store::manifest::{Layered, Manifest};

use crate::collection::Collection;

pub(crate) enum FoldEnd {
    Written(Option<Layered>),
    WithoutRoom,
}

type FoldedFrom<'f, S> = dyn FnMut(&S, usize) -> Result<FoldEnd, Failure> + 'f;

type LayersReplaced<'f> = dyn Fn(&mut Manifest, usize, Option<Layered>) -> Vec<String> + 'f;

pub(crate) struct StackFold<'f, S> {
    pub(crate) due: fn(&S) -> Option<usize>,
    pub(crate) reopen: fn(Io<'_>, &Path, &Manifest, &S) -> Result<S, Failure>,
    pub(crate) replace: &'f LayersReplaced<'f>,
    pub(crate) fold: &'f mut FoldedFrom<'f, S>,
}

pub(crate) fn written<'c, W: LayerWriting<'c, N>, const N: usize>(
    collection: &'c Collection,
    file: fn(u64) -> String,
    enter: impl FnOnce(&mut W) -> Result<(), Failure>,
) -> Result<Option<Layered>, Failure> {
    let (id, files) = (collection.fresh(), collection.files());
    let (name, deadline) = (file(id), collection.working().deadline);
    let mut writer = W::begin(files.draft(&name)?, files.spools(&name, W::SPOOLS), deadline)?;
    enter(&mut writer)?;
    if writer.entered() == 0 {
        drop(writer);
        return files.scrap(&name).map(|()| None);
    }
    let imprint = writer.finish()?;
    files.promote(&name)?;
    Ok(Some(Layered { id, imprint }))
}

pub(crate) fn replaced(
    layers: &mut Vec<Layered>,
    file: fn(u64) -> String,
    from: usize,
    by: Option<Layered>,
) -> Vec<String> {
    let names = layers.drain(from..).map(|layer| file(layer.id)).collect();
    layers.extend(by);
    names
}

pub(crate) fn folded<S>(
    collection: &Collection,
    mut stack: S,
    manifest: &mut Manifest,
    by: StackFold<'_, S>,
) -> Result<S, Failure> {
    let StackFold { due, reopen, replace, fold } = by;
    while let Some(from) = due(&stack) {
        let FoldEnd::Written(layer) = fold(&stack, from)? else { break };
        let merged = replace(manifest, from, layer);
        stack = reopen(collection.working(), collection.folder(), manifest, &stack)?;
        collection.files().discard(&merged)?;
    }
    Ok(stack)
}
