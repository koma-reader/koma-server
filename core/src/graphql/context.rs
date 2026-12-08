use crate::graphql::loaders::load_in_batches;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, RwLock};

use crate::db::{Connection, Database};
use async_graphql::dataloader::{DataLoader, Loader};
use async_graphql::{Context, Error, Request, Result};

use super::auth::UserType;
use super::loaders::LoaderDb;
use crate::db;
use crate::graphql::in_ids::bound_ids;
use crate::source::SourceRegistry;
use crate::track::Trackers;

#[derive(Clone, Debug, Default)]
pub struct UploadStore {
    files: Arc<RwLock<HashMap<String, PathBuf>>>,
}

impl UploadStore {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert(&self, key: impl Into<String>, path: PathBuf) -> Result<()> {
        let key = key.into();
        self.files
            .write()
            .map_err(|_| Error::new("Upload store lock poisoned"))?
            .insert(key, path);
        Ok(())
    }

    pub fn get(&self, key: &str) -> Result<Option<PathBuf>> {
        let guard = self
            .files
            .read()
            .map_err(|_| Error::new("Upload store lock poisoned"))?;
        Ok(guard.get(key).cloned())
    }

    pub fn remove(&self, key: &str) -> Result<Option<PathBuf>> {
        let mut guard = self
            .files
            .write()
            .map_err(|_| Error::new("Upload store lock poisoned"))?;
        Ok(guard.remove(key))
    }
}

#[derive(Clone)]
pub struct GraphQLContext {
    pub db: Arc<Database>,
    pub user: UserType,
    pub uploads: UploadStore,
    pub sources: Option<Arc<SourceRegistry>>,
    pub trackers: Option<Arc<Trackers>>,
}

impl GraphQLContext {
    #[must_use]
    pub fn new(db: Arc<Database>, user: UserType) -> Self {
        Self {
            db,
            user,
            uploads: UploadStore::new(),
            sources: None,
            trackers: None,
        }
    }

    #[must_use]
    pub fn with_uploads(db: Arc<Database>, user: UserType, uploads: UploadStore) -> Self {
        Self {
            db,
            user,
            uploads,
            sources: None,
            trackers: None,
        }
    }

    #[must_use]
    pub fn with_sources(mut self, sources: Option<Arc<SourceRegistry>>) -> Self {
        self.sources = sources;
        self
    }

    #[must_use]
    pub fn with_trackers(mut self, trackers: Option<Arc<Trackers>>) -> Self {
        self.trackers = trackers;
        self
    }
}

pub fn gql_context<'a>(context: &'a Context<'_>) -> Result<&'a GraphQLContext> {
    context
        .data_opt::<GraphQLContext>()
        .ok_or_else(|| Error::new("Missing GraphQLContext"))
}

pub fn gql_user<'a>(context: &'a Context<'_>) -> Result<&'a UserType> {
    if let Some(user) = context.data_opt::<UserType>() {
        return Ok(user);
    }
    if let Some(gql_ctx) = context.data_opt::<GraphQLContext>() {
        return Ok(&gql_ctx.user);
    }
    Err(Error::new("Missing attribute user"))
}

pub fn require_user_id(context: &Context<'_>) -> Result<i32> {
    gql_user(context)?.require_user()
}

pub async fn db_connection(context: &Context<'_>) -> Result<Connection> {
    let gql_ctx = gql_context(context)?;
    db::connect(&gql_ctx.db)
        .await
        .map_err(|err| Error::new(format!("Database connection error: {err}")))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CategoryRecord {
    pub id: i32,
    pub name: String,
    pub order: i32,
    pub is_default: bool,
    pub include_in_update: i32,
    pub include_in_download: i32,
}

pub struct CategoryByIdLoader {
    db: LoaderDb,
    user_id: i32,
}

impl CategoryByIdLoader {
    #[must_use]
    pub fn new(db: impl Into<LoaderDb>, user_id: i32) -> Self {
        Self {
            db: db.into(),
            user_id,
        }
    }
}

impl Loader<i32> for CategoryByIdLoader {
    type Value = CategoryRecord;
    type Error = Arc<String>;

    async fn load(
        &self,
        keys: &[i32],
    ) -> std::result::Result<HashMap<i32, Self::Value>, Self::Error> {
        load_in_batches!(keys, |keys| async {
            let conn = self
                .db
                .connection()
                .await
                .map_err(|err| Arc::new(err.to_string()))?;
            let (in_clause, params) = bound_ids("id", keys, [], [i64::from(self.user_id)]);
            let sql = format!(
                "SELECT id, name, sort_order, is_default, include_in_update, include_in_download FROM category WHERE {in_clause} AND user_id = ?"
            );
            let mut rows = conn
                .query(&sql, params)
                .await
                .map_err(|err| Arc::new(err.to_string()))?;
            let mut out = HashMap::with_capacity(keys.len());
            while let Some(row) = rows.next().await.map_err(|err| Arc::new(err.to_string()))? {
                let id = i32::try_from(row.get::<i64>(0).map_err(|err| Arc::new(err.to_string()))?)
                    .map_err(|err| Arc::new(err.to_string()))?;
                let name = row
                    .get::<String>(1)
                    .map_err(|err| Arc::new(err.to_string()))?;
                let order =
                    i32::try_from(row.get::<i64>(2).map_err(|err| Arc::new(err.to_string()))?)
                        .map_err(|err| Arc::new(err.to_string()))?;
                let is_default = row.get::<i64>(3).map_err(|err| Arc::new(err.to_string()))? != 0;
                let include_in_update =
                    i32::try_from(row.get::<i64>(4).map_err(|err| Arc::new(err.to_string()))?)
                        .map_err(|err| Arc::new(err.to_string()))?;
                let include_in_download =
                    i32::try_from(row.get::<i64>(5).map_err(|err| Arc::new(err.to_string()))?)
                        .map_err(|err| Arc::new(err.to_string()))?;
                out.insert(
                    id,
                    CategoryRecord {
                        id,
                        name,
                        order,
                        is_default,
                        include_in_update,
                        include_in_download,
                    },
                );
            }
            Ok(out)
        })
    }
}

#[must_use]
pub fn build_category_loader(db: Arc<Database>, user_id: i32) -> DataLoader<CategoryByIdLoader> {
    DataLoader::new(CategoryByIdLoader::new(db, user_id), tokio::spawn)
}

#[must_use]
pub fn attach_request_data(request: Request, gql_ctx: GraphQLContext) -> Request {
    let request = request.data(gql_ctx.user.clone());
    let request = super::loaders::attach_all_loaders(
        request,
        &gql_ctx.db,
        &gql_ctx.user,
        gql_ctx.sources.clone(),
        gql_ctx.trackers.clone(),
    );
    request.data(gql_ctx)
}
