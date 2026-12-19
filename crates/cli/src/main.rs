mod start;
mod settle;

use std::error::Error;
use std::io::Write;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use clap::{Parser, Subcommand, ValueEnum};
use mimalloc::MiMalloc;
use sift_core::time::Clock;
use sift_engine::call::{Call, MOST_PATIENCE, Reading, Searched, Syncing, View, Wait};
use sift_engine::home::Home;
use sift_serve::client::Caller;
use sift_serve::wire::printed::shown;
use sift_store::disk::{Disk, SystemClock};
use sift_store::files::Files;

use crate::settle::{Adding, Change, Outcome, change, home_folder, serve, stop};
use crate::start::starter;

#[global_allocator]
static ALLOCATOR: MiMalloc = MiMalloc;

#[derive(Parser)]
#[command(
    name = "sift",
    version,
    about = "Indexes documents and answers retrieval calls by their words and their meaning"
)]
struct Arguments {
    #[arg(
        long,
        global = true,
        help = "The folder of configuration and stores (default: SIFT4_HOME, else the data folder's sift4)"
    )]
    home: Option<PathBuf>,
    #[command(subcommand)]
    command: Command,
}

#[derive(Clone, Copy, ValueEnum)]
enum Until {
    Words,
    Meaning,
}

#[derive(Subcommand)]
enum Command {
    #[command(about = "Add a collection: a folder of documents, or a collection another sift serves")]
    Add {
        name: String,
        #[arg(help = "The folder whose documents the collection holds")]
        folder: Option<PathBuf>,
        #[arg(long, help = "Another sift's network door, as host:port")]
        remote: Option<String>,
        #[arg(long, help = "The token that door asks for")]
        token: Option<String>,
        #[arg(long = "as", help = "The collection's name over there (default: the same name)")]
        collection: Option<String>,
    },
    #[command(about = "Remove a collection and its derived data")]
    Remove { name: String },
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
    },
    #[command(about = "Open a network door to this home for other machines, with a token")]
    Door {
        #[arg(help = "The address to listen on, as host:port")]
        listen: Option<String>,
        #[arg(long, help = "Close the network door")]
        off: bool,
    },
    #[command(about = "List the collections")]
    Collections,
    #[command(about = "Bring collections in line with their sources")]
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

fn main() -> ExitCode {
    match run(Arguments::parse()) {
        Ok(outcome) => {
            if !outcome.text.is_empty() {
                writeln!(std::io::stdout(), "{}", outcome.text).ok();
            }
            if outcome.whole { ExitCode::SUCCESS } else { ExitCode::FAILURE }
        }
        Err(error) => {
            writeln!(std::io::stderr(), "sift: {error}").ok();
            ExitCode::FAILURE
        }
    }
}

fn run(arguments: Arguments) -> Result<Outcome, Box<dyn Error>> {
    let clock: Arc<dyn Clock> = Arc::new(SystemClock::default());
    let files: Arc<dyn Files> = Arc::new(Disk::new(Arc::clone(&clock)));
    let home = Home::new(&home_folder(arguments.home)?, files, clock);
    let call = match arguments.command {
        Command::Add { name, folder, remote, token, collection } => {
            return change(&home, Change::Add(Adding { name, folder, remote, token, collection }));
        }
        Command::Remove { name } => return change(&home, Change::Remove { name }),
        Command::Model { folder, worker, none } => return change(&home, Change::Model { folder, worker, none }),
        Command::Ranker { folder } => return change(&home, Change::Ranker { folder }),
        Command::Door { listen, off } => return change(&home, Change::Door { listen, off }),
        Command::Serve { idle } => return serve(&home, idle.map(Duration::from_secs)),
        Command::Stop => return stop(home),
        Command::Mcp => {
            let caller = Arc::new(Caller::new(home, starter()?));
            sift_serve::mcp::serve(&caller, &mut std::io::stdin().lock(), Box::new(std::io::stdout()))?;
            return Ok(Outcome::whole(String::new()));
        }
        Command::Collections => Call::Collections,
        Command::Status => Call::Status,
        Command::Sync { names, wait } => {
            let wait = match wait {
                Until::Words => Wait::Words,
                Until::Meaning => Wait::Meaning,
            };
            Call::Sync(Syncing { collections: names, wait, patience: MOST_PATIENCE })
        }
        Command::Search { query, also, collections, filter, size, compact, fields } => {
            let queries = std::iter::once(query.join(" ")).chain(also).collect();
            Call::Search(Searched { queries, filter, collections, size, compact, fields, deadline: None })
        }
        Command::Read { pointers, outline, find, size, fields } => {
            let shape = match find {
                Some(text) => View::Find(text),
                None if outline => View::Outline,
                None => View::Lines,
            };
            Call::Read(Reading { pointers, size, shape, fields })
        }
    };
    let reply = Caller::new(home, starter()?).call(&call)?;
    Ok(Outcome { text: shown(&reply), whole: !reply.faulted() })
}
