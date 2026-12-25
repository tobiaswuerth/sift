use std::path::{Path, PathBuf};
use std::sync::Mutex;

use sift_core::held::locked;
use sift_core::time::Deadline;
use sift_model::needs::usual_need;
use sift_model::unfit::Unfit;
use sift_store::files::Files;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GpuShare {
    Embedding,
    Ranking,
    Reading,
}

pub struct GpuSharer {
    pub folder: PathBuf,
    pub loaded: Box<dyn Fn() -> bool + Send + Sync>,
}

#[derive(Default)]
struct GpuSharers {
    embedding: Option<GpuSharer>,
    ranking: Option<GpuSharer>,
    reading: Option<GpuSharer>,
}

#[derive(Default)]
pub struct GpuAccount {
    sharers: Mutex<GpuSharers>,
}

fn needed(files: &dyn Files, share: GpuShare, folder: &Path, deadline: Deadline) -> Result<u64, Unfit> {
    if share != GpuShare::Reading {
        return usual_need(files, folder, deadline);
    }
    let parts = files.list(folder)?;
    let needs = parts.iter().map(|name| usual_need(files, &folder.join(name), deadline).unwrap_or(0));
    Ok(needs.fold(0, u64::saturating_add))
}

impl GpuAccount {
    pub fn settle(&self, share: GpuShare, sharer: Option<GpuSharer>) {
        let mut sharers = locked(&self.sharers);
        match share {
            GpuShare::Embedding => sharers.embedding = sharer,
            GpuShare::Ranking => sharers.ranking = sharer,
            GpuShare::Reading => sharers.reading = sharer,
        }
    }

    pub fn spared(&self, files: &dyn Files, asking: GpuShare, deadline: Deadline) -> u64 {
        let sharers = locked(&self.sharers);
        let all = [
            (GpuShare::Embedding, &sharers.embedding),
            (GpuShare::Ranking, &sharers.ranking),
            (GpuShare::Reading, &sharers.reading),
        ];
        let mut spared = 0_u64;
        for (share, sharer) in all {
            if let Some(sharer) = sharer.as_ref().filter(|sharer| share != asking && !(sharer.loaded)()) {
                spared = spared.saturating_add(needed(files, share, &sharer.folder, deadline).unwrap_or(0));
            }
        }
        spared
    }
}
