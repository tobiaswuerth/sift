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
    #[command(
        about = "Set sift up: the folders to search, where the models run, and the models; the one command that downloads"
    )]
    Setup(SetupArguments),
    #[command(flatten)]
    Change(Change),
    #[command(flatten)]
    Question(Question),
    #[command(flatten)]
    Service(Service),
    #[command(subcommand, about = "Name tokens, show their collections and rights, and withdraw them")]
    Token(TokenCommand),
    #[command(about = "Show every setting of the home's sift.toml: its value in force and whether that is the default")]
    Config,
}

#[derive(Args, Clone, Debug, Default)]
pub struct SetupArguments {
    #[arg(
        long = "collection",
        value_name = "NAME=FOLDER",
        help = "A folder to search and the name of its collection; repeat it for more, or give none"
    )]
    pub collections: Vec<String>,
    #[arg(long, value_name = "ROUTE", help = "The route the models run on: tensorrt or rtx on an NVIDIA GPU, or cpu")]
    pub route: Option<String>,
    #[arg(
        long,
        value_name = "PACKAGE",
        help = "The model for search by meaning: the name of one sift provides, a folder, or none"
    )]
    pub model: Option<PathBuf>,
    #[arg(
        long,
        value_name = "PACKAGE",
        help = "The model that ranks what was found: the name of one sift provides, a folder, or none"
    )]
    pub ranker: Option<PathBuf>,
    #[arg(
        long,
        value_name = "LICENCE",
        help = "Accept the licence of that name for what is downloaded, as Apache-2.0; repeat it for more"
    )]
    pub accept: Vec<String>,
    #[arg(
        long,
        value_name = "LICENCE",
        conflicts_with_all = ["collections", "route", "model", "ranker", "accept", "defaults", "check", "verify"],
        help = "Show the licence of that name, fetched from its package where that holds the text, and set nothing up"
    )]
    pub show_licence: Option<String>,
    #[arg(long, help = "Ask nothing and take the default of every answer not given; no licence is accepted by it")]
    pub defaults: bool,
    #[command(flatten)]
    pub caution: Caution,
}

#[derive(Args, Clone, Copy, Debug, Default)]
pub struct Caution {
    #[arg(long, help = "Show what setup would do and download, and change nothing")]
    pub check: bool,
    #[arg(long, help = "Read the packages that are here whole, and bring one anew whose contents were altered")]
    pub verify: bool,
}

#[derive(Subcommand)]
pub(crate) enum TokenCommand {
    #[command(about = "Give a new token a name, collections and rights; its text is shown once and never stored")]
    Add(TokenAdding),
    #[command(about = "List the tokens: their names, collections and rights only")]
    List,
    #[command(about = "Withdraw a token so that its next call is refused", alias = "remove")]
    Withdraw { name: String },
}

#[derive(Args)]
pub(crate) struct TokenAdding {
    pub(crate) name: String,
    #[arg(value_name = "COLLECTION", help = "A collection the token may search and read")]
    pub(crate) given: Vec<String>,
    #[arg(
        long = "collection",
        visible_aliases = ["in", "collections"],
        value_delimiter = ',',
        help = "A collection the token may search and read; repeat or separate with commas"
    )]
    pub(crate) flagged: Vec<String>,
    #[arg(long, help = "Also let the token sync its collections")]
    pub(crate) sync: bool,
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
    #[arg(
        long,
        value_name = "FILE",
        requires = "remote",
        help = "The certificate that vouches for that door, in place of this machine's store: its authority's, or its own"
    )]
    pub(crate) certificate: Option<PathBuf>,
    #[arg(
        long,
        value_name = "N",
        value_parser = clap::value_parser!(u32).range(1..=65_535),
        help = "How many dimensions of each vector the collection keeps (default: all the model gives)"
    )]
    pub(crate) dimensions: Option<u32>,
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
        #[arg(
            value_name = "PACKAGE",
            help = "The model package: the name of one that sift setup brought, or a folder holding package.json and its files"
        )]
        folder: Option<PathBuf>,
        #[arg(long, help = "Run it on another machine's sift-model, as token@host:port")]
        worker: Option<String>,
        #[arg(long, help = "Search by words only")]
        none: bool,
    },
    #[command(about = "Set the model that ranks what a search found, or none")]
    Ranker {
        #[arg(
            value_name = "PACKAGE",
            help = "The ranking package: the name of one that sift setup brought, or a folder holding package.json and its files (none: leave ranking out)"
        )]
        folder: Option<PathBuf>,
        #[arg(long, help = "Run it on another machine's sift-model, as token@host:port")]
        worker: Option<String>,
    },
    #[command(about = "Open a network door to this home for other machines, answered with its named tokens")]
    Door {
        #[arg(help = "The address to listen on, as host:port")]
        listen: Option<String>,
        #[arg(
            long,
            value_name = "FILE",
            requires_all = ["listen", "key"],
            help = "The door's own certificate with its chain, in PEM, no authority's; a door other machines reach needs one"
        )]
        certificate: Option<PathBuf>,
        #[arg(long, value_name = "FILE", requires_all = ["listen", "certificate"], help = "That certificate's private key, in PEM")]
        key: Option<PathBuf>,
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
        #[arg(long, help = "Also say how long each step of the search took, in milliseconds")]
        timed: bool,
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
            Question::Search { query, also, collections, filter, size, compact, fields, timed } => {
                let queries = std::iter::once(query.join(" ")).chain(also).collect();
                Self::Search(Searched { queries, filter, collections, size, compact, fields, deadline: None, timed })
            }
            Question::Read { pointers, outline, find, size, fields } => {
                let shape = find.map(View::Find).or_else(|| outline.then_some(View::Outline)).unwrap_or(View::Lines);
                Self::Read(Reading { pointers, size, shape, fields })
            }
        }
    }
}
