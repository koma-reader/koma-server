use std::sync::Arc;

use async_graphql::dataloader::DataLoader;
use async_graphql::{ComplexObject, Context, Error, InputObject, Result, SimpleObject, Union};
use turso::Row;

use crate::extension::ContentWarning as CoreContentWarning;
use crate::graphql::cursor::Cursor;
use crate::graphql::filter::ContentWarning;
use crate::graphql::loaders::extension_data_loader::ExtensionForSourceDataLoader;
use crate::graphql::loaders::manga_data_loader::{
    MangaCountForSourceDataLoader, MangaForSourceDataLoader,
};
use crate::graphql::loaders::meta_data_loader::SourceMetaDataLoader;
use crate::graphql::long_as_string::LongString;
use crate::graphql::node_list::PageInfo;
use crate::source::{
    Filter as SourceFilter, Preference as SourcePreference, Source, SourceRegistry,
    TriState as SourceTriState,
};

use super::extension_type::{ExtensionType, proxy_extension_icon_url};
use super::manga_type::MangaNodeList;
use super::meta_type::SourceMetaType;
use super::row_helpers::{
    loader_error, make_node_list_page_info, only_total_count_selected, row_i64, row_opt_i32,
    row_string,
};

#[derive(Clone, Debug, PartialEq, Eq, SimpleObject)]
#[graphql(complex)]
pub struct SourceType {
    pub id: LongString,
    pub name: String,
    pub lang: String,
    pub content_warning: ContentWarning,
    pub icon_url: String,
    pub supports_latest: bool,
    pub is_configurable: bool,
    #[graphql(deprecation = ", replace with contentWarning")]
    pub is_nsfw: bool,
    pub display_name: String,
    pub home_url: Option<String>,
    #[graphql(deprecation = ", replace with homeUrl")]
    pub base_url: Option<String>,
}

impl SourceType {
    pub const SELECT_COLUMNS: &'static str =
        "source.id, source.name, source.lang, source.content_warning, extension.pkg_name";

    pub fn from_row(row: &Row, source: Option<&dyn Source>) -> Result<Self, crate::graphql::Error> {
        Self::from_row_at(row, 0, source)
    }

    pub fn from_row_at(
        row: &Row,
        offset: usize,
        source: Option<&dyn Source>,
    ) -> Result<Self, crate::graphql::Error> {
        let id = row_i64(row, offset)?;
        let name = row_string(row, offset + 1)?;
        let lang = row_string(row, offset + 2)?;
        let cw_raw = row_opt_i32(row, offset + 3)?.unwrap_or(0);
        let pkg_name = row_string(row, offset + 4)?;
        let content_warning = ContentWarning::from(CoreContentWarning::from_value(cw_raw));
        let is_nsfw = cw_raw >= ContentWarning::Mixed.ordinal();
        let icon_url = proxy_extension_icon_url(&pkg_name);
        let (supports_latest, is_configurable, display_name, home_url, base_url) = match source {
            Some(src) => {
                let info = src.info();
                (
                    info.supports_latest,
                    info.is_configurable,
                    info.display_name.clone(),
                    info.home_url.clone(),
                    info.base_url.clone(),
                )
            }
            None => (
                false,
                false,
                format!("{name} ({})", lang.to_uppercase()),
                None,
                None,
            ),
        };
        Ok(Self {
            id: LongString::new(id),
            name,
            lang,
            content_warning,
            icon_url,
            supports_latest,
            is_configurable,
            is_nsfw,
            display_name,
            home_url,
            base_url,
        })
    }
}

#[ComplexObject]
impl SourceType {
    async fn manga(&self, ctx: &Context<'_>) -> Result<MangaNodeList> {
        if only_total_count_selected(ctx) {
            let count = ctx
                .data::<DataLoader<MangaCountForSourceDataLoader>>()?
                .load_one(self.id.value())
                .await
                .map_err(loader_error)?
                .unwrap_or(0);
            let mut list = MangaNodeList::from_nodes(Vec::new());
            list.total_count = count;
            return Ok(list);
        }
        let loader = ctx.data::<DataLoader<MangaForSourceDataLoader>>()?;
        Ok(loader
            .load_one(self.id.value())
            .await
            .map_err(loader_error)?
            .unwrap_or_else(|| MangaNodeList::from_nodes(Vec::new())))
    }

    async fn extension(&self, ctx: &Context<'_>) -> Result<ExtensionType> {
        let loader = ctx.data::<DataLoader<ExtensionForSourceDataLoader>>()?;
        loader
            .load_one(self.id.value())
            .await
            .map_err(loader_error)?
            .ok_or_else(|| {
                Error::new(format!(
                    "Extension not found for source: {}",
                    self.id.value()
                ))
            })
    }

    async fn preferences(&self, ctx: &Context<'_>) -> Result<Vec<Preference>> {
        let Some(registry) = ctx.data_opt::<Arc<SourceRegistry>>() else {
            return Ok(Vec::new());
        };
        let Some(source) = registry.get(self.id.value()) else {
            return Ok(Vec::new());
        };
        let prefs = source
            .preferences()
            .await
            .map_err(|err| Error::new(err.to_string()))?;
        Ok(prefs.iter().map(preference_of).collect())
    }

    async fn filters(&self, ctx: &Context<'_>) -> Result<Vec<Filter>> {
        let Some(registry) = ctx.data_opt::<Arc<SourceRegistry>>() else {
            return Ok(Vec::new());
        };
        let Some(source) = registry.get(self.id.value()) else {
            return Ok(Vec::new());
        };
        let filters = source
            .filters()
            .await
            .map_err(|err| Error::new(err.to_string()))?;
        Ok(filters.iter().map(filter_of).collect())
    }

    async fn meta(&self, ctx: &Context<'_>) -> Result<Vec<SourceMetaType>> {
        let loader = ctx.data::<DataLoader<SourceMetaDataLoader>>()?;
        Ok(loader
            .load_one(self.id.value())
            .await
            .map_err(loader_error)?
            .unwrap_or_default())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, SimpleObject)]
pub struct SourceEdge {
    pub cursor: Cursor,
    #[graphql(owned)]
    pub node: SourceType,
}

#[derive(Clone, Debug, PartialEq, Eq, SimpleObject)]
#[graphql(complex)]
pub struct SourceNodeList {
    pub nodes: Vec<SourceType>,
    pub edges: Vec<SourceEdge>,
    pub page_info: PageInfo,
    pub total_count: i32,
}

node_list_items!(SourceNodeList);

impl SourceNodeList {
    #[must_use]
    pub fn from_nodes(nodes: Vec<SourceType>) -> Self {
        let edges = match (nodes.first(), nodes.last()) {
            (Some(first), Some(last)) => vec![
                SourceEdge {
                    cursor: Cursor::new("0"),
                    node: first.clone(),
                },
                SourceEdge {
                    cursor: Cursor::new((nodes.len() - 1).to_string()),
                    node: last.clone(),
                },
            ],
            _ => Vec::new(),
        };
        let total_count = i32::try_from(nodes.len()).unwrap_or(i32::MAX);
        let page_info = make_node_list_page_info(nodes.len());
        Self {
            nodes,
            edges,
            page_info,
            total_count,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Union)]
pub enum Filter {
    Header(HeaderFilter),
    Separator(SeparatorFilter),
    Select(SelectFilter),
    Text(TextFilter),
    CheckBox(CheckBoxFilter),
    TriState(TriStateFilter),
    Sort(SortFilter),
    Group(GroupFilter),
}

#[derive(Clone, Debug, PartialEq, Eq, SimpleObject)]
pub struct HeaderFilter {
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, SimpleObject)]
pub struct SeparatorFilter {
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, SimpleObject)]
pub struct SelectFilter {
    pub name: String,
    pub values: Vec<String>,
    pub default: i32,
}

#[derive(Clone, Debug, PartialEq, Eq, SimpleObject)]
pub struct TextFilter {
    pub name: String,
    pub default: String,
}

#[derive(Clone, Debug, PartialEq, Eq, SimpleObject)]
pub struct CheckBoxFilter {
    pub name: String,
    pub default: bool,
}

graphql_enum! {
    pub enum TriState {
        Ignore => "IGNORE",
        Include => "INCLUDE",
        Exclude => "EXCLUDE",
    }
}

#[derive(Clone, Debug, PartialEq, Eq, SimpleObject)]
pub struct TriStateFilter {
    pub name: String,
    pub default: TriState,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, SimpleObject, InputObject)]
#[graphql(input_name = "SortSelectionInput")]
pub struct SortSelection {
    pub index: i32,
    pub ascending: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, SimpleObject)]
pub struct SortFilter {
    pub name: String,
    pub values: Vec<String>,
    pub default: Option<SortSelection>,
}

#[derive(Clone, Debug, PartialEq, Eq, SimpleObject)]
pub struct GroupFilter {
    pub name: String,
    pub filters: Vec<Filter>,
}

#[derive(Clone, Debug, PartialEq, Eq, InputObject)]
#[graphql(name = "FilterChangeInput")]
pub struct FilterChange {
    pub position: i32,
    pub select_state: Option<i32>,
    pub text_state: Option<String>,
    pub check_box_state: Option<bool>,
    pub tri_state: Option<TriState>,
    pub sort_state: Option<SortSelection>,
    pub group_change: Option<Box<Self>>,
}

#[must_use]
pub fn filter_of(filter: &SourceFilter) -> Filter {
    match filter {
        SourceFilter::Header { name } => Filter::Header(HeaderFilter { name: name.clone() }),
        SourceFilter::Separator { name } => {
            Filter::Separator(SeparatorFilter { name: name.clone() })
        }
        SourceFilter::Select {
            name,
            values,
            default,
        } => Filter::Select(SelectFilter {
            name: name.clone(),
            values: values.clone(),
            default: *default,
        }),
        SourceFilter::Text { name, default } => Filter::Text(TextFilter {
            name: name.clone(),
            default: default.clone(),
        }),
        SourceFilter::CheckBox { name, default } => Filter::CheckBox(CheckBoxFilter {
            name: name.clone(),
            default: *default,
        }),
        SourceFilter::TriState { name, default } => Filter::TriState(TriStateFilter {
            name: name.clone(),
            default: match default {
                SourceTriState::Include => TriState::Include,
                SourceTriState::Exclude => TriState::Exclude,
                SourceTriState::Ignore => TriState::Ignore,
            },
        }),
        SourceFilter::Group { name, filters } => Filter::Group(GroupFilter {
            name: name.clone(),
            filters: filters.iter().map(filter_of).collect(),
        }),
        SourceFilter::Sort {
            name,
            values,
            default,
        } => Filter::Sort(SortFilter {
            name: name.clone(),
            values: values.clone(),
            default: default.map(|sel| SortSelection {
                index: sel.index,
                ascending: sel.ascending,
            }),
        }),
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Union)]
pub enum Preference {
    Switch(SwitchPreference),
    CheckBox(CheckBoxPreference),
    EditText(EditTextPreference),
    List(ListPreference),
    MultiSelectList(MultiSelectListPreference),
}

#[derive(Clone, Debug, PartialEq, Eq, SimpleObject)]
pub struct SwitchPreference {
    pub key: Option<String>,
    pub title: Option<String>,
    pub summary: Option<String>,
    pub visible: bool,
    pub enabled: bool,
    pub current_value: Option<bool>,
    pub default: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, SimpleObject)]
pub struct CheckBoxPreference {
    pub key: Option<String>,
    pub title: Option<String>,
    pub summary: Option<String>,
    pub visible: bool,
    pub enabled: bool,
    pub current_value: Option<bool>,
    pub default: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, SimpleObject)]
pub struct EditTextPreference {
    pub key: Option<String>,
    pub title: Option<String>,
    pub summary: Option<String>,
    pub visible: bool,
    pub enabled: bool,
    pub current_value: Option<String>,
    pub default: Option<String>,
    pub dialog_title: Option<String>,
    pub dialog_message: Option<String>,
    pub text: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, SimpleObject)]
pub struct ListPreference {
    pub key: Option<String>,
    pub title: Option<String>,
    pub summary: Option<String>,
    pub visible: bool,
    pub enabled: bool,
    pub current_value: Option<String>,
    pub default: Option<String>,
    pub entries: Vec<String>,
    pub entry_values: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, SimpleObject)]
pub struct MultiSelectListPreference {
    pub key: Option<String>,
    pub title: Option<String>,
    pub summary: Option<String>,
    pub visible: bool,
    pub enabled: bool,
    pub current_value: Option<Vec<String>>,
    pub default: Option<Vec<String>>,
    pub dialog_title: Option<String>,
    pub dialog_message: Option<String>,
    pub entries: Vec<String>,
    pub entry_values: Vec<String>,
}

#[must_use]
#[expect(
    clippy::too_many_lines,
    reason = "1-to-1 match over all five SourcePreference variants"
)]
pub fn preference_of(pref: &SourcePreference) -> Preference {
    match pref {
        SourcePreference::SwitchPreference {
            key,
            title,
            summary,
            visible,
            enabled,
            current_value,
            default,
        } => Preference::Switch(SwitchPreference {
            key: key.clone(),
            title: title.clone(),
            summary: summary.clone(),
            visible: *visible,
            enabled: *enabled,
            current_value: *current_value,
            default: *default,
        }),
        SourcePreference::CheckBoxPreference {
            key,
            title,
            summary,
            visible,
            enabled,
            current_value,
            default,
        } => Preference::CheckBox(CheckBoxPreference {
            key: key.clone(),
            title: title.clone(),
            summary: summary.clone(),
            visible: *visible,
            enabled: *enabled,
            current_value: *current_value,
            default: *default,
        }),
        SourcePreference::EditTextPreference {
            key,
            title,
            summary,
            visible,
            enabled,
            current_value,
            default,
            dialog_title,
            dialog_message,
            text,
        } => Preference::EditText(EditTextPreference {
            key: key.clone(),
            title: title.clone(),
            summary: summary.clone(),
            visible: *visible,
            enabled: *enabled,
            current_value: current_value.clone(),
            default: default.clone(),
            dialog_title: dialog_title.clone(),
            dialog_message: dialog_message.clone(),
            text: text.clone(),
        }),
        SourcePreference::ListPreference {
            key,
            title,
            summary,
            visible,
            enabled,
            current_value,
            default,
            entries,
            entry_values,
        } => Preference::List(ListPreference {
            key: key.clone(),
            title: title.clone(),
            summary: summary.clone(),
            visible: *visible,
            enabled: *enabled,
            current_value: current_value.clone(),
            default: default.clone(),
            entries: entries.clone(),
            entry_values: entry_values.clone(),
        }),
        SourcePreference::MultiSelectListPreference {
            key,
            title,
            summary,
            visible,
            enabled,
            current_value,
            default,
            dialog_title,
            dialog_message,
            entries,
            entry_values,
        } => Preference::MultiSelectList(MultiSelectListPreference {
            key: key.clone(),
            title: title.clone(),
            summary: summary.clone(),
            visible: *visible,
            enabled: *enabled,
            current_value: current_value.clone(),
            default: default.clone(),
            dialog_title: dialog_title.clone(),
            dialog_message: dialog_message.clone(),
            entries: entries.clone(),
            entry_values: entry_values.clone(),
        }),
    }
}
