//! Write the original encoded Quarter Deck MIDI interoperability fixture.
#[path = "../tests/fixtures/midi_study.rs"]
mod study;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    use std::io::Write;
    let path = std::env::args_os().nth(1).ok_or(
        "Provide a new output path for Quarter Deck, for example target/quarter-deck.mid.",
    )?;
    let mut output = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)?;
    output.write_all(&study::quarter_deck())?;
    Ok(())
}
