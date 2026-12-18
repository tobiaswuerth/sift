mod settle;

use std::error::Error;
use std::io::Write;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;

use clap::{Parser, Subcommand, ValueEnum};
use mimalloc::MiMalloc;
use sift_core::time::Clock;
use sift_serve::call::{Call, MOST_PATIENCE, Reading, Searched, Shape, Syncing, Wait};
use sift_serve::client::Caller;
use sift_serve::home::Home;
use sift_serve::json::{faulted, pretty};
use sift_store::disk::{Disk, SystemClock};
use sift_store::files::Files;

use crate::settle::{Change, changed, home_folder, options, served, stopped};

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
    },
    #[command(about = "Show the home's collections, model and doors in detail")]
    Status,
    #[command(about = "Run the engine in the foreground and keep its model loaded")]
    Serve,
    #[command(about = "Stop the engine that `sift serve` runs for this home")]
    Stop,
    #[command(about = "Answer an agent over standard input and output (Model Context Protocol)")]
    Mcp,
}

fn main() -> ExitCode {
    match run(Arguments::parse()) {
        Ok((shown, whole)) => {
            if !shown.is_empty() {
                writeln!(std::io::stdout(), "{shown}").ok();
            }
            if whole { ExitCode::SUCCESS } else { ExitCode::FAILURE }
        }
        Err(error) => {
            writeln!(std::io::stderr(), "sift: {error}").ok();
            ExitCode::FAILURE
        }
    }
}

fn run(arguments: Arguments) -> Result<(String, bool), Box<dyn Error>> {
    let clock: Arc<dyn Clock> = Arc::new(SystemClock::default());
    let files: Arc<dyn Files> = Arc::new(Disk::new(Arc::clone(&clock)));
    let home = Home::new(&home_folder(arguments.home)?, files, clock);
    let call = match arguments.command {
        Command::Add { name, folder, remote, token, collection } => {
            return changed(&home, Change::Add { name, folder, remote, token, collection });
        }
        Command::Remove { name } => return changed(&home, Change::Remove { name }),
        Command::Model { folder, worker, none } => return changed(&home, Change::Model { folder, worker, none }),
        Command::Door { listen, off } => return changed(&home, Change::Door { listen, off }),
        Command::Serve => return served(&home),
        Command::Stop => return stopped(home),
        Command::Mcp => {
            let caller = Arc::new(Caller::new(home, options(true)?));
            sift_serve::mcp::served(&caller, &mut std::io::stdin().lock(), Box::new(std::io::stdout()))?;
            return Ok((String::new(), true));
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
        Command::Search { query, also, collections, filter, size } => {
            let queries = std::iter::once(query.join(" ")).chain(also).collect();
            Call::Search(Searched { queries, filter, collections, size, deadline: None })
        }
        Command::Read { pointers, outline, find, size } => {
            let shape = match find {
                Some(text) => Shape::Find(text),
                None if outline => Shape::Outline,
                None => Shape::Lines,
            };
            Call::Read(Reading { pointers, size, shape })
        }
    };
    let answered = Caller::new(home, options(false)?).call(&call)?;
    Ok((pretty(&answered), !faulted(&answered)))
}
