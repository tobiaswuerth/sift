use crate::syntax::{Function, Parsed, functions};

pub struct Surface {
    pub package: &'static str,
    pub test: &'static str,
    pub reads: &'static str,
}

pub const OWED: &str = "write it as a property test that feeds generated hostile input with a fixed seed and asserts \
                        that every input is read or refused, never a panic or a hang";

pub const SURFACES: &[Surface] = &[
    Surface { package: "crates/core", test: "hostile_queries_are_parsed_or_refused", reads: "the query language" },
    Surface { package: "crates/core", test: "hostile_filters_are_parsed_or_refused", reads: "`where` expressions" },
    Surface {
        package: "crates/core",
        test: "hostile_documents_are_cut_into_passages",
        reads: "markup and front matter",
    },
    Surface { package: "crates/core", test: "hostile_wire_bytes_are_read_or_refused", reads: "the wire codec" },
    Surface { package: "crates/store", test: "hostile_store_files_are_refused_as_damaged", reads: "store files" },
    Surface { package: "crates/index", test: "hostile_segments_are_refused_as_damaged", reads: "segment files" },
    Surface { package: "crates/proto", test: "hostile_frames_are_refused", reads: "frames of the worker protocol" },
    Surface { package: "crates/model", test: "hostile_model_folders_are_refused", reads: "model folders" },
    Surface { package: "crates/infer", test: "hostile_token_batches_are_refused", reads: "batches of token ids" },
    Surface { package: "crates/sync", test: "hostile_records_are_read_or_named", reads: "records and file names" },
    Surface { package: "crates/engine", test: "hostile_configuration_is_refused", reads: "sift.json and door.json" },
    Surface { package: "crates/serve", test: "hostile_requests_are_refused", reads: "HTTP requests" },
    Surface { package: "crates/serve", test: "hostile_mcp_lines_are_refused", reads: "MCP lines" },
];

#[must_use]
pub fn faults(parsed: &[Parsed<'_>], surfaces: &[Surface]) -> Vec<String> {
    let tested = |surface: &&Surface| {
        let within =
            |tree: &&Parsed<'_>| tree.source.test() && tree.source.path.starts_with(&format!("{}/", surface.package));
        parsed.iter().filter(within).any(|tree| {
            functions(tree).iter().any(|function| Function::test(function) && function.name() == surface.test)
        })
    };
    let present = |surface: &&Surface| {
        parsed.iter().any(|tree| tree.source.path.starts_with(&format!("{}/src/", surface.package)))
    };
    let owed = surfaces.iter().filter(present).filter(|surface| !tested(surface));
    owed.map(|surface| {
        format!("{}: no test `{}` feeds hostile input to {}: {OWED}", surface.package, surface.test, surface.reads)
    })
    .collect()
}
