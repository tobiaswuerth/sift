use std::path::PathBuf;

use clap::{Args, Parser, Subcommand, ValueEnum};
use sift_engine::call::{Call, MOST_PATIENCE, Reading, Searched, Syncing, View, Wait};

#[derive(Parser)]
#[command(
    name = "sift",
    version,
    about = "Indexes documents and answers retrieval calls by their words and their meaning"
)]
pub struct Arguments {
    #[arg(
        long,
        global = true,
        help = "The folder of configuration and stores (default: SIFT4_HOME, else the data folder's sift4)"
    )]
    pub(crate) home: Option<PathBuf>,
    #[command(subcommand)]
    pub(crate) command: Command,
}

#[derive(Clone, Copy, ValueEnum)]
pub(crate) enum Until {
    Words,
    Meaning,
}

impl From<Until> for Wait {
    fn from(until: Until) -> Self {
        match until {
            Until::Words => Self::Words,
            Until::Meaning => Self::Meaning,
        }
    }
}

#[derive(Subcommand)]
pub(crate) enum Command {
    #[command(flatten)]
    Change(Change),
    #[command(flatten)]
    Question(Question),
    #[command(flatten)]
    Service(Service),
}

#[derive(Args)]
pub(crate) struct Adding {
    pub(crate) name: String,
    #[arg(help = "The folder whose documents the collection holds")]
    pub(crate) folder: Option<PathBuf>,
    #[arg(long, help = "Another sift's network door, as host:port")]
    pub(crate) remote: Option<String>,
    #[arg(long, help = "The token that door asks for")]
    pub(crate) token: Option<String>,
    #[arg(long = "as", help = "The collection's name over there (default: the same name)")]
    pub(crate) collection: Option<String>,
}

#[derive(Subcommand)]
pub(crate) enum Change {
    #[command(about = "Add a collection: a folder of documents, or a collection another sift serves")]
    Add(Adding),
    #[command(about = "Remove a collection and its derived data")]
    Remove { name: String },
    #[command(
        about = "Point a collection at another folder, keeping its store; a copy of the store made while no engine runs is a backup"
    )]
    Move {
        name: String,
        #[arg(help = "The folder whose documents the collection holds now")]
        folder: PathBuf,
    },
    #[command(about = "Set the embedding model that encodes passages for search by meaning")]
    Model {
        #[arg(help = "The model folder: config.json, tokenizer.json, model.safetensors")]
        folder: Option<PathBuf>,
        #[arg(long, help = "Run it on another machine's sift-model, as token@host:port")]
        worker: Option<String>,
        #[arg(long, help = "Search by words only")]
        none: bool,
    },
    #[command(about = "Set the model that ranks what a search found, or none")]
    Ranker {
        #[arg(help = "The model folder: config.json, tokenizer.json, model.safetensors (none: leave ranking out)")]
        folder: Option<PathBuf>,
        #[arg(long, help = "Run it on another machine's sift-model, as token@host:port")]
        worker: Option<String>,
    },
    #[command(about = "Open a network door to this home for other machines, with a token")]
    Door {
        #[arg(help = "The address to listen on, as host:port")]
        listen: Option<String>,
        #[arg(long, help = "Close the network door")]
        off: bool,
    },
}

#[derive(Subcommand)]
pub(crate) enum Question {
    #[command(about = "List the collections")]
    Collections,
    #[command(about = "Bring collections in line with their sources and report changes counted in documents")]
    Sync {
        #[arg(help = "The collections to sync (default: all)")]
        names: Vec<String>,
        #[arg(long, value_enum, default_value = "meaning", help = "Return once found by words, or by meaning too")]
        wait: Until,
    },
    #[command(about = "Find the spans that match a query")]
    Search {
        #[arg(required = true, help = "Words to find; -word leaves out what holds it (write -- before a first -word)")]
        query: Vec<String>,
        #[arg(long, help = "Another phrasing, searched together with the first")]
        also: Vec<String>,
        #[arg(long = "in", help = "Search only this collection")]
        collections: Vec<String>,
        #[arg(long = "where", help = "Only documents whose fields pass, e.g. 'year >= 2024 and tags = ml'")]
        filter: Option<String>,
        #[arg(long, default_value_t = 4000, help = "The most characters the answer may hold")]
        size: usize,
        #[arg(long, help = "Hits by address and heading path only, without their text")]
        compact: bool,
        #[arg(long, value_delimiter = ',', help = "Fields of each hit's document to show, as NAME,NAME")]
        fields: Vec<String>,
    },
    #[command(about = "Read lines of documents")]
    Read {
        #[arg(required = true, help = "Pointers from hits: collection/path:first-last")]
        pointers: Vec<String>,
        #[arg(long, conflicts_with = "find", help = "The headings instead, each with the lines its section spans")]
        outline: bool,
        #[arg(long, help = "Only the lines that hold this text, case and accents ignored")]
        find: Option<String>,
        #[arg(long, default_value_t = 4000, help = "The most characters the answer may hold")]
        size: usize,
        #[arg(long, value_delimiter = ',', help = "Fields of each document to show, as NAME,NAME")]
        fields: Vec<String>,
    },
    #[command(about = "Show the home's collections, model and doors in detail")]
    Status,
}

#[derive(Subcommand)]
pub(crate) enum Service {
    #[command(about = "Run the engine of this home in the foreground")]
    Serve {
        #[arg(long, hide = true, help = "End after this many seconds without a call")]
        idle: Option<u64>,
        #[arg(long, hide = true, help = "Give a search that names no deadline this many milliseconds")]
        deadline: Option<u64>,
    },
    #[command(about = "Stop the engine that runs for this home")]
    Stop,
    #[command(about = "Answer an agent over standard input and output (Model Context Protocol)")]
    Mcp,
}

impl From<Question> for Call {
    fn from(question: Question) -> Self {
        match question {
            Question::Collections => Self::Collections,
            Question::Status => Self::Status,
            Question::Sync { names, wait } => {
                Self::Sync(Syncing { collections: names, wait: wait.into(), patience: MOST_PATIENCE })
            }
            Question::Search { query, also, collections, filter, size, compact, fields } => {
                let queries = std::iter::once(query.join(" ")).chain(also).collect();
                Self::Search(Searched { queries, filter, collections, size, compact, fields, deadline: None })
            }
            Question::Read { pointers, outline, find, size, fields } => {
                let shape = find.map(View::Find).or_else(|| outline.then_some(View::Outline)).unwrap_or(View::Lines);
                Self::Read(Reading { pointers, size, shape, fields })
            }
        }
    }
}
