use std::error::Error;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use clap::{Args, Parser, Subcommand};
use sift_core::time::{Clock, Deadline};
use sift_infer::loaded::Loaded;
use sift_infer::serve::{listen, serve};
use sift_model::offered;
use sift_model::published::Published;
use sift_proto::message::Model;
use sift_store::disk::{Disk, SystemClock};

const CALL_PATIENCE: Duration = Duration::from_mins(10);

#[derive(Parser)]
#[command(name = "sift-model", version, about = "Runs one model for sift: token ids in, vectors or scores out")]
pub(crate) struct WorkerArguments {
    #[command(subcommand)]
    pub(crate) command: Option<PackCommand>,
    #[arg(long, help = "The folder holding the model: config.json, tokenizer.json, model.safetensors")]
    pub(crate) package: Option<PathBuf>,
    #[arg(long, default_value = "", help = "The token a caller must present")]
    pub(crate) token: String,
    #[arg(long, help = "Answer other machines on this address (host:port) instead of the caller that started it")]
    pub(crate) listen: Option<String>,
}

#[derive(Subcommand)]
pub(crate) enum PackCommand {
    #[command(about = "Pack a published model folder into a package")]
    Pack(PackArguments),
    #[command(about = "Print the provided-package table entry of a package on disk")]
    Entry(EntryArguments),
}

#[derive(Args)]
pub(crate) struct EntryArguments {
    #[arg(long, help = "The package folder, named by the hash of its contents")]
    pub(crate) package: PathBuf,
    #[arg(long, help = "The public name the package has in the table")]
    pub(crate) name: String,
}

#[derive(Args)]
pub(crate) struct PackArguments {
    #[arg(long, help = "The published model folder: config.json, tokenizer.json, model.safetensors")]
    pub(crate) from: PathBuf,
    #[arg(long, help = "The folder to write the package under its hash into")]
    pub(crate) to: PathBuf,
    #[arg(long, help = "The number of dimensions the package keeps")]
    pub(crate) width: u32,
}

pub(crate) fn run(arguments: &WorkerArguments, library: Option<&Path>) -> Result<(), Box<dyn Error>> {
    match &arguments.command {
        Some(PackCommand::Pack(pack)) => pack_model(pack, library),
        Some(PackCommand::Entry(entry)) => print_entry(entry),
        None => worker(arguments),
    }
}

fn print_entry(entry: &EntryArguments) -> Result<(), Box<dyn Error>> {
    let clock: Arc<dyn Clock> = Arc::new(SystemClock::default());
    let files = Disk::new(Arc::clone(&clock));
    let deadline = Deadline::within(clock.as_ref(), CALL_PATIENCE);
    let shown = offered::entry(offered::PROVIDED, &files, &entry.package, &entry.name, deadline)?;
    let mut written = io::stdout().lock();
    written.write_all(shown.as_bytes())?;
    Ok(())
}

fn pack_model(pack: &PackArguments, library: Option<&Path>) -> Result<(), Box<dyn Error>> {
    let Some(library) = library else {
        let missing = "set ORT_DYLIB_PATH to the ONNX Runtime library to pack a model";
        return Err(io::Error::new(io::ErrorKind::NotFound, missing).into());
    };
    let packed = sift_infer::pack::pack(&pack.from, &pack.to, pack.width, library)?;
    let mut shown = io::stdout().lock();
    writeln!(shown, "{}", packed.path.display())?;
    writeln!(shown, "reference check: {}", packed.verdict)?;
    Ok(())
}

fn worker(arguments: &WorkerArguments) -> Result<(), Box<dyn Error>> {
    let Some(package) = &arguments.package else {
        let missing = "give --package FOLDER to run a model or the pack subcommand";
        return Err(io::Error::new(io::ErrorKind::InvalidInput, missing).into());
    };
    let clock: Arc<dyn Clock> = Arc::new(SystemClock::default());
    let files = Disk::new(Arc::clone(&clock));
    let deadline = Deadline::within(clock.as_ref(), CALL_PATIENCE);
    let package = Published::open(&files, package, deadline)?;
    let weights = package.weighed(&files, deadline)?;
    let model = Loaded::load(&package)?;
    let described = Model {
        front: package.front,
        weights,
        width: package.recipe.width,
        most_tokens: package.recipe.most_tokens,
        ranks: package.recipe.ranks,
        device: model.device().to_owned(),
    };
    match &arguments.listen {
        Some(address) => listen(&model, &described, &arguments.token, address, &mut std::io::stderr())?,
        None => {
            serve(&model, &described, &arguments.token, &mut std::io::stdin(), &mut std::io::stdout().lock())?;
        }
    }
    Ok(())
}
