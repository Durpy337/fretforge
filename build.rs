//! Gives the Windows .exe its icon and version details.

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed=assets/icon/fretforge.ico");
    #[cfg(windows)]
    windows_details();
}

#[cfg(windows)]
fn windows_details() {
    let mut details = winresource::WindowsResource::new();
    details
        .set_icon("assets/icon/fretforge.ico")
        .set("ProductName", "FretForge")
        .set("FileDescription", "FretForge")
        .set(
            "LegalCopyright",
            "Copyright (C) 2026 Durpy337. GNU GPL version 3 or later.",
        )
        .set("InternalName", "FretForge")
        .set("OriginalFilename", "fretforge.exe");
    if let Err(error) = details.compile() {
        // The app works the same without them, so a missing Windows SDK does not stop a build.
        println!("cargo::warning=The .exe has no icon or version details: {error}");
    }
}
