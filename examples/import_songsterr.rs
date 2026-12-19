//! Convert an explicitly supplied local revision to a new native project.
use fretforge::import::songsterr;
use std::{error::Error, path::Path};

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let [input, output] = args.as_slice() else {
        return Err("usage: cargo run --example import_songsterr -- INPUT.json NEW.ffsong".into());
    };
    let imported = songsterr::interpret(&songsterr::read_input(Path::new(input))?)?;
    for warning in &imported.report.warnings {
        eprintln!(
            "{:?}: {} ({} occurrences)",
            warning.kind, warning.message, warning.occurrences
        );
        for example in &warning.examples {
            eprintln!("  {example}");
        }
    }
    imported.project.save_new(Path::new(output))?;
    println!(
        "{} · {} tracks · {} notes",
        imported.project.song.title,
        imported.report.tracks.len(),
        imported.report.notes
    );
    Ok(())
}
