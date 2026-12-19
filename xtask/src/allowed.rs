pub struct Allowed {
    pub place: &'static str,
    pub kind: &'static str,
    pub reason: &'static str,
}

pub const ALLOWED: &[Allowed] = &[
    Allowed {
        place: "crates/sched/src/pool.rs alongside",
        kind: "join",
        reason: "a scope joins its threads in any case, and each job carries a deadline of its own",
    },
    Allowed {
        place: "crates/store/src/spool.rs Spool::drop",
        kind: "ok",
        reason: "a drop cannot pass an error on: pour removes the file and passes its error on, and what a failed \
                 write leaves is swept when the store is opened",
    },
];
