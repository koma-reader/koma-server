pub mod koreader_runtime;
pub mod koreader_sync_mutation;
pub mod koreader_sync_query;
pub mod sync_mutation;
pub mod sync_query;
pub mod sync_service;
pub mod sync_subscription;
pub mod track_mutation;
pub mod track_ops;
pub mod track_query;

#[cfg(test)]
mod tests;

use async_graphql::{MergedObject, MergedSubscription};

pub use koreader_runtime::{DynTransport, KoreaderSyncRuntime, ReqwestDynTransport};
pub use sync_service::SyncService;

#[derive(MergedObject, Default)]
pub struct TrackQuery(
    pub track_query::TrackQueryRoot,
    pub sync_query::SyncQueryRoot,
    pub koreader_sync_query::KoreaderSyncQueryRoot,
);

#[derive(MergedObject, Default)]
pub struct TrackMutation(
    pub track_mutation::TrackMutationRoot,
    pub sync_mutation::SyncMutationRoot,
    pub koreader_sync_mutation::KoreaderSyncMutationRoot,
);

#[derive(MergedSubscription, Default)]
pub struct TrackSubscription(pub sync_subscription::SyncSubscriptionRoot);
