#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Plain,
    Markdown,
    Records,
}

struct Suffixes {
    format: Format,
    extensions: &'static [&'static str],
}

const NOTES: &[&str] = &["txt", "text", "rst", "tex", "url"];
const DATA: &[&str] = &["csv", "tsv", "json", "xml", "yml", "yaml", "toml", "ini", "cfg", "conf", "properties", "sql"];
const SOURCES: &[&str] = &[
    "py", "js", "jsx", "ts", "tsx", "java", "kt", "groovy", "scala", "c", "h", "cpp", "hpp", "cs", "go", "rs", "rb",
    "php", "swift", "r", "lua", "pl", "sh", "ps1", "bat", "cmd", "css", "scss", "tf",
];
const SUFFIXES: &[Suffixes] = &[
    Suffixes { format: Format::Markdown, extensions: &["md", "markdown"] },
    Suffixes { format: Format::Records, extensions: &["jsonl", "ndjson"] },
    Suffixes { format: Format::Plain, extensions: NOTES },
    Suffixes { format: Format::Plain, extensions: DATA },
    Suffixes { format: Format::Plain, extensions: SOURCES },
];

#[must_use]
pub fn format(name: &str) -> Option<Format> {
    let extension = name.rsplit_once('.').map(|(_, extension)| extension.to_ascii_lowercase())?;
    SUFFIXES.iter().find(|family| family.extensions.contains(&extension.as_str())).map(|family| family.format)
}
