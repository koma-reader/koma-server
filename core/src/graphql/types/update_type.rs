use crate::graphql::loaders::loader;
use async_graphql::{ComplexObject, Context, Error, Object, Result, SimpleObject};

use crate::graphql::loaders::category_data_loader::CategoryDataLoader;
use crate::graphql::loaders::manga_data_loader::MangaDataLoader;
use crate::update::model::{
    CategoryUpdateJob, CategoryUpdateStatus, JobStatus, UpdateJob,
    UpdateStatus as CoreUpdateStatus, UpdateUpdates as CoreUpdateUpdates,
};

use super::category_type::{CategoryNodeList, CategoryType};
use super::manga_type::{MangaNodeList, MangaType};
use super::row_helpers::loader_error;

#[derive(Clone, Debug, PartialEq, Eq, SimpleObject)]
pub struct UpdateStatus {
    pub is_running: bool,
    pub skipped_categories: UpdateStatusCategoryType,
    pub updating_categories: UpdateStatusCategoryType,
    pub pending_jobs: UpdateStatusType,
    pub running_jobs: UpdateStatusType,
    pub complete_jobs: UpdateStatusType,
    pub failed_jobs: UpdateStatusType,
    pub skipped_jobs: UpdateStatusType,
}

impl From<&CoreUpdateStatus> for UpdateStatus {
    fn from(status: &CoreUpdateStatus) -> Self {
        let cat_ids = |key: CategoryUpdateStatus| {
            status
                .category_status_map
                .get(&key)
                .map_or_default(|cats| cats.iter().map(|cat| cat.id).collect())
        };
        let manga_ids = |key: JobStatus| {
            status
                .manga_status_map
                .get(&key)
                .map_or_default(|list| list.iter().map(|manga| manga.id).collect())
        };
        Self {
            is_running: status.running,
            skipped_categories: UpdateStatusCategoryType {
                category_ids: cat_ids(CategoryUpdateStatus::Skipped),
            },
            updating_categories: UpdateStatusCategoryType {
                category_ids: cat_ids(CategoryUpdateStatus::Updating),
            },
            pending_jobs: UpdateStatusType {
                manga_ids: manga_ids(JobStatus::Pending),
            },
            running_jobs: UpdateStatusType {
                manga_ids: manga_ids(JobStatus::Running),
            },
            complete_jobs: UpdateStatusType {
                manga_ids: manga_ids(JobStatus::Complete),
            },
            failed_jobs: UpdateStatusType {
                manga_ids: manga_ids(JobStatus::Failed),
            },
            skipped_jobs: UpdateStatusType {
                manga_ids: manga_ids(JobStatus::Skipped),
            },
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdateStatusType {
    pub manga_ids: Vec<i32>,
}

#[Object]
impl UpdateStatusType {
    async fn mangas(&self, ctx: &Context<'_>) -> Result<MangaNodeList> {
        let mut items = loader::<MangaDataLoader>(ctx)?
            .load_many(self.manga_ids.iter().copied())
            .await
            .map_err(loader_error)?;
        let all_unique_and_present = self.manga_ids.len() == items.len();
        let nodes = self
            .manga_ids
            .iter()
            .filter_map(|id| {
                if all_unique_and_present {
                    items.remove(id)
                } else {
                    items.get(id).cloned()
                }
            })
            .collect();
        Ok(MangaNodeList::from_nodes(nodes))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdateStatusCategoryType {
    pub category_ids: Vec<i32>,
}

#[Object]
impl UpdateStatusCategoryType {
    async fn categories(&self, ctx: &Context<'_>) -> Result<CategoryNodeList> {
        let mut items = loader::<CategoryDataLoader>(ctx)?
            .load_many(self.category_ids.iter().copied())
            .await
            .map_err(loader_error)?;
        let all_unique_and_present = self.category_ids.len() == items.len();
        let nodes = self
            .category_ids
            .iter()
            .filter_map(|id| {
                if all_unique_and_present {
                    items.remove(id)
                } else {
                    items.get(id).cloned()
                }
            })
            .collect();
        Ok(CategoryNodeList::from_nodes(nodes))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, SimpleObject)]
pub struct LibraryUpdateStatus {
    pub category_updates: Vec<CategoryUpdateType>,
    pub manga_updates: Vec<MangaUpdateType>,
    pub jobs_info: UpdaterJobsInfoType,
}

impl From<&CoreUpdateUpdates> for LibraryUpdateStatus {
    fn from(updates: &CoreUpdateUpdates) -> Self {
        Self {
            category_updates: updates
                .category_updates
                .iter()
                .map(CategoryUpdateType::from)
                .collect(),
            manga_updates: updates
                .manga_updates
                .iter()
                .map(MangaUpdateType::from)
                .collect(),
            jobs_info: UpdaterJobsInfoType {
                is_running: updates.is_running,
                total_jobs: i32::try_from(updates.total_jobs).unwrap_or(i32::MAX),
                finished_jobs: i32::try_from(updates.finished_jobs).unwrap_or(i32::MAX),
                skipped_categories_count: i32::try_from(updates.skipped_categories_count)
                    .unwrap_or(i32::MAX),
                skipped_mangas_count: i32::try_from(updates.skipped_mangas_count)
                    .unwrap_or(i32::MAX),
            },
        }
    }
}

graphql_enum! {
    pub enum MangaJobStatus {
        Pending => "PENDING",
        Running => "RUNNING",
        Complete => "COMPLETE",
        Failed => "FAILED",
        Skipped => "SKIPPED",
    }
}

impl From<JobStatus> for MangaJobStatus {
    fn from(value: JobStatus) -> Self {
        match value {
            JobStatus::Pending => Self::Pending,
            JobStatus::Running => Self::Running,
            JobStatus::Complete => Self::Complete,
            JobStatus::Failed => Self::Failed,
            JobStatus::Skipped => Self::Skipped,
        }
    }
}

graphql_enum! {
    pub enum CategoryJobStatus {
        Updating => "UPDATING",
        Skipped => "SKIPPED",
    }
}

impl From<CategoryUpdateStatus> for CategoryJobStatus {
    fn from(value: CategoryUpdateStatus) -> Self {
        match value {
            CategoryUpdateStatus::Updating => Self::Updating,
            CategoryUpdateStatus::Skipped => Self::Skipped,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, SimpleObject)]
#[graphql(complex)]
pub struct MangaUpdateType {
    #[graphql(skip)]
    pub manga_id: i32,
    pub status: MangaJobStatus,
}

impl From<&UpdateJob> for MangaUpdateType {
    fn from(job: &UpdateJob) -> Self {
        Self {
            manga_id: job.manga.id,
            status: job.status.into(),
        }
    }
}

#[ComplexObject]
impl MangaUpdateType {
    async fn manga(&self, ctx: &Context<'_>) -> Result<MangaType> {
        let loader = loader::<MangaDataLoader>(ctx)?;
        loader
            .load_one(self.manga_id)
            .await
            .map_err(loader_error)?
            .ok_or_else(|| Error::new(format!("Manga not found: {}", self.manga_id)))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, SimpleObject)]
pub struct CategoryUpdateType {
    pub category: CategoryType,
    pub status: CategoryJobStatus,
}

impl From<&CategoryUpdateJob> for CategoryUpdateType {
    fn from(job: &CategoryUpdateJob) -> Self {
        Self {
            category: CategoryType::from_category(&job.category),
            status: job.status.into(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, SimpleObject)]
pub struct UpdaterJobsInfoType {
    pub is_running: bool,
    pub total_jobs: i32,
    pub finished_jobs: i32,
    pub skipped_categories_count: i32,
    pub skipped_mangas_count: i32,
}

#[derive(Clone, Debug, PartialEq, Eq, SimpleObject)]
pub struct UpdaterUpdates {
    pub category_updates: Vec<CategoryUpdateType>,
    pub manga_updates: Vec<MangaUpdateType>,
    #[doc = "The current update status at the time of sending the initial message. Is null for all following messages"]
    pub initial: Option<LibraryUpdateStatus>,
    pub jobs_info: UpdaterJobsInfoType,
    #[graphql(deprecation = "Removed - has no effect anymore, is always false")]
    #[doc = "Indicates whether updates have been omitted based on the \"maxUpdates\" subscription variable. In case updates have been omitted, the \"updateStatus\" query should be re-fetched."]
    pub omitted_updates: bool,
}

impl From<&CoreUpdateUpdates> for UpdaterUpdates {
    fn from(updates: &CoreUpdateUpdates) -> Self {
        Self {
            category_updates: updates
                .category_updates
                .iter()
                .map(CategoryUpdateType::from)
                .collect(),
            manga_updates: updates
                .manga_updates
                .iter()
                .map(MangaUpdateType::from)
                .collect(),
            initial: updates.initial.as_deref().map(LibraryUpdateStatus::from),
            jobs_info: UpdaterJobsInfoType {
                is_running: updates.is_running,
                total_jobs: i32::try_from(updates.total_jobs).unwrap_or(i32::MAX),
                finished_jobs: i32::try_from(updates.finished_jobs).unwrap_or(i32::MAX),
                skipped_categories_count: i32::try_from(updates.skipped_categories_count)
                    .unwrap_or(i32::MAX),
                skipped_mangas_count: i32::try_from(updates.skipped_mangas_count)
                    .unwrap_or(i32::MAX),
            },
            omitted_updates: false,
        }
    }
}
