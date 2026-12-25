use std::path::{Path, PathBuf};
use std::sync::Arc;

use sift_core::time::{Clock, Deadline};
use sift_model::published_reader::{PublishedReader, ReaderShape};
use sift_model::weights::Layout;
use sift_store::clock::SystemClock;
use sift_store::disk::Disk;
use sift_store::files::Files;

use crate::pack::precision::Precision;
use crate::pack::reading::{blanked, joined, sight, written};
use crate::pack::weights::{WEIGHT_FILE, WeightWriter};
use crate::pack::{PACK_PATIENCE, PackFault};

const SINGLE_FOLDER: &str = "graphs.cpu";
const HALF_FOLDER: &str = "graphs.gpu";
const DECODER_GRAPH: &str = "decoder.onnx";
const JOIN_GRAPH: &str = "join.onnx";
const BLANK_GRAPH: &str = "blank.onnx";
const SIGHT_FOLDER: &str = "sight";
const SIGHT_GRAPH: &str = "sight.onnx";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReaderGraphs {
    pub decoder: PathBuf,
    pub join: PathBuf,
    pub blank: PathBuf,
    pub sight: PathBuf,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PackedReader {
    pub shape: ReaderShape,
    pub single: ReaderGraphs,
    pub half: ReaderGraphs,
}

struct ReaderDrafting<'a> {
    files: &'a dyn Files,
    deadline: Deadline,
    published: &'a PublishedReader,
    layout: &'a Layout,
}

impl ReaderDrafting<'_> {
    fn drawn(&self, folder: &Path, precision: Precision) -> Result<ReaderGraphs, PackFault> {
        let shape = &self.published.shape;
        let graphs = ReaderGraphs {
            decoder: folder.join(DECODER_GRAPH),
            join: folder.join(JOIN_GRAPH),
            blank: folder.join(BLANK_GRAPH),
            sight: folder.join(SIGHT_FOLDER).join(SIGHT_GRAPH),
        };
        let decoder = written(shape, self.layout, precision)?;
        self.files.write(&graphs.decoder, &decoder.graph)?;
        self.files.write(&graphs.join, &joined(shape, self.layout, precision)?.graph)?;
        self.files.write(&graphs.blank, &blanked(shape, self.layout, precision)?.graph)?;
        let source = self.published.weights();
        let writer = WeightWriter::new(self.files, self.deadline, &source);
        writer.store(&decoder.layout, &decoder.weights, &folder.join(WEIGHT_FILE))?;
        let seeing = sight::written(shape, self.layout, precision)?;
        self.files.write(&graphs.sight, &seeing.graph)?;
        writer.store(&seeing.layout, &seeing.weights, &folder.join(SIGHT_FOLDER).join(WEIGHT_FILE))?;
        Ok(graphs)
    }
}

impl PackedReader {
    pub fn pack(from: &Path, to: &Path) -> Result<Self, PackFault> {
        let clock: Arc<dyn Clock> = Arc::new(SystemClock::default());
        let files = Disk::from(Arc::clone(&clock));
        let deadline = Deadline::within(clock.as_ref(), PACK_PATIENCE);
        assemble_reader(&files, deadline, from, to)
    }
}

fn assemble_reader(files: &dyn Files, deadline: Deadline, from: &Path, to: &Path) -> Result<PackedReader, PackFault> {
    let published = PublishedReader::open(files, from, deadline)?;
    let layout = Layout::read(files, &published.weights(), deadline)?;
    let drawing = ReaderDrafting { files, deadline, published: &published, layout: &layout };
    let single = drawing.drawn(&to.join(SINGLE_FOLDER), Precision::Single)?;
    let half = drawing.drawn(&to.join(HALF_FOLDER), Precision::Half)?;
    Ok(PackedReader { shape: published.shape.clone(), single, half })
}
