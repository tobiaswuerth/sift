use std::error::Error;
use std::io::Write;
use std::path::PathBuf;

use clap::Args;
use sift_infer::pack::engine;

#[derive(Args)]
pub(crate) struct EngineArguments {
    #[arg(long, help = "The package folder, named by the hash of its contents")]
    pub(crate) package: PathBuf,
    #[arg(long, help = "The TensorRT command-line builder, such as trtexec")]
    pub(crate) builder: PathBuf,
}

pub(crate) fn run_engine(wanted: &EngineArguments, shown: &mut dyn Write) -> Result<(), Box<dyn Error>> {
    let built = engine(&wanted.package, &wanted.builder)?;
    writeln!(shown, "{}", built.folder.display())?;
    Ok(())
}
