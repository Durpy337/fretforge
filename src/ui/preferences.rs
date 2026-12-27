use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
pub enum Workspace {
    #[default]
    Home,
    Library,
    Community,
    #[serde(alias = "SyncEditor")]
    Practice,
    Composer,
    Arrange,
    Mixer,
    Settings,
}

impl Workspace {
    pub const ALL: [Self; 8] = [
        Self::Home,
        Self::Library,
        Self::Community,
        Self::Practice,
        Self::Composer,
        Self::Arrange,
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
            Self::Arrange => "Arrange",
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
            Self::Arrange => Icon::Arrange,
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
    pub reduced_motion: bool,
    pub instrument: super::new_song::InstrumentConfiguration,
    pub practice_instrument: Option<super::tab::tuning::Settings>,
    pub recent_projects: Vec<std::path::PathBuf>,
    pub tablature: super::tab::Display,
    pub audio: fretforge::audio::device::Settings,
    pub last_master_volume: Option<u8>,
    pub search: super::search::Preferences,
    pub(super) video_dock: super::video::DockPreferences,
    pub(super) reference: super::reference::Preferences,
    pub file_personal:
        std::collections::BTreeMap<std::path::PathBuf, super::tab::practice_controls::Personal>,
    pub personal: std::collections::BTreeMap<uuid::Uuid, super::tab::practice_controls::Personal>,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            sidebar_collapsed: true,
            workspace: Workspace::default(),
            theme: Theme::default(),
            reduced_motion: false,
            instrument: Default::default(),
            practice_instrument: None,
            recent_projects: Vec::new(),
            tablature: Default::default(),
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
    fn rail_defaults_to_collapsed_and_preserves_saved_expansion() {
        assert!(Preferences::default().sidebar_collapsed);
        let previous: Preferences = serde_json::from_str(r#"{"sidebar_collapsed":false}"#).unwrap();
        assert!(!previous.sidebar_collapsed);
        let older: Preferences = serde_json::from_str(r#"{"theme":"Light"}"#).unwrap();
        assert!(older.sidebar_collapsed);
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
