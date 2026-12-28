use std::error::Error;
use std::io::Write;
use std::path::PathBuf;

use clap::Args;
use sift_infer::pack::{engine, engine_at};

#[derive(Args)]
pub(crate) struct EngineArguments {
    #[arg(long, help = "The package folder, named by the hash of its contents")]
    pub(crate) package: PathBuf,
    #[arg(long, help = "The TensorRT command-line builder, such as trtexec")]
    pub(crate) builder: PathBuf,
    #[arg(long, help = "The most rows the engine takes at once; fewer rows hold less of the GPU's memory")]
    pub(crate) rows: Option<u32>,
}

pub(crate) fn run_engine(wanted: &EngineArguments, shown: &mut dyn Write) -> Result<(), Box<dyn Error>> {
    let (package, builder) = (wanted.package.as_path(), wanted.builder.as_path());
    let built = wanted.rows.map_or_else(|| engine(package, builder), |rows| engine_at(package, builder, rows))?;
    writeln!(shown, "{}", built.folder.display())?;
    Ok(())
}
