//! Explicit live metadata check for a supported public catalog.
use std::{env, thread, time::Duration};

use fretforge::import::{
    catalog::{Coordinator, Query},
    sources::SourceId,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = env::args().skip(1).peekable();
    let source = if args.peek().is_some_and(|arg| arg == "--guitar-pro-tabs") {
        args.next();
        SourceId::GuitarProTabs
    } else {
        SourceId::Songsterr
    };
    let pattern = args.collect::<Vec<_>>().join(" ");
    if pattern.trim().is_empty() {
        return Err("Pass an explicit song or artist query.".into());
    }
    let mut search = Coordinator::default();
    let generation = search.start(
        Query {
            pattern,
            page_size: 3,
            ..Query::default()
        },
        &[source],
    )?;
    while search.busy() {
        if let Some(batch) = search.poll() {
            assert_eq!(batch.generation, generation);
            for provider in batch.providers {
                let page = provider.result?;
                println!(
                    "{} returned {} catalog entries.",
                    provider.provider.capability().name,
                    page.items.len()
                );
                for item in page.items {
                    println!(
                        "{} — {} ({}, {:?})",
                        item.title.as_deref().unwrap_or("Unknown title"),
                        item.artist.as_deref().unwrap_or("Unknown artist"),
                        item.tracks.as_ref().map_or_else(
                            || "track list unknown".into(),
                            |tracks| format!("{} tracks", tracks.len())
                        ),
                        item.import
                    );
                }
            }
            return Ok(());
        }
        thread::sleep(Duration::from_millis(10));
    }
    Err("Catalog search ended before producing a result.".into())
}
