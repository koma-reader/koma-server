use std::{future::Future, pin::Pin, sync::Arc};

use turso::{IntoParams, Result};

use super::read_pool::{ReadPool, Rows};
use super::writer::{DbWriter, Session};

#[derive(Clone)]
pub struct DbPool {
    readers: Arc<ReadPool>,
    writer: DbWriter,
}

impl DbPool {
    pub(super) async fn new(db: turso::Database, writer: turso::Connection) -> Result<Self> {
        let readers = ReadPool::new(&db).await?;
        Ok(Self {
            readers,
            writer: DbWriter::start(db, writer),
        })
    }

    #[must_use]
    pub fn connection(&self) -> Connection {
        Connection {
            route: Route::Pool(self.clone()),
        }
    }

    pub async fn shutdown(&self) {
        self.writer.shutdown().await;
    }
}

enum Route {
    Pool(DbPool),
    Writer(Session),
}

pub struct Connection {
    route: Route,
}

impl Connection {
    pub(super) async fn scope(&self) -> Result<(Self, Session, bool)> {
        let (session, nested) = match &self.route {
            Route::Pool(pool) => (pool.writer.session("BEGIN IMMEDIATE").await?, false),
            Route::Writer(session) => (session.clone(), true),
        };
        let conn = Self {
            route: Route::Writer(session.clone()),
        };
        Ok((conn, session, nested))
    }

    pub(super) async fn write_raw<T, F>(&self, sql: &str, operation: F) -> Result<T>
    where
        T: Send + 'static,
        F: for<'a> FnOnce(
                &'a turso::Connection,
            ) -> Pin<Box<dyn Future<Output = Result<T>> + Send + 'a>>
            + Send
            + 'static,
    {
        match &self.route {
            Route::Pool(pool) => pool.writer.call(sql, operation).await,
            Route::Writer(session) => session.call(operation).await,
        }
    }

    pub async fn execute(&self, sql: impl AsRef<str>, params: impl IntoParams) -> Result<u64> {
        let label = sql.as_ref();
        let owned = label.to_owned();
        let params = params.into_params()?;
        self.write_raw(label, move |conn| {
            Box::pin(async move { conn.prepare_cached(owned).await?.execute(params).await })
        })
        .await
    }

    pub(crate) async fn execute_insert(
        &self,
        sql: impl AsRef<str>,
        params: impl IntoParams,
    ) -> Result<i64> {
        let label = sql.as_ref();
        let owned = label.to_owned();
        let params = params.into_params()?;
        self.write_raw(label, move |conn| {
            Box::pin(async move {
                conn.prepare_cached(owned).await?.execute(params).await?;
                Ok(conn.last_insert_rowid())
            })
        })
        .await
    }

    #[cfg(test)]
    pub(crate) async fn execute_batch(&self, sql: impl AsRef<str>) -> Result<()> {
        let label = sql.as_ref();
        let owned = label.to_owned();
        self.write_raw(label, move |conn| {
            Box::pin(async move { conn.execute_batch(owned).await })
        })
        .await
    }

    pub async fn query(&self, sql: impl AsRef<str>, params: impl IntoParams) -> Result<Rows> {
        let params = params.into_params()?;
        match &self.route {
            Route::Pool(pool) => {
                let reader = pool.readers.checkout().await?;
                let rows = reader
                    .connection()?
                    .prepare_cached(sql)
                    .await?
                    .query(params)
                    .await?;
                Ok(Rows::read(rows, reader))
            }
            Route::Writer(_) => self.write_query(sql, params).await,
        }
    }

    pub(crate) async fn write_query(
        &self,
        sql: impl AsRef<str>,
        params: impl IntoParams,
    ) -> Result<Rows> {
        let label = sql.as_ref();
        let owned = label.to_owned();
        let params = params.into_params()?;
        self.write_raw(label, move |conn| {
            Box::pin(async move {
                let mut rows = conn.prepare_cached(owned).await?.query(params).await?;
                let mut buffered = Vec::new();
                loop {
                    let next = rows.next().await?;
                    let Some(row) = next else {
                        break;
                    };
                    buffered.push(row);
                }
                Ok(Rows::buffered(buffered))
            })
        })
        .await
    }
}
