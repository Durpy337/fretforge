use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
pub enum Workspace {
    #[default]
    Home,
    Library,
    Community,
    Practice,
    Composer,
    Arrange,
    Mixer,
    SyncEditor,
    Settings,
}

impl Workspace {
    pub const ALL: [Self; 9] = [
        Self::Home,
        Self::Library,
        Self::Community,
        Self::Practice,
        Self::Composer,
        Self::Arrange,
        Self::Mixer,
        Self::SyncEditor,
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
            Self::SyncEditor => "Sync Editor",
            Self::Settings => "Settings",
        }
    }

    /// Icon line segments on a 16-point grid.
    pub fn icon(self) -> &'static [&'static [(f32, f32)]] {
        match self {
            Self::Home => &[
                &[(1., 8.), (8., 2.), (15., 8.)],
                &[(3., 7.), (3., 14.), (13., 14.), (13., 7.)],
            ],
            Self::Library => &[
                &[(2., 2.), (2., 14.)],
                &[(6., 2.), (6., 14.)],
                &[(10., 2.), (14., 14.)],
            ],
            Self::Community => &[
                &[(1., 13.), (4., 9.), (7., 13.)],
                &[(9., 13.), (12., 9.), (15., 13.)],
                &[(4., 4.), (4., 6.)],
                &[(12., 4.), (12., 6.)],
            ],
            Self::Practice => &[&[(4., 2.), (14., 8.), (4., 14.), (4., 2.)]],
            Self::Composer => &[
                &[(6., 12.), (6., 3.), (14., 1.), (14., 10.)],
                &[(6., 12.), (2., 14.), (2., 11.), (6., 10.)],
                &[(14., 10.), (10., 12.), (10., 9.), (14., 8.)],
            ],
            Self::Arrange => &[
                &[(2., 5.), (14., 5.), (11., 2.)],
                &[(14., 11.), (2., 11.), (5., 14.)],
            ],
            Self::Mixer => &[
                &[(3., 2.), (3., 14.)],
                &[(8., 2.), (8., 14.)],
                &[(13., 2.), (13., 14.)],
                &[(1., 6.), (5., 6.)],
                &[(6., 10.), (10., 10.)],
                &[(11., 5.), (15., 5.)],
            ],
            Self::SyncEditor => &[&[
                (1., 8.),
                (4., 8.),
                (6., 3.),
                (9., 13.),
                (11., 8.),
                (15., 8.),
            ]],
            Self::Settings => &[
                &[
                    (6., 2.),
                    (10., 2.),
                    (14., 6.),
                    (14., 10.),
                    (10., 14.),
                    (6., 14.),
                    (2., 10.),
                    (2., 6.),
                    (6., 2.),
                ],
                &[(6., 8.), (8., 6.), (10., 8.), (8., 10.), (6., 8.)],
            ],
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
pub enum Theme {
    #[default]
    Dark,
    Light,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Preferences {
    pub workspace: Workspace,
    pub sidebar_collapsed: bool,
    pub theme: Theme,
    pub instrument: super::new_song::InstrumentConfiguration,
    pub practice_instrument: Option<super::tab::tuning::Settings>,
    pub recent_projects: Vec<std::path::PathBuf>,
    pub tablature: super::tab::Display,
    pub audio: fretforge::audio::device::Settings,
    pub search: super::search::Preferences,
    pub(super) video_dock: super::video::DockPreferences,
    pub(super) reference: super::reference::Preferences,
    pub file_personal:
        std::collections::BTreeMap<std::path::PathBuf, super::tab::practice_controls::Personal>,
    pub personal: std::collections::BTreeMap<uuid::Uuid, super::tab::practice_controls::Personal>,
}
