use async_graphql::{Interface, SimpleObject, Union};

use super::api_user::settings_types::{
    PartialSettingsType, PartialUserSettingsType, SettingsType, UserSettingsType,
};
use super::cursor::Cursor;
use super::types::{
    CategoryEdge, CategoryMetaType, CategoryNodeList, CategoryType, ChapterEdge, ChapterMetaType,
    ChapterNodeList, ChapterType, ChapterUserType, DownloadEdge, DownloadNodeList, DownloadType,
    DownloadUpdate, ExtensionEdge, ExtensionNodeList, ExtensionStoreEdge, ExtensionStoreNodeList,
    ExtensionStoreType, ExtensionType, GlobalMetaNodeList, GlobalMetaType, MangaEdge,
    MangaMetaType, MangaNodeList, MangaType, MangaUserType, MetaEdge, SourceEdge, SourceMetaType,
    SourceNodeList, SourceType, TrackRecordEdge, TrackRecordNodeList, TrackRecordType, TrackerEdge,
    TrackerNodeList, TrackerType, UserEdge, UserNodeList, UserType,
};

#[derive(Clone, Debug, PartialEq, Eq, SimpleObject)]
pub struct PageInfo {
    #[doc = "When paginating forwards, the cursor to continue."]
    pub end_cursor: Option<Cursor>,
    #[doc = "When paginating forwards, are there more items?"]
    pub has_next_page: bool,
    #[doc = "When paginating backwards, are there more items?"]
    pub has_previous_page: bool,
    #[doc = "When paginating backwards, the cursor to continue."]
    pub start_cursor: Option<Cursor>,
}

#[derive(Union)]
pub enum Node {
    CategoryMetaType(CategoryMetaType),
    CategoryType(CategoryType),
    ChapterMetaType(ChapterMetaType),
    ChapterType(ChapterType),
    ChapterUserType(ChapterUserType),
    DownloadType(DownloadType),
    DownloadUpdate(DownloadUpdate),
    ExtensionStoreType(ExtensionStoreType),
    ExtensionType(ExtensionType),
    GlobalMetaType(GlobalMetaType),
    MangaMetaType(MangaMetaType),
    MangaType(MangaType),
    MangaUserType(MangaUserType),
    PartialSettingsType(PartialSettingsType),
    PartialUserSettingsType(PartialUserSettingsType),
    SettingsType(SettingsType),
    SourceMetaType(SourceMetaType),
    SourceType(SourceType),
    TrackRecordType(TrackRecordType),
    TrackerType(TrackerType),
    UserSettingsType(UserSettingsType),
    UserType(UserType),
}

#[derive(Interface)]
#[graphql(
    field(
        name = "cursor",
        ty = "&Cursor",
        desc = "A cursor for use in pagination."
    ),
    field(name = "node", ty = "Node", desc = "The [T] at the end of the edge.")
)]
pub enum Edge {
    CategoryEdge(CategoryEdge),
    ChapterEdge(ChapterEdge),
    DownloadEdge(DownloadEdge),
    ExtensionEdge(ExtensionEdge),
    ExtensionStoreEdge(ExtensionStoreEdge),
    MangaEdge(MangaEdge),
    MetaEdge(MetaEdge),
    SourceEdge(SourceEdge),
    TrackRecordEdge(TrackRecordEdge),
    TrackerEdge(TrackerEdge),
    UserEdge(UserEdge),
}

#[derive(Interface)]
#[graphql(
    field(
        name = "edges",
        ty = "Vec<Edge>",
        method = "edge_items",
        desc = "A list of edges which contains the [T] and cursor to aid in pagination."
    ),
    field(
        name = "nodes",
        ty = "Vec<Node>",
        method = "node_items",
        desc = "A list of [T] objects."
    ),
    field(
        name = "pageInfo",
        ty = "&PageInfo",
        method = "page_info",
        desc = "Information to aid in pagination."
    ),
    field(
        name = "totalCount",
        ty = "&i32",
        method = "total_count",
        desc = "The count of all nodes you could get from the connection."
    )
)]
pub enum NodeList {
    CategoryNodeList(CategoryNodeList),
    ChapterNodeList(ChapterNodeList),
    DownloadNodeList(DownloadNodeList),
    ExtensionNodeList(ExtensionNodeList),
    ExtensionStoreNodeList(ExtensionStoreNodeList),
    GlobalMetaNodeList(GlobalMetaNodeList),
    MangaNodeList(MangaNodeList),
    SourceNodeList(SourceNodeList),
    TrackRecordNodeList(TrackRecordNodeList),
    TrackerNodeList(TrackerNodeList),
    UserNodeList(UserNodeList),
}
