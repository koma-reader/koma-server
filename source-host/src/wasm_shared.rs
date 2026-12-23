macro_rules! shared_wit_conversions {
    ($wit:ident) => {
        fn encode_memo(memo: &Map<String, Value>) -> Option<String> {
            (!memo.is_empty()).then(|| serde_json::to_string(memo).unwrap_or_default())
        }

        fn decode_memo(memo: Option<&str>) -> Map<String, Value> {
            memo.filter(|text| !text.is_empty())
                .and_then(|text| serde_json::from_str(text).ok())
                .unwrap_or_default()
        }

        fn to_wit_strategy(strategy: UpdateStrategy) -> $wit::UpdateStrategy {
            match strategy {
                UpdateStrategy::AlwaysUpdate => $wit::UpdateStrategy::AlwaysUpdate,
                UpdateStrategy::OnlyFetchOnce => $wit::UpdateStrategy::OnlyFetchOnce,
            }
        }

        fn from_wit_strategy(strategy: $wit::UpdateStrategy) -> UpdateStrategy {
            match strategy {
                $wit::UpdateStrategy::AlwaysUpdate => UpdateStrategy::AlwaysUpdate,
                $wit::UpdateStrategy::OnlyFetchOnce => UpdateStrategy::OnlyFetchOnce,
            }
        }

        fn to_wit_tri_state(state: TriState) -> $wit::TriState {
            match state {
                TriState::Ignore => $wit::TriState::Ignore,
                TriState::Include => $wit::TriState::Include,
                TriState::Exclude => $wit::TriState::Exclude,
            }
        }

        fn from_wit_tri_state(state: $wit::TriState) -> TriState {
            match state {
                $wit::TriState::Ignore => TriState::Ignore,
                $wit::TriState::Include => TriState::Include,
                $wit::TriState::Exclude => TriState::Exclude,
            }
        }

        pub(crate) fn from_wit_preference(pref: $wit::Preference) -> Preference {
            match pref.kind {
                $wit::PreferenceKind::SwitchPref(inner) => Preference::SwitchPreference {
                    key: pref.key,
                    title: pref.title,
                    summary: pref.summary,
                    visible: pref.visible,
                    enabled: pref.enabled,
                    current_value: inner.current_value,
                    default: inner.default_value,
                },
                $wit::PreferenceKind::CheckBoxPref(inner) => Preference::CheckBoxPreference {
                    key: pref.key,
                    title: pref.title,
                    summary: pref.summary,
                    visible: pref.visible,
                    enabled: pref.enabled,
                    current_value: inner.current_value,
                    default: inner.default_value,
                },
                $wit::PreferenceKind::EditTextPref(inner) => Preference::EditTextPreference {
                    key: pref.key,
                    title: pref.title,
                    summary: pref.summary,
                    visible: pref.visible,
                    enabled: pref.enabled,
                    current_value: inner.current_value,
                    default: inner.default_value,
                    dialog_title: inner.dialog_title,
                    dialog_message: inner.dialog_message,
                    text: inner.text,
                },
                $wit::PreferenceKind::ListPref(inner) => Preference::ListPreference {
                    key: pref.key,
                    title: pref.title,
                    summary: pref.summary,
                    visible: pref.visible,
                    enabled: pref.enabled,
                    current_value: inner.current_value,
                    default: inner.default_value,
                    entries: inner.entries,
                    entry_values: inner.entry_values,
                },
                $wit::PreferenceKind::MultiSelectListPref(inner) => {
                    Preference::MultiSelectListPreference {
                        key: pref.key,
                        title: pref.title,
                        summary: pref.summary,
                        visible: pref.visible,
                        enabled: pref.enabled,
                        current_value: inner.current_value,
                        default: inner.default_value,
                        dialog_title: inner.dialog_title,
                        dialog_message: inner.dialog_message,
                        entries: inner.entries,
                        entry_values: inner.entry_values,
                    }
                }
            }
        }

        pub(crate) fn to_wit_pref_value(value: &PrefValue) -> $wit::PrefValue {
            match value {
                PrefValue::Bool(flag) => $wit::PrefValue::BoolVal(*flag),
                PrefValue::Text(text) => $wit::PrefValue::Text(text.clone()),
                PrefValue::Multi(items) => $wit::PrefValue::Multi(items.clone()),
            }
        }

        pub(crate) fn from_wit_source_info(info: $wit::SourceInfo) -> SourceInfo {
            SourceInfo {
                id: info.id,
                name: info.name,
                lang: info.lang,
                supports_latest: info.supports_latest,
                is_configurable: info.is_configurable,
                display_name: info.display_name,
                base_url: info.base_url,
                home_url: info.home_url,
            }
        }

        pub(crate) fn from_wit_manifest(manifest: $wit::Manifest) -> Manifest {
            Manifest {
                pkg: manifest.pkg,
                name: manifest.name,
                lang: manifest.lang,
                version_code: manifest.version_code,
                content_warning: manifest.content_warning,
                sources: manifest
                    .sources
                    .into_iter()
                    .map(from_wit_source_info)
                    .collect(),
            }
        }

        pub(crate) fn from_wit_fetched(fetched: $wit::Fetched) -> Fetched {
            Fetched {
                content_type: fetched.content_type,
                body: fetched.body,
            }
        }

        pub(crate) fn from_wit_urls(urls: $wit::Urls) -> (Option<String>, Vec<Option<String>>) {
            (urls.manga_url, urls.chapter_urls)
        }

        pub(crate) fn from_wit_error(error: $wit::SourceError) -> SourceError {
            match error {
                $wit::SourceError::Http(code) => SourceError::Http { code },
                $wit::SourceError::Io(host_unreachable) => SourceError::Io { host_unreachable },
                $wit::SourceError::Unsupported => SourceError::Unsupported,
                $wit::SourceError::NotFound => SourceError::NotFound,
                $wit::SourceError::Other(message) => SourceError::Other(message),
            }
        }
    };
}

pub(crate) use shared_wit_conversions;

macro_rules! wit_enum_conversions {
    ($to_fn:ident, $from_fn:ident, $domain:ident, $wit:ident; $($variant:ident),+ $(,)?) => {
        fn $to_fn(value: $domain) -> $wit::$domain {
            match value {
                $($domain::$variant => $wit::$domain::$variant,)+
            }
        }

        fn $from_fn(value: $wit::$domain) -> $domain {
            match value {
                $($wit::$domain::$variant => $domain::$variant,)+
            }
        }
    };
}

pub(crate) use wit_enum_conversions;
