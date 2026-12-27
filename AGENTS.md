# Working on FretForge

- Use stable Rust and Cargo. Target native Windows 10 and 11 first and isolate platform-specific details to keep cross-platform support practical.
- Use egui and eframe. Keep the app offline-first and free of Electron, mandatory accounts, telemetry, subscriptions, and mandatory centralized services.
- Keep modules focused and documented. Keep musical data independent of GUI, providers, audio, and file formats. Support arbitrary string counts and keep pitch separate from fingering.
- Keep session state independent of workspace navigation. Treat unfinished features as unavailable in the UI.
- Prefer maintained, compatible dependencies and review their licenses. Avoid unnecessary dependencies and unsafe code. Document any justified unsafe code and report recoverable errors descriptively.
- Use permitted provider access methods. Preserve attribution and licensing, and keep credentials out of source.
- Treat imported data as untrusted. Enforce archive limits, validate schemas and paths, and never execute project content.
- Follow [IMPORT_FIDELITY.md](IMPORT_FIDELITY.md) when adding or changing a score adapter. Verify encoded fixtures and musical events as well as successful parsing.
- Preserve existing functionality and update ROADMAP.md and CHANGELOG.md after meaningful changes.
- Update HANDOFF.md after each substantial implementation stage, including unfinished stages. Record completed work, verification results, known blockers, and the next concrete step.
- Keep HANDOFF.md short (under 10 KB). Move finished milestones verbatim to [HANDOFF_ARCHIVE.md](HANDOFF_ARCHIVE.md) and read the archive only by targeted search.
- Run `cargo fmt`, `cargo check`, `cargo clippy`, and `cargo test` after implementation.
- Get permission before committing or pushing changes.
