//! pgt: Galaxy text-processing steps of the multi-antigen Plasmodium pipeline, reimplemented byte-for-byte.
//!
//! Interface (one call = one Galaxy job):
//!   pgt run --tool <galaxy tool id> --params <step params.json>
//!           [--in NAME=PATH]... [--in-list NAME=MANIFEST]...
//!           [--out NAME=PATH]... [--out-coll NAME=DIR]...
//! NAME is the Galaxy input/output parameter name exactly as in spec/galaxy-core/dag.json
//! (e.g. `input`, `singtabop|input`, `queries_0|input2`). A MANIFEST is a TSV of
//! `identifier<TAB>path` lines in Galaxy element order. A collection output directory receives
//! one file per element plus `manifest.tsv` (`identifier<TAB>filename`, Galaxy order).
mod io;
mod numeric;
mod text;
mod tools;

use anyhow::Result;
use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(
    name = "pgt",
    version,
    about = "Galaxy text tools for the multi-antigen Plasmodium pipeline"
)]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Run one Galaxy tool step.
    Run(io::RunArgs),
    /// List supported Galaxy tool ids.
    Tools,
}

fn main() -> Result<()> {
    match Cli::parse().cmd {
        Cmd::Run(a) => {
            let job = io::Job::from_args(&a)?;
            tools::run(&a.tool, &job)
        }
        Cmd::Tools => {
            for t in tools::SUPPORTED {
                println!("{t}");
            }
            Ok(())
        }
    }
}
