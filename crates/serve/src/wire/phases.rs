use sift_engine::reply::SyncPhase;

#[derive(Clone, Copy)]
struct Activity {
    phase: SyncPhase,
    said: &'static str,
}

const ACTIVITIES: [Activity; 3] = [
    Activity { phase: SyncPhase::Words, said: "syncing words" },
    Activity { phase: SyncPhase::Meaning, said: "encoding" },
    Activity { phase: SyncPhase::Merging, said: "merging segments" },
];

pub(crate) fn said(phase: SyncPhase) -> Option<&'static str> {
    ACTIVITIES.iter().find(|known| known.phase == phase).map(|known| known.said)
}

pub(crate) fn phase(said: &str) -> Option<SyncPhase> {
    ACTIVITIES.iter().find(|known| known.said == said).map(|known| known.phase)
}
