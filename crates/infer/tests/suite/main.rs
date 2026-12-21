mod binary;
mod common;
mod embed;
mod engine;
mod golden;
mod graph;
mod half;
mod hostile;
mod network;
mod pack;
mod rank;
mod reader;
mod rotary;
mod runtime;
mod serve;
mod session;
mod weights;

type Tested = Result<(), Box<dyn std::error::Error>>;
