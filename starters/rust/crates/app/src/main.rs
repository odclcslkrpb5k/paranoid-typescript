//! The example program: reads messages from standard input and prints each on a line. Reading and
//! writing are here, and deciding is in the decoder (CD-10).

use std::error::Error;
use std::io::{self, Read, Write};
use std::process::ExitCode;

/// The most input read, in bytes: a limit of our own, so that endless input cannot fill memory.
const MAX_INPUT: u64 = 1 << 20;

fn run() -> Result<(), Box<dyn Error>> {
    let mut input = Vec::new();
    io::stdin().lock().take(MAX_INPUT).read_to_end(&mut input)?;
    let mut rest = input.as_slice();
    let mut out = io::stdout().lock();
    while !rest.is_empty() {
        let (text, after) = frame::decode(rest)?;
        writeln!(out, "{text}")?;
        rest = after;
    }
    out.flush()?;
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            // If standard error is gone as well, the status still says it.
            drop(writeln!(io::stderr(), "app: {error}"));
            ExitCode::FAILURE
        }
    }
}
