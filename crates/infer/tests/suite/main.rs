mod binary;
mod common;
mod embed;
mod graph;
mod hostile;
mod network;
mod pack;
mod rank;
mod serve;
mod session;

type Tested = Result<(), Box<dyn std::error::Error>>;
