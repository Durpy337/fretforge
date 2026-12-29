use std::time::{Duration, Instant};

use fretforge::music::Song;

use super::*;

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn wait(songs: &mut Songs, ctx: &Context, prefs: &Preferences) {
    let start = Instant::now();
    loop {
        songs.update(ctx, Workspace::Library, prefs);
        if songs.results.is_none() {
            return;
        }
        assert!(start.elapsed() < Duration::from_secs(20), "still reading");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn named(title: &str, artist: &str) -> Project {
    let mut song = Song::blank();
    song.title = title.into();
    song.artist = artist.into();
    Project::new(song)
}

#[test]
fn songs_are_read_searched_sorted_and_read_again_after_a_change() -> TestResult {
    let folder = tempfile::tempdir()?;
    let file = |name: &str| folder.path().join(name);
    let demo = Project::from_bytes(include_bytes!(
        "../../../tests/fixtures/switchyard-study.ffsong"
    ))?;
    demo.save(&file("a.ffsong"))?;
    named("Lantern Circuit", "Zed").save(&file("b.ffsong"))?;
    named("Amber", "Cedar").save(&file("c.ffsong"))?;
    std::fs::write(file("d.ffsong"), b"not a project")?;
    let mut prefs = Preferences::default();
    for name in [
        "gone.ffsong",
        "d.ffsong",
        "c.ffsong",
        "b.ffsong",
        "a.ffsong",
    ] {
        prefs.remember(file(name));
    }
    let (ctx, mut songs) = (Context::default(), Songs::default());
    wait(&mut songs, &ctx, &prefs);

    let copper = songs.facts(&file("a.ffsong")).ok_or("facts")?;
    assert_eq!(copper.parts.len(), demo.song.tracks.len());
    assert!(copper.detail().contains("3 tracks · B standard"));
    assert!(songs.missing(&file("gone.ffsong")));
    assert_eq!(songs.title(&file("gone.ffsong")), "gone.ffsong");
    assert!(songs.broken(&file("d.ffsong")) && !songs.missing(&file("d.ffsong")));

    let names = |songs: &Songs, prefs: &Preferences| -> Vec<String> {
        let list = songs.listed(prefs);
        list.iter()
            .map(|path| recent_label(path)[..1].to_owned())
            .collect()
    };
    assert_eq!(names(&songs, &prefs), ["a", "b", "c", "d", "g"]);
    prefs.song_order = Order::Title;
    assert_eq!(names(&songs, &prefs), ["c", "a", "d", "g", "b"]);
    prefs.song_order = Order::Artist;
    assert_eq!(names(&songs, &prefs)[..3], ["c", "a", "b"]);
    songs.query = "zed LANTERN".into();
    assert_eq!(names(&songs, &prefs), ["b"]);
    songs.query = "b standard".into();
    assert_eq!(names(&songs, &prefs), ["a"]);

    named("Lantern Circuit, second version", "Zed").save(&file("b.ffsong"))?;
    songs.page_shown(Workspace::Practice);
    wait(&mut songs, &ctx, &prefs);
    assert!(songs.title(&file("b.ffsong")).ends_with("second version"));
    Ok(())
}

#[test]
fn the_list_is_bounded_and_forgets_only_what_was_asked() {
    let mut prefs = Preferences::default();
    for index in 0..LIMIT + 3 {
        prefs.remember(PathBuf::from(format!("{index}.ffsong")));
    }
    assert_eq!(prefs.recent_projects.len(), LIMIT);
    assert_eq!(prefs.last_opened.len(), LIMIT);
    let newest = prefs.recent_projects[0].clone();
    assert_eq!(prefs.opened(&newest), "Just now");
    prefs.forget(&newest);
    assert_eq!(prefs.recent_projects.len(), LIMIT - 1);
    assert_eq!(prefs.opened(&newest), "");
}

#[test]
fn times_are_told_in_everyday_words() {
    let day = 86_400;
    for (seconds, text) in [
        (0, "Just now"),
        (60, "1 minute ago"),
        (7_200, "2 hours ago"),
        (day, "1 day ago"),
        (13 * day, "13 days ago"),
        (14 * day, "2 weeks ago"),
        (61 * day, "2 months ago"),
        (800 * day, "2 years ago"),
    ] {
        assert_eq!(ago(1_000_000_000 - seconds, 1_000_000_000), text);
    }
    // A clock that was set back does not break the list.
    assert_eq!(ago(20, 10), "Just now");
}

#[test]
fn a_song_opened_from_the_list_leaves_home_for_practice_or_composer() -> TestResult {
    let folder = tempfile::tempdir()?;
    let path = folder.path().join("song.ffsong");
    named("Amber", "").save(&path)?;
    let (ctx, mut app) = (Context::default(), FretForge::default());
    app.open_song(path.clone(), None, &ctx);
    assert!(app.preferences.workspace == Workspace::Practice);
    app.preferences.workspace = Workspace::Home;
    app.open_song(path.clone(), Some(Workspace::Composer), &ctx);
    assert!(app.preferences.workspace == Workspace::Composer);

    // A file that is gone keeps the page and its place in the list.
    app.preferences.workspace = Workspace::Library;
    let missing = folder.path().join("gone.ffsong");
    app.preferences.remember(missing.clone());
    app.open_song(missing.clone(), None, &ctx);
    assert!(app.preferences.workspace == Workspace::Library);
    assert_eq!(app.preferences.recent_projects.first(), Some(&missing));
    Ok(())
}
