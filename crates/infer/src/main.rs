use std::error::Error;
use std::io::Write;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use clap::Parser;
use sift_core::time::{Clock, Deadline};
use sift_infer::loaded::Loaded;
use sift_infer::serve::{listen, serve};
use sift_model::published::Published;
use sift_proto::message::Model;
use sift_store::disk::{Disk, SystemClock};

const CALL_PATIENCE: Duration = Duration::from_mins(10);

#[derive(Parser)]
#[command(name = "sift-model", version, about = "Runs one model for sift: token ids in, vectors or scores out")]
struct WorkerArguments {
    #[arg(long, help = "The folder holding the model: config.json, tokenizer.json, model.safetensors")]
    package: PathBuf,
    #[arg(long, default_value = "", help = "The token a caller must present")]
    token: String,
    #[arg(long, help = "Answer other machines on this address (host:port) instead of the caller that started it")]
    listen: Option<String>,
}

fn main() -> ExitCode {
    match run(&WorkerArguments::parse()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            writeln!(std::io::stderr(), "sift-model: {error}").ok();
            ExitCode::FAILURE
        }
    }
}

fn run(arguments: &WorkerArguments) -> Result<(), Box<dyn Error>> {
    let clock: Arc<dyn Clock> = Arc::new(SystemClock::default());
    let files = Disk::new(Arc::clone(&clock));
    let deadline = Deadline::within(clock.as_ref(), CALL_PATIENCE);
    let package = Published::open(&files, &arguments.package, deadline)?;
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
