use async_graphql::futures_util::stream::{self, Stream};
use async_graphql::{
    MergedObject, MergedSubscription, Object, Schema, SchemaBuilder, Subscription,
};

use super::auth::{UserPermission, UserRole};
use super::cursor::Cursor;
use super::directives::{RequireAuth, RequirePermissionsDirective};
use super::duration::Duration;
use super::filter::ContentWarning;
use super::long_as_string::LongString;
use super::node_list::PageInfo;
use super::order_by::SortOrder;
use super::upload::Upload;

#[derive(Default)]
pub struct PlaceholderQuery;

#[Object]
impl PlaceholderQuery {
    #[graphql(
        visible = false,
        directive = RequireAuth::apply(),
        directive = RequirePermissionsDirective::apply(&[])
    )]
    async fn _placeholder(&self) -> bool {
        false
    }
}

#[derive(Default)]
pub struct PlaceholderMutation;

#[Object]
impl PlaceholderMutation {
    #[graphql(visible = false)]
    async fn _placeholder(&self) -> bool {
        false
    }
}

#[derive(Default)]
pub struct PlaceholderSubscription;

#[Subscription]
impl PlaceholderSubscription {
    #[graphql(visible = false)]
    async fn _placeholder(&self) -> impl Stream<Item = bool> {
        stream::empty()
    }
}

#[derive(MergedObject, Default)]
pub struct Query(pub PlaceholderQuery);

#[derive(MergedObject, Default)]
pub struct Mutation(pub PlaceholderMutation);

#[derive(MergedSubscription, Default)]
pub struct Subscription(pub PlaceholderSubscription);

pub type AppSchema = Schema<Query, Mutation, Subscription>;

#[must_use]
pub fn schema_builder() -> SchemaBuilder<Query, Mutation, Subscription> {
    Schema::build(
        Query::default(),
        Mutation::default(),
        Subscription::default(),
    )
    .register_output_type::<Cursor>()
    .register_output_type::<LongString>()
    .register_output_type::<Duration>()
    .register_input_type::<Upload>()
    .register_output_type::<PageInfo>()
    .register_input_type::<SortOrder>()
    .register_input_type::<UserPermission>()
    .register_input_type::<UserRole>()
    .register_input_type::<ContentWarning>()
}

#[must_use]
pub fn build_schema() -> AppSchema {
    schema_builder().finish()
}
