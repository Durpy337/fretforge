use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
pub enum Workspace {
    #[default]
    Home,
    Library,
    Community,
    // Pages that no longer exist open Practice, which holds their tools.
    #[serde(alias = "SyncEditor", alias = "Arrange")]
    Practice,
    Composer,
    Mixer,
    Settings,
}

impl Workspace {
    pub const ALL: [Self; 7] = [
        Self::Home,
        Self::Library,
        Self::Community,
        Self::Practice,
        Self::Composer,
        Self::Mixer,
        Self::Settings,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Home => "Home",
            Self::Library => "Library",
            Self::Community => "Community",
            Self::Practice => "Practice",
            Self::Composer => "Composer",
            Self::Mixer => "Mixer",
            Self::Settings => "Settings",
        }
    }

    pub fn icon(self) -> super::design::Icon {
        use super::design::Icon;
        match self {
            Self::Home => Icon::House,
            Self::Library => Icon::Library,
            Self::Community => Icon::Community,
            Self::Practice => Icon::Guitar,
            Self::Composer => Icon::Composer,
            Self::Mixer => Icon::Mixer,
            Self::Settings => Icon::Settings,
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
pub enum Theme {
    #[default]
    Dark,
    Light,
}

#[derive(Deserialize, Serialize)]
#[serde(default)]
pub struct Preferences {
    pub workspace: Workspace,
    pub sidebar_collapsed: bool,
    pub theme: Theme,
    pub look: super::design::Look,
    pub reduced_motion: bool,
    pub instrument: super::new_song::InstrumentConfiguration,
    pub practice_instrument: Option<super::tab::tuning::Settings>,
    /// Songs that were opened or saved, the latest first.
    pub recent_projects: Vec<std::path::PathBuf>,
    /// When each of them was last opened or saved, in seconds since 1970.
    pub last_opened: std::collections::HashMap<std::path::PathBuf, u64>,
    pub(super) song_order: super::songs::Order,
    pub tablature: super::tab::Display,
    /// Whether Composer shows its fretboard.
    pub composer_fretboard: bool,
    /// How every fretboard is turned.
    pub(super) neck: super::tab::Turn,
    pub(super) practice_fretboard: super::tab::FretboardOptions,
    pub audio: fretforge::audio::device::Settings,
    pub last_master_volume: Option<u8>,
    pub search: super::search::Preferences,
    pub(super) video_dock: super::video::DockPreferences,
    pub(super) reference: super::reference::Preferences,
    pub file_personal:
        std::collections::BTreeMap<std::path::PathBuf, super::tab::practice_controls::Personal>,
    pub personal: std::collections::BTreeMap<uuid::Uuid, super::tab::practice_controls::Personal>,
}

impl Preferences {
    /// Reads saved preferences before eframe starts. Any problem just means the defaults.
    pub(super) fn stored(path: Option<&std::path::Path>) -> Option<Self> {
        let path = match path {
            Some(path) => path.to_owned(),
            None => eframe::storage_dir(super::APP_ID)?.join("app.ron"),
        };
        Self::from_storage(&std::fs::read_to_string(path).ok()?)
    }

    fn from_storage(text: &str) -> Option<Self> {
        let values: std::collections::HashMap<String, String> = ron::from_str(text).ok()?;
        ron::from_str(values.get(super::PREFERENCES_KEY)?).ok()
    }

    /// Applies the saved theme, colors and motion setting to every control.
    pub(super) fn apply_look(&self, ctx: &eframe::egui::Context) {
        super::design::apply(ctx, self.theme, self.look, self.reduced_motion);
    }
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            sidebar_collapsed: true,
            workspace: Workspace::default(),
            theme: Theme::default(),
            look: Default::default(),
            reduced_motion: false,
            instrument: Default::default(),
            practice_instrument: None,
            recent_projects: Vec::new(),
            last_opened: Default::default(),
            song_order: Default::default(),
            tablature: Default::default(),
            composer_fretboard: false,
            neck: Default::default(),
            practice_fretboard: Default::default(),
            audio: Default::default(),
            last_master_volume: None,
            search: Default::default(),
            video_dock: Default::default(),
            reference: Default::default(),
            file_personal: Default::default(),
            personal: Default::default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_colors_are_readable_before_the_window_opens() {
        let mut saved = Preferences::default();
        saved.look.custom = Some([1, 200, 3]);
        saved.reduced_motion = true;
        let value = ron::to_string(&saved).unwrap();
        let file = std::collections::HashMap::from([
            ("egui", "()".to_owned()),
            (super::super::PREFERENCES_KEY, value),
        ]);
        let read = Preferences::from_storage(&ron::to_string(&file).unwrap()).unwrap();
        assert!(read.look == saved.look && read.reduced_motion);
        assert!(Preferences::from_storage("damaged").is_none());
    }

    #[test]
    fn rail_defaults_to_collapsed_and_preserves_saved_expansion() {
        assert!(Preferences::default().sidebar_collapsed);
        let previous: Preferences = serde_json::from_str(r#"{"sidebar_collapsed":false}"#).unwrap();
        assert!(!previous.sidebar_collapsed);
        let older: Preferences = serde_json::from_str(r#"{"theme":"Light"}"#).unwrap();
        assert!(older.sidebar_collapsed);
        assert!(older.look == Default::default());
    }

    #[test]
    fn the_removed_arrange_page_opens_practice() {
        let old: Preferences = serde_json::from_str(r#"{"workspace":"Arrange"}"#).unwrap();
        assert!(old.workspace == Workspace::Practice);
    }

    #[test]
    fn legacy_sync_editor_workspace_migrates_to_practice() {
        let legacy: Preferences =
            serde_json::from_str(r#"{"workspace":"SyncEditor","sidebar_collapsed":false}"#)
                .unwrap();
        assert!(legacy.workspace == Workspace::Practice);
        assert!(!legacy.sidebar_collapsed);
        assert!(
            !Workspace::ALL
                .iter()
                .any(|workspace| workspace.label() == "Sync Editor")
        );
        assert_eq!(
            serde_json::to_value(&legacy).unwrap()["workspace"],
            "Practice"
        );
    }
}
