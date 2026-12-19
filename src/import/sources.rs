//! Import source capabilities. Retrieval is independent of score decoding.
use super::Format;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum SourceId {
    #[default]
    LocalMusic,
    NativeProject,
    DirectMusicUrl,
    Songsterr,
    UltimateGuitar,
    Gtptabs,
    GuitarProTabs,
    CommunityProjectUrl,
    CommunityRepository,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Input {
    File,
    FileAndUrl,
    Url,
    Repository,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Availability {
    Available,
    OpenProject,
    Planned,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Capability {
    CatalogSearch,
    ResultMetadata,
    DirectFileRetrieval,
    StructuredScoreRetrieval,
    RecordingMetadata,
    ExternalNavigation,
}

pub struct Source {
    pub id: SourceId,
    pub key: &'static str,
    pub name: &'static str,
    pub input: Input,
    pub formats: &'static [Format],
    pub native_project: bool,
    pub availability: Availability,
    pub requires_network: bool,
    pub limits: &'static str,
    pub capabilities: &'static [Capability],
}

pub const MUSIC_EXTENSIONS: &[&str] = &["gp3", "gp4", "gp5", "gpx", "gp", "mid", "midi"];
pub const SONGSTERR_JSON_EXTENSIONS: &[&str] = &["json"];
const MUSIC: &[Format] = &[
    Format::Gp3,
    Format::Gp4,
    Format::Gp5,
    Format::Gpx,
    Format::Gp,
    Format::Midi,
];

const fn candidate(id: SourceId, key: &'static str, name: &'static str) -> Source {
    Source {
        id,
        key,
        name,
        input: Input::Url,
        formats: &[],
        native_project: false,
        availability: Availability::Planned,
        requires_network: true,
        limits: "Candidate provider. Supported formats depend on an approved access method.",
        capabilities: &[],
    }
}

pub const SOURCES: &[Source] = &[
    Source {
        id: SourceId::LocalMusic,
        key: "local-music",
        name: "Local music file",
        input: Input::File,
        formats: MUSIC,
        native_project: false,
        availability: Availability::Available,
        requires_network: false,
        limits: "Guitar Pro 3–8 and Standard MIDI type 0/1 with PPQ timing.",
        capabilities: &[],
    },
    Source {
        id: SourceId::NativeProject,
        key: "native-project",
        name: "Native FretForge project",
        input: Input::File,
        formats: &[],
        native_project: true,
        availability: Availability::OpenProject,
        requires_network: false,
        limits: "Use Open Project for .ffsong files to retain their save path.",
        capabilities: &[],
    },
    Source {
        id: SourceId::DirectMusicUrl,
        key: "direct-music-url",
        name: "Direct music file URL",
        input: Input::Url,
        formats: MUSIC,
        native_project: false,
        availability: Availability::Available,
        requires_network: true,
        limits: "Authorized public HTTPS links to Guitar Pro or MIDI files.",
        capabilities: &[Capability::DirectFileRetrieval],
    },
    Source {
        id: SourceId::Songsterr,
        key: "songsterr",
        name: "Songsterr",
        input: Input::FileAndUrl,
        formats: &[Format::SongsterrJson],
        native_project: false,
        availability: Availability::Available,
        requires_network: false,
        limits: "Import a Songsterr revision JSON file from your computer.",
        capabilities: &[
            Capability::CatalogSearch,
            Capability::ResultMetadata,
            Capability::ExternalNavigation,
        ],
    },
    candidate(
        SourceId::UltimateGuitar,
        "ultimate-guitar",
        "Ultimate Guitar",
    ),
    candidate(SourceId::Gtptabs, "gtptabs", "GTPTabs"),
    Source {
        id: SourceId::GuitarProTabs,
        key: "guitar-pro-tabs",
        name: "GuitarProTabs.org",
        input: Input::Url,
        formats: &[
            Format::Gp3,
            Format::Gp4,
            Format::Gp5,
            Format::Gpx,
            Format::Gp,
        ],
        native_project: false,
        availability: Availability::Available,
        requires_network: true,
        limits: "Search the public catalog or enter a GuitarProTabs.org song or tab page. Downloads require a selection.",
        capabilities: &[
            Capability::CatalogSearch,
            Capability::ResultMetadata,
            Capability::DirectFileRetrieval,
            Capability::ExternalNavigation,
        ],
    },
    Source {
        id: SourceId::CommunityProjectUrl,
        key: "community-project-url",
        name: "Community project URL",
        input: Input::Url,
        formats: &[],
        native_project: true,
        availability: Availability::Planned,
        requires_network: true,
        limits: "Planned for authorized links to shared FretForge projects.",
        capabilities: &[],
    },
    Source {
        id: SourceId::CommunityRepository,
        key: "community-repository",
        name: "Community repository",
        input: Input::Repository,
        formats: &[],
        native_project: true,
        availability: Availability::Planned,
        requires_network: true,
        limits: "Planned for repositories with documented access and provenance.",
        capabilities: &[],
    },
];

impl SourceId {
    pub fn capability(self) -> &'static Source {
        SOURCES
            .iter()
            .find(|source| source.id == self)
            .expect("each source has capabilities")
    }

    pub fn supports(self, capability: Capability) -> bool {
        self.capability().capabilities.contains(&capability)
    }
}

/// Provenance supplied by an authorized retriever. It never triggers retrieval.
pub struct Provenance {
    pub source: SourceId,
    pub filename: Option<String>,
    pub origin: Option<String>,
}
