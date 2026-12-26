pub const JSON: &[&str] = &[
    "crates/convert/src/notebook.rs",
    "crates/sync/src/records.rs",
    "crates/engine/src/json/",
    "crates/serve/src/wire/",
    "crates/model/src/published.rs",
    "crates/model/src/published_reader.rs",
    "crates/model/src/published_layout.rs",
    "crates/model/src/published_describer.rs",
    "crates/model/src/reading_recipe.rs",
    "crates/model/src/reading_package.rs",
    "crates/model/src/layout_recipe.rs",
    "crates/model/src/layout_package.rs",
    "crates/model/src/package.rs",
    "crates/model/src/formula.rs",
    "crates/model/src/json.rs",
    "crates/model/src/weights.rs",
];

pub const RUNTIME_SEAM: &[&str] = &[
    "crates/infer/src/session.rs",
    "crates/infer/src/session/decoding.rs",
    "crates/infer/src/session/lining.rs",
    "crates/infer/src/session/outlining.rs",
    "crates/infer/src/session/reseating.rs",
];

pub const DISK_OWNERS: &[&str] = &[
    "crates/store/src/disk.rs",
    "crates/store/src/lock.rs",
    "crates/sync/src/folder.rs",
    "crates/convert/src/input.rs",
    "crates/start/src/launch.rs",
];

pub const HTTP_OWNERS: &[&str] =
    &["crates/reach/src/exchange.rs", "crates/reach/src/unanswered.rs", "crates/serve/src/http/"];

pub const RUNTIME_OWNERS: &[&str] =
    &["crates/reach/src/exchange.rs", "crates/reach/src/join.rs", "crates/serve/src/http/"];

pub const MATTER_OWNER: &[&str] = &["crates/core/src/front_matter.rs"];

pub const WORDS_OWNER: &[&str] = &["crates/core/src/words.rs"];

pub const WIRE_OWNERS: &[&str] = &[
    "crates/convert/src/notebook.rs",
    "crates/convert/src/notebook/",
    "crates/engine/src/json/",
    "crates/serve/src/wire/",
];

pub const ARGUMENT_OWNERS: &[&str] = &[
    "crates/cli/src/arguments.rs",
    "crates/cli/src/main.rs",
    "crates/infer/src/engines.rs",
    "crates/infer/src/main.rs",
    "crates/infer/src/program.rs",
];

pub const STDIO_OWNERS: &[&str] =
    &["crates/cli/src/", "crates/convert/src/main.rs", "crates/infer/src/main.rs", "crates/infer/src/program.rs"];

pub const PATH_ASKERS: &[&str] = &[
    "crates/cli/src/engines.rs",
    "crates/cli/src/graphics.rs",
    "crates/cli/src/home.rs",
    "crates/cli/src/named.rs",
    "crates/cli/src/setup/dwelling.rs",
    "crates/convert/src/input.rs",
    "crates/convert/src/pdf.rs",
    "crates/engine/src/door.rs",
    "crates/infer/src/place.rs",
    "crates/infer/src/session/providers.rs",
    "crates/infer/src/session/routing.rs",
    "crates/infer/src/session/scanning.rs",
    "crates/start/src/launch.rs",
    "crates/store/src/disk.rs",
    "crates/sync/src/folder.rs",
];

pub const ANY_ERROR_ENDS: &[&str] = &[
    "crates/cli/src/outcome.rs",
    "crates/cli/src/run.rs",
    "crates/cli/src/settle.rs",
    "crates/cli/src/start.rs",
    "crates/cli/src/stop.rs",
    "crates/infer/src/engines.rs",
    "crates/infer/src/main.rs",
    "crates/infer/src/page_door.rs",
    "crates/infer/src/program.rs",
];

pub const REAL_CLOCK_TESTS: &[&str] = &[
    "crates/cli/tests/suite/engines.rs",
    "crates/cli/tests/suite/graphics.rs",
    "crates/cli/tests/suite/hanging.rs",
    "crates/cli/tests/suite/reading.rs",
    "crates/encode/tests/suite/reading_programs.rs",
    "crates/infer/tests/suite/engine.rs",
    "crates/infer/tests/suite/engine_kept.rs",
    "crates/infer/tests/suite/engine_sizes.rs",
    "crates/infer/tests/suite/rig.rs",
    "crates/infer/tests/suite/room.rs",
    "crates/infer/tests/suite/staged.rs",
    "crates/sched/tests/suite/pool.rs",
    "crates/start/tests/suite/consulting.rs",
    "crates/start/tests/suite/searching.rs",
    "crates/store/tests/suite/disk.rs",
    "crates/store/tests/suite/lasting.rs",
    "crates/sync/tests/suite/attacks.rs",
    "crates/sync/tests/suite/blank_passages.rs",
    "crates/sync/tests/suite/building.rs",
    "crates/sync/tests/suite/carried.rs",
    "crates/sync/tests/suite/folding.rs",
    "crates/sync/tests/suite/gaps.rs",
    "crates/sync/tests/suite/halfway.rs",
    "crates/sync/tests/suite/leavings.rs",
    "crates/sync/tests/suite/lingering.rs",
    "crates/sync/tests/suite/live.rs",
    "crates/sync/tests/suite/observed.rs",
    "crates/sync/tests/suite/reading_rig.rs",
    "crates/sync/tests/suite/rests.rs",
    "crates/sync/tests/suite/rig.rs",
    "crates/sync/tests/suite/space.rs",
    "crates/testkit/tests/suite/fakes.rs",
];
