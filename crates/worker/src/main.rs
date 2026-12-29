//! Short lived and intentionally ignorant of original paths and final destinations.
mod image;
mod pdf;
use mirelle_core::{Format, Result};
use mirelle_wire::{Command, Outcome, REQUEST, RESPONSE, Reply, Task, decode, encode};
use std::{fs::File, process::ExitCode};

fn dispatch(command: &Command) -> Result<Outcome> {
    command.verify()?;
    match &command.task {
        Task::Inspect(Format::Pdf) => pdf::inspect().map(Outcome::Inspected),
        Task::Create { recipe, .. } if recipe.format() == Format::Pdf => {
            pdf::create(recipe)?;
            Ok(Outcome::Created)
        }
        Task::Validate { recipe, sources } if recipe.format() == Format::Pdf => {
            pdf::validate(recipe, sources)?;
            Ok(Outcome::Verified)
        }
        _ => image::process(&command.task),
    }
}

fn run() -> Result<()> {
    let command: Command = decode(File::open(REQUEST)?)?;
    let result = dispatch(&command).unwrap_or_else(Outcome::Failed);
    let mut file = File::create_new(RESPONSE)?;
    encode(
        &mut file,
        &Reply {
            stamp: command.stamp,
            outcome: result,
        },
    )?;
    Ok(())
}

fn main() -> ExitCode {
    std::panic::set_hook(Box::new(|_| {}));
    if std::env::args_os().len() != 1 || run().is_err() {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}
