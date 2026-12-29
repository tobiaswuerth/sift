use std::fs::{read_dir, read_to_string};

const PARENT_AFTER_THE_NAME: usize = 1;
const TIMES_AFTER_THE_PARENT: usize = 9;
const TIMES_TOLD: usize = 4;

struct ProcessSeen {
    process: u32,
    parent: u32,
    used: u64,
}

fn seen(process: u32) -> Option<ProcessSeen> {
    let told = read_to_string(format!("/proc/{process}/stat")).ok()?;
    let (_, after_the_name) = told.rsplit_once(')')?;
    let mut said = after_the_name.split_whitespace();
    let parent = said.nth(PARENT_AFTER_THE_NAME)?.parse().ok()?;
    let mut ticks = said.skip(TIMES_AFTER_THE_PARENT).take(TIMES_TOLD).map(|ticks| ticks.parse::<u64>().ok());
    let used = ticks.try_fold(0, |sum: u64, ticks| Some(sum.saturating_add(ticks?)))?;
    Some(ProcessSeen { process, parent, used })
}

pub(crate) fn worked_by_tree(root: u32) -> Option<u64> {
    let mut used = seen(root)?.used;
    let running = read_dir("/proc").ok()?.filter_map(Result::ok);
    let mut others: Vec<ProcessSeen> =
        running.filter_map(|entry| seen(entry.file_name().to_str()?.parse().ok()?)).collect();
    let mut tree = vec![root];
    while let Some(parent) = tree.pop() {
        let children: Vec<ProcessSeen>;
        (children, others) = others.into_iter().partition(|one| one.parent == parent);
        for child in children {
            tree.push(child.process);
            used = used.saturating_add(child.used);
        }
    }
    Some(used)
}

const KIBIBYTE: u64 = 1 << 10;

pub(crate) struct MemoryTold {
    pub(crate) total: u64,
    pub(crate) free: u64,
}

pub(crate) fn memory_told() -> Option<MemoryTold> {
    let told = read_to_string("/proc/meminfo").ok()?;
    let bytes = |name: &str| {
        let line = told.lines().find_map(|line| line.strip_prefix(name))?;
        line.split_whitespace().next()?.parse::<u64>().ok()?.checked_mul(KIBIBYTE)
    };
    Some(MemoryTold { total: bytes("MemTotal:")?, free: bytes("MemAvailable:")? })
}
