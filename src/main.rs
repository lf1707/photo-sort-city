mod cli;
mod config;
mod dtprep;
mod exec;
mod geocode;
#[cfg(feature = "gui")]
mod gui;
mod meta;
mod pipeline;
mod plan;
mod scan;
mod sponsor;
mod strings;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let code = cli::run(args);
    std::process::exit(code);
}
