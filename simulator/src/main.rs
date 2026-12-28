//! Command line entry point of the simulator.

mod cli;
mod window;

use std::{error::Error, process::ExitCode};

use simulator::{Machine, script};

fn main() -> ExitCode {
    match cli::parse(std::env::args().skip(1)) {
        Ok(cli::Command::Help) => {
            print!("{}", cli::USAGE);
            ExitCode::SUCCESS
        }
        Ok(cli::Command::Run(options)) => match run(&options) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("error: {error}");
                ExitCode::FAILURE
            }
        },
        Err(message) => {
            eprintln!("error: {message}\n\n{}", cli::USAGE);
            ExitCode::from(2)
        }
    }
}

fn run(options: &cli::Options) -> Result<(), Box<dyn Error>> {
    let mut machine = Machine::boot_with(options.config, options.storage.clone())
        .map_err(|e| format!("system failed to boot: {e:?}"))?;
    match &options.script {
        Some(steps) => script::run(&mut machine, steps, options.scale)?,
        None => window::run(&mut machine, options.scale)?,
    }
    machine.shutdown();
    Ok(())
}
