pub mod info_mutation;
pub mod info_query;
pub mod info_subscription;
pub mod info_webui;
pub mod settings_mutation;
pub mod settings_query;
pub mod settings_types;
pub mod user_mutation;
pub mod user_query;
pub mod user_settings_mutation;
pub mod user_settings_query;
pub mod webview_mutation;

use async_graphql::{MergedObject, MergedSubscription};

#[derive(MergedObject, Default)]
pub struct UserQuery(
    pub user_query::UserQueryRoot,
    pub user_settings_query::UserSettingsQueryRoot,
    pub settings_query::SettingsQueryRoot,
    pub info_query::InfoQueryRoot,
);

#[derive(MergedObject, Default)]
pub struct UserMutation(
    pub user_mutation::UserMutationRoot,
    pub user_settings_mutation::UserSettingsMutationRoot,
    pub settings_mutation::SettingsMutationRoot,
    pub info_mutation::InfoMutationRoot,
    pub webview_mutation::WebviewMutationRoot,
);

#[derive(MergedSubscription, Default)]
pub struct UserSubscription(pub info_subscription::InfoSubscriptionRoot);

#[cfg(test)]
mod info_tests;
#[cfg(test)]
mod test_support;
#[cfg(test)]
mod user_tests;
