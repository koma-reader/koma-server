use async_graphql::{MergedObject, MergedSubscription, Schema, SchemaBuilder};

use super::api_category::{CategoryMutation, CategoryQuery};
use super::api_jobs::{JobsMutation, JobsQuery, JobsSubscription};
use super::api_manga::{ChapterMutation, ChapterQuery, MangaMutation, MangaQuery};
use super::api_source::{SourceMutation, SourceQuery};
use super::api_track::{TrackMutation, TrackQuery, TrackSubscription};
use super::api_user::settings_types::{
    Settings, SettingsDownloadConversion, SettingsDownloadConversionHeader, UserSettings,
};
use super::api_user::{UserMutation, UserQuery, UserSubscription};
use super::auth::{UserPermission, UserRole};
use super::cursor::Cursor;
use super::duration::Duration;
use super::filter::ContentWarning;
use super::long_as_string::LongString;
use super::node_list::{Edge, Node, NodeList, PageInfo};
use super::order_by::SortOrder;
use super::types::MetaType;
use super::upload::Upload;

#[derive(MergedObject, Default)]
pub struct Query(
    pub MangaQuery,
    pub ChapterQuery,
    pub CategoryQuery,
    pub SourceQuery,
    pub JobsQuery,
    pub TrackQuery,
    pub UserQuery,
);

#[derive(MergedObject, Default)]
pub struct Mutation(
    pub MangaMutation,
    pub ChapterMutation,
    pub CategoryMutation,
    pub SourceMutation,
    pub JobsMutation,
    pub TrackMutation,
    pub UserMutation,
);

#[derive(MergedSubscription, Default)]
pub struct Subscription(
    pub JobsSubscription,
    pub TrackSubscription,
    pub UserSubscription,
);

pub type AppSchema = Schema<Query, Mutation, Subscription>;

#[must_use]
pub fn schema_builder() -> SchemaBuilder<Query, Mutation, Subscription> {
    Schema::build(
        Query::default(),
        Mutation::default(),
        Subscription::default(),
    )
    .limit_depth(20)
    .register_output_type::<Cursor>()
    .register_output_type::<LongString>()
    .register_output_type::<Duration>()
    .register_input_type::<Upload>()
    .register_output_type::<PageInfo>()
    .register_input_type::<SortOrder>()
    .register_input_type::<UserPermission>()
    .register_input_type::<UserRole>()
    .register_input_type::<ContentWarning>()
    .register_output_type::<Node>()
    .register_output_type::<Edge>()
    .register_output_type::<NodeList>()
    .register_output_type::<MetaType>()
    .register_output_type::<Settings>()
    .register_output_type::<UserSettings>()
    .register_output_type::<SettingsDownloadConversion>()
    .register_output_type::<SettingsDownloadConversionHeader>()
    .directive(super::kotlin_directives::DEFER)
    .directive(super::kotlin_directives::DISABLE_ERROR_PROPAGATION)
    .directive(super::kotlin_directives::DEPRECATED)
}

#[must_use]
pub fn build_schema() -> AppSchema {
    schema_builder().finish()
}
