mod binary;
mod common;
mod embed;
mod golden;
mod graph;
mod hostile;
mod network;
mod pack;
mod rank;
mod runtime;
mod serve;
mod session;
mod weights;

type Tested = Result<(), Box<dyn std::error::Error>>;
