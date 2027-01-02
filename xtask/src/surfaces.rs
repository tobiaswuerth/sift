use syn::Path;
use syn::visit::{self, Visit};

use crate::macros::walk;
use crate::syntax::{Function, Parsed, functions, holds};

#[derive(Default)]
struct Drawn {
    seeded: bool,
}

impl<'a> Visit<'a> for Drawn {
    fn visit_path(&mut self, path: &'a Path) {
        self.seeded |= path.segments.iter().any(|segment| segment.ident == GENERATOR);
        visit::visit_path(self, path);
    }

    fn visit_macro(&mut self, called: &'a syn::Macro) {
        walk(self, called);
    }
}

fn drawn(function: &Function<'_>) -> bool {
    function.block.is_some_and(|block| {
        let mut drawn = Drawn::default();
        drawn.visit_block(block);
        drawn.seeded
    })
}

pub struct Surface {
    pub package: &'static str,
    pub test: &'static str,
    pub reads: &'static str,
}

pub const OWED: &str = "write it as a property test that draws hostile input from sift_testkit::seeded::Seeded with \
                        a fixed seed and asserts that every input is read or refused, never a panic or a hang";
const GENERATOR: &str = "Seeded";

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
    Surface {
        package: "crates/proto",
        test: "hostile_messages_about_pages_are_read_or_refused",
        reads: "pages for the reading model, their texts and signs of life",
    },
    Surface {
        package: "crates/proto",
        test: "hostile_pages_are_read_or_refused",
        reads: "drawn pages and the list of pages to read",
    },
    Surface { package: "crates/model", test: "hostile_model_folders_are_refused", reads: "model folders" },
    Surface { package: "crates/model", test: "hostile_recipes_are_refused", reads: "package recipes" },
    Surface {
        package: "crates/model",
        test: "hostile_records_are_never_believed_and_name_no_file_that_is_opened",
        reads: "records of what was prepared of a model for a device",
    },
    Surface { package: "crates/model", test: "hostile_weights_headers_are_refused", reads: "headers of weights files" },
    Surface { package: "crates/model", test: "hostile_references_are_refused", reads: "reference files of packages" },
    Surface {
        package: "crates/model",
        test: "hostile_check_records_are_never_believed",
        reads: "records of checked packages",
    },
    Surface { package: "crates/infer", test: "hostile_token_batches_are_refused", reads: "batches of token ids" },
    Surface { package: "crates/sync", test: "hostile_records_are_read_or_named", reads: "records and file names" },
    Surface {
        package: "crates/convert",
        test: "hostile_office_archives_are_read_or_refused",
        reads: "Word and PowerPoint archives",
    },
    Surface { package: "crates/convert", test: "hostile_excel_archives_are_read_or_refused", reads: "Excel archives" },
    Surface { package: "crates/convert", test: "hostile_web_pages_are_read_or_refused", reads: "web pages" },
    Surface { package: "crates/convert", test: "hostile_zip_archives_are_read_or_refused", reads: "zip archives" },
    Surface { package: "crates/convert", test: "hostile_mail_is_read_or_refused", reads: "mail" },
    Surface {
        package: "crates/convert",
        test: "hostile_outlook_messages_are_read_or_refused",
        reads: "Outlook messages",
    },
    Surface { package: "crates/convert", test: "hostile_pdf_files_are_read_or_refused", reads: "PDF files" },
    Surface {
        package: "crates/convert",
        test: "hostile_pdf_pages_are_drawn_or_refused",
        reads: "the pages of a PDF that are drawn",
    },
    Surface {
        package: "crates/convert",
        test: "hostile_archives_give_the_pages_asked_for_or_are_refused",
        reads: "archives whose file is taken out again to be drawn",
    },
    Surface {
        package: "crates/convert",
        test: "hostile_tar_and_gzip_files_are_read_or_refused",
        reads: "tar and gzip archives",
    },
    Surface { package: "crates/convert", test: "hostile_rich_text_is_read_or_refused", reads: "rich text" },
    Surface {
        package: "crates/convert",
        test: "hostile_packed_rich_text_is_read_or_refused",
        reads: "the packed rich text of Outlook messages",
    },
    Surface { package: "crates/convert", test: "hostile_notebooks_are_read_or_refused", reads: "notebooks" },
    Surface { package: "crates/convert", test: "hostile_saved_pages_are_read_or_refused", reads: "saved web pages" },
    Surface {
        package: "crates/convert",
        test: "hostile_open_documents_are_read_or_refused",
        reads: "OpenDocument files",
    },
    Surface { package: "crates/convert", test: "hostile_pictures_are_read_or_refused", reads: "pictures" },
    Surface {
        package: "crates/fetch",
        test: "hostile_answers_on_the_wire_are_cut_off_or_refused",
        reads: "what a server sends for a package",
    },
    Surface {
        package: "crates/fetch",
        test: "hostile_archives_are_unpacked_as_published_or_refused",
        reads: "the packed libraries of a route",
    },
    Surface {
        package: "crates/tls",
        test: "hostile_certificates_give_an_end_or_none",
        reads: "the end of a certificate",
    },
    Surface {
        package: "crates/reach",
        test: "hostile_answers_are_read_within_the_bound_or_refused",
        reads: "what a peer answers",
    },
    Surface { package: "crates/search", test: "hostile_addresses_are_read_or_refused", reads: "document addresses" },
    Surface { package: "crates/engine", test: "hostile_configuration_is_refused", reads: "sift.toml and door.json" },
    Surface { package: "crates/serve", test: "hostile_requests_are_refused", reads: "HTTP requests" },
    Surface { package: "crates/serve", test: "hostile_greetings_are_turned_away", reads: "TLS greetings" },
    Surface { package: "crates/serve", test: "hostile_mcp_lines_are_refused", reads: "MCP lines" },
    Surface {
        package: "xtask",
        test: "hostile_tool_calls_are_judged_or_refused",
        reads: "the tool calls of sub-agents, drawn from the suite's own `Seeded`",
    },
    Surface { package: "xtask", test: "hostile_ledgers_settle_only_what_they_name", reads: "the ledger of proof" },
    Surface { package: "xtask", test: "hostile_seals_vouch_only_for_what_they_hold", reads: "the seal of the gate" },
    Surface {
        package: "xtask",
        test: "hostile_names_from_git_come_back_whole_or_are_refused",
        reads: "the file names that git lists",
    },
    Surface { package: "xtask", test: "hostile_commits_hide_nothing_they_add", reads: "commits not yet published" },
    Surface { package: "xtask", test: "hostile_commit_messages_hide_no_private_word", reads: "commit messages" },
    Surface { package: "xtask", test: "hostile_run_reports_lose_no_slow_test", reads: "the runner's times" },
    Surface { package: "xtask", test: "hostile_line_reports_prove_only_what_ran", reads: "the lines that ran" },
    Surface {
        package: "xtask",
        test: "hostile_symbols_name_only_tests_that_are_spelled_in_them",
        reads: "the functions that ran",
    },
    Surface {
        package: "xtask",
        test: "hostile_warnings_of_the_profile_tool_name_every_profile_cut_short",
        reads: "what the profile tool warns of",
    },
    Surface { package: "xtask", test: "hostile_metadata_of_cargo_is_read_or_told", reads: "cargo's metadata" },
];

#[must_use]
pub fn faults(parsed: &[Parsed<'_>], surfaces: &[Surface]) -> Vec<String> {
    let tested = |surface: &&Surface| {
        let within =
            |tree: &&Parsed<'_>| tree.source.test() && tree.source.path.starts_with(&format!("{}/", surface.package));
        parsed.iter().filter(within).any(|tree| {
            functions(tree).iter().any(|function| function.test() && function.name() == surface.test && drawn(function))
        })
    };
    let present = |surface: &&Surface| holds(parsed, surface.package);
    let owed = surfaces.iter().filter(present).filter(|surface| !tested(surface));
    owed.map(|surface| {
        format!("{}: no test `{}` feeds hostile input to {}: {OWED}", surface.package, surface.test, surface.reads)
    })
    .collect()
}
