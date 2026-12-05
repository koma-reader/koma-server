#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WebUiFlavor {
    Webui,
    Vui,
    Custom,
}

impl WebUiFlavor {
    pub const DEFAULT: Self = Self::Webui;

    #[must_use]
    pub fn ui_name(self) -> &'static str {
        match self {
            Self::Webui => "WebUI",
            Self::Vui => "VUI",
            Self::Custom => "Custom",
        }
    }

    #[must_use]
    pub fn repo_url(self) -> &'static str {
        match self {
            Self::Webui => "https://github.com/Suwayomi/Suwayomi-WebUI-preview",
            Self::Vui => "https://github.com/Suwayomi/Suwayomi-VUI",
            Self::Custom => "repoURL",
        }
    }

    #[must_use]
    pub fn version_mapping_url(self) -> &'static str {
        match self {
            Self::Webui => {
                "https://raw.githubusercontent.com/Suwayomi/Suwayomi-WebUI/master/versionToServerVersionMapping.json"
            }
            Self::Vui => {
                "https://raw.githubusercontent.com/Suwayomi/Suwayomi-VUI/main/versionToServerVersionMapping.json"
            }
            Self::Custom => "versionMappingUrl",
        }
    }

    #[must_use]
    pub fn latest_release_info_url(self) -> &'static str {
        match self {
            Self::Webui => {
                "https://api.github.com/repos/Suwayomi/Suwayomi-WebUI-preview/releases/latest"
            }
            Self::Vui => "https://api.github.com/repos/Suwayomi/Suwayomi-VUI/releases/latest",
            Self::Custom => "latestReleaseInfoURL",
        }
    }

    #[must_use]
    pub fn base_file_name(self) -> &'static str {
        match self {
            Self::Webui => "Suwayomi-WebUI",
            Self::Vui => "Suwayomi-VUI-Web",
            Self::Custom => "baseFileName",
        }
    }

    #[must_use]
    pub fn is_default(self) -> bool {
        self == Self::DEFAULT
    }

    #[must_use]
    pub fn from_name(value: &str) -> Self {
        match value {
            "WebUI" => Self::Webui,
            "VUI" => Self::Vui,
            "Custom" => Self::Custom,
            _ => Self::DEFAULT,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WebUiChannel {
    Bundled,
    Stable,
    Preview,
}

impl WebUiChannel {
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Bundled => "BUNDLED",
            Self::Stable => "STABLE",
            Self::Preview => "PREVIEW",
        }
    }

    #[must_use]
    pub fn from_name(channel: &str) -> Self {
        let lower = channel.to_lowercase();
        match lower.as_str() {
            "bundled" => Self::Bundled,
            "preview" => Self::Preview,
            _ => Self::Stable,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MappingEntry {
    pub ui_version: Option<String>,
    pub server_version: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Compatibility<'a> {
    pub channel: WebUiChannel,
    pub server_version: &'a str,
    pub bundled_tag: &'a str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateState {
    Idle,
    Downloading,
    Finished,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AboutWebUi {
    pub channel: WebUiChannel,
    pub tag: String,
    pub update_timestamp: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebUiUpdateInfo {
    pub channel: WebUiChannel,
    pub tag: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebUiUpdateStatus {
    pub info: WebUiUpdateInfo,
    pub state: UpdateState,
    pub progress: i32,
}
