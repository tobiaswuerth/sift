use std::path::PathBuf;

use clap::{Args, Parser, Subcommand, ValueEnum};
use sift_engine::call::{AnswerTime, Call, Reading, Searched, Syncing, View};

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
        help = "The folder of configuration and stores (default: SIFT4_HOME, else the one sift setup settled)"
    )]
    pub(crate) home: Option<PathBuf>,
    #[command(subcommand)]
    pub(crate) command: Command,
}

#[derive(Subcommand)]
pub(crate) enum Command {
    #[command(about = "Set sift up: where it keeps its data and what runs the models; the one command that downloads")]
    Setup(SetupArguments),
    #[command(flatten)]
    Change(Change),
    #[command(flatten)]
    Question(Question),
    #[command(flatten)]
    Service(Service),
    #[command(
        about = "Run the agent of this machine, which loads the models and orders their calls for every engine of this user"
    )]
    Agent(AgentArguments),
    #[command(subcommand, about = "Name tokens, show their collections and rights, and withdraw them")]
    Token(TokenCommand),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum Hardware {
    Gpu,
    Cpu,
}

#[derive(Args, Clone, Debug, Default)]
pub struct SetupArguments {
    #[arg(long, value_name = "FOLDER", help = "Where sift keeps its data from now on: settings, models, stores")]
    pub data: Option<PathBuf>,
    #[arg(
        long,
        value_enum,
        conflicts_with = "agent",
        help = "What runs the models: an NVIDIA GPU of this machine, or its processor"
    )]
    pub device: Option<Hardware>,
    #[command(flatten)]
    pub away: Away,
    #[arg(long, help = "Read the packages that are here whole, and bring one anew whose contents were altered")]
    pub verify: bool,
}

#[derive(Args, Clone, Debug, Default)]
pub struct Away {
    #[arg(
        long,
        value_name = "TOKEN@HOST:PORT",
        help = "Run the models on another machine's `sift agent --listen`, over TLS; this machine gets no model"
    )]
    pub agent: Option<String>,
    #[arg(
        long,
        value_name = "FILE",
        help = "The certificate that vouches for that agent, in place of this machine's store"
    )]
    pub certificate: Option<PathBuf>,
}

#[derive(Subcommand)]
pub(crate) enum TokenCommand {
    #[command(about = "Give a new token a name, collections and rights; its text is shown once and never stored")]
    Add(TokenAdding),
    #[command(about = "List the tokens: their names, collections and rights only")]
    List,
    #[command(about = "Withdraw a token so that its next call is refused")]
    Withdraw { name: String },
}

#[derive(Args)]
pub(crate) struct TokenAdding {
    pub(crate) name: String,
    #[arg(value_name = "COLLECTION", help = "The collections the token may search and read")]
    pub(crate) collections: Vec<String>,
    #[arg(long, help = "Also let the token sync its collections")]
    pub(crate) sync: bool,
}

#[derive(Args, Clone, Debug, Default)]
pub struct Adding {
    pub name: String,
    #[arg(help = "The folder whose documents the collection holds")]
    pub folder: Option<PathBuf>,
    #[arg(long, help = "Another sift's network door, as host:port")]
    pub remote: Option<String>,
    #[arg(long, requires = "remote", help = "The token that door asks for")]
    pub token: Option<String>,
    #[arg(long = "as", requires = "remote", help = "The collection's name over there (default: the same name)")]
    pub collection: Option<String>,
    #[arg(
        long,
        value_name = "FILE",
        requires = "remote",
        help = "The certificate that vouches for that door, in place of this machine's store: its authority's, or its own"
    )]
    pub certificate: Option<PathBuf>,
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
    #[command(about = "Set the model that reads scans, pictures and figures, and build its missing engines for a GPU")]
    Reader {
        #[arg(
            help = "The folder in which the reading model's packages lie side by side: one of the kind reading and one of the kind layout"
        )]
        folder: PathBuf,
    },
    #[command(about = "Open a network door to this home for other machines, answered with its named tokens")]
    Door {
        #[arg(required_unless_present = "off", help = "The address to listen on, as host:port")]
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
        #[arg(long, conflicts_with = "listen", help = "Close the network door")]
        off: bool,
    },
}

#[derive(Subcommand)]
pub(crate) enum Question {
    #[command(about = "List the collections")]
    Collections,
    #[command(
        about = "Bring collections in line with their sources and report the changed documents once all is done; the engine goes on when the command is interrupted"
    )]
    Sync {
        #[arg(help = "The collections to sync (default: all)")]
        names: Vec<String>,
    },
    #[command(about = "Find the spans that match a query")]
    Search {
        #[arg(
            required = true,
            help = "Words to find; -word leaves out what holds it (write the flags first, then --, then the words)"
        )]
        query: Vec<String>,
        #[arg(long, allow_hyphen_values = true, help = "Another phrasing, searched together with the first")]
        also: Vec<String>,
        #[arg(long = "in", help = "Search only this collection")]
        collections: Vec<String>,
        #[arg(long = "where", help = "Only documents whose fields pass, e.g. 'year >= 2024 and tags = ml'")]
        filter: Option<String>,
        #[arg(long, default_value_t = 4000, help = "The most bytes the answer may hold")]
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
        #[arg(long, allow_hyphen_values = true, help = "Only the lines that hold this text, case and accents ignored")]
        find: Option<String>,
        #[arg(long, default_value_t = 4000, help = "The most bytes the answer may hold")]
        size: usize,
        #[arg(long, value_delimiter = ',', help = "Fields of each document to show, as NAME,NAME")]
        fields: Vec<String>,
    },
    #[command(about = "Show the home's collections, models, doors and changed settings in detail")]
    Status,
}

#[derive(Args)]
pub(crate) struct AgentArguments {
    #[arg(long, hide = true, value_name = "FOLDER", help = "The folder of the agent's door and lock")]
    pub(crate) folder: Option<PathBuf>,
    #[arg(long, hide = true, value_name = "FOLDER", help = "The folder holding ONNX Runtime for the model workers")]
    pub(crate) runtime: Option<PathBuf>,
    #[arg(long, hide = true, value_name = "FOLDER", help = "The folder of the libraries the models run on")]
    pub(crate) libraries: Option<PathBuf>,
    #[arg(
        long,
        conflicts_with_all = ["runtime", "libraries", "listen"],
        help = "End the agent that runs for this user, with every model it holds"
    )]
    pub(crate) end: bool,
    #[arg(long, value_name = "ADDRESS", requires_all = ["certificate", "key"], help = "Answer the engines of other machines on this address (host:port), over TLS")]
    pub(crate) listen: Option<String>,
    #[arg(
        long,
        value_name = "FILE",
        requires = "listen",
        help = "The certificate the agent shows, with its chain, in PEM"
    )]
    pub(crate) certificate: Option<PathBuf>,
    #[arg(long, value_name = "FILE", requires = "listen", help = "That certificate's private key, in PEM")]
    pub(crate) key: Option<PathBuf>,
}

#[derive(Subcommand)]
pub(crate) enum Service {
    #[command(about = "Run the engine of this home in the foreground")]
    Serve {
        #[arg(long, hide = true, help = "End after this many seconds without a call")]
        idle: Option<u64>,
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
            Question::Sync { names } => Self::Sync(Syncing { collections: names, answer: Some(AnswerTime::OnceDone) }),
            Question::Search { query, also, collections, filter, size, compact, fields } => {
                let queries = std::iter::once(query.join(" ")).chain(also).collect();
                Self::Search(Searched { queries, filter, collections, size, compact, fields, timed: false })
            }
            Question::Read { pointers, outline, find, size, fields } => {
                let shape = find.map(View::Find).or_else(|| outline.then_some(View::Outline)).unwrap_or(View::Lines);
                Self::Read(Reading { pointers, size, shape, fields })
            }
        }
    }
}
