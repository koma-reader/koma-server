pub mod backup_mutation;
pub mod backup_query;
pub mod download_mutation;
pub mod download_query;
pub mod download_subscription;
pub mod update_mutation;
pub mod update_query;
pub mod update_subscription;

#[cfg(test)]
mod tests;

use async_graphql::{MergedObject, MergedSubscription};

use backup_mutation::BackupMutation;
use backup_query::{BackupQuery, BackupUploadQuery};
use download_mutation::DownloadMutation;
use download_query::DownloadQuery;
use download_subscription::DownloadSubscription;
use update_mutation::UpdateMutation;
use update_query::UpdateQuery;
use update_subscription::UpdateSubscription;

#[derive(Default, MergedObject)]
pub struct JobsQuery(DownloadQuery, UpdateQuery, BackupQuery);

#[derive(Default, MergedObject)]
pub struct JobsMutation(
    DownloadMutation,
    UpdateMutation,
    BackupMutation,
    BackupUploadQuery,
);

#[derive(Default, MergedSubscription)]
pub struct JobsSubscription(DownloadSubscription, UpdateSubscription);
