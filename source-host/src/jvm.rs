use super::client::HostClient;
use super::error::SourceError;
use super::types::{
    Fetched, Filter, FilterChange, MangasPage, Page, PrefValue, Preference, SChapter, SManga,
    SourceInfo,
};

#[derive(Debug, Clone)]
pub struct JvmSource {
    client: HostClient,
    info: SourceInfo,
}

impl JvmSource {
    #[must_use]
    pub fn new(client: HostClient, info: SourceInfo) -> Self {
        Self { client, info }
    }

    pub async fn load(
        client: HostClient,
        jar_path: String,
        class_name: String,
    ) -> Result<Vec<Self>, SourceError> {
        let infos = client.load_extension(jar_path, class_name).await?;
        Ok(infos
            .into_iter()
            .map(|info| Self::new(client.clone(), info))
            .collect())
    }

    #[must_use]
    pub fn client(&self) -> &HostClient {
        &self.client
    }
}

impl JvmSource {
    #[must_use]
    pub fn info(&self) -> &SourceInfo {
        &self.info
    }

    pub async fn popular(&self, page: i32) -> Result<MangasPage, SourceError> {
        self.client.popular(self.info.id, page).await
    }

    pub async fn latest(&self, page: i32) -> Result<MangasPage, SourceError> {
        self.client.latest(self.info.id, page).await
    }

    pub async fn search(
        &self,
        page: i32,
        query: &str,
        filters: &[FilterChange],
    ) -> Result<MangasPage, SourceError> {
        self.client.search(self.info.id, page, query, filters).await
    }

    pub async fn filters(&self) -> Result<Vec<Filter>, SourceError> {
        self.client.filters(self.info.id).await
    }

    pub async fn manga_update(
        &self,
        manga: SManga,
        chapters: Vec<SChapter>,
        details: bool,
        chapters_requested: bool,
    ) -> Result<super::types::MangaUpdate, SourceError> {
        self.client
            .manga_update(self.info.id, &manga, &chapters, details, chapters_requested)
            .await
    }

    pub async fn prepare_chapters(
        &self,
        manga: &SManga,
        chapters: Vec<SChapter>,
    ) -> Result<Vec<SChapter>, SourceError> {
        self.client
            .prepare_chapters(self.info.id, manga, &chapters)
            .await
    }

    pub async fn urls(
        &self,
        manga: Option<&SManga>,
        chapters: &[SChapter],
    ) -> Result<(Option<String>, Vec<Option<String>>), SourceError> {
        let urls = self.client.urls(self.info.id, manga, chapters).await?;
        Ok((urls.manga_url, urls.chapter_urls))
    }

    pub async fn page_list(&self, chapter: &SChapter) -> Result<Vec<Page>, SourceError> {
        self.client.page_list(self.info.id, chapter).await
    }

    pub async fn image_url(&self, page: &Page) -> Result<String, SourceError> {
        self.client.image_url(self.info.id, page).await
    }

    pub async fn fetch_image(
        &self,
        page: &Page,
        progress: Option<super::ProgressTx>,
    ) -> Result<Fetched, SourceError> {
        self.client.fetch_image(self.info.id, page, progress).await
    }

    pub async fn fetch_thumbnail(&self, url: &str) -> Result<Fetched, SourceError> {
        self.client.fetch_thumbnail(self.info.id, url).await
    }

    pub fn fetch_music(&self, _page: &Page) -> std::future::Ready<Result<Fetched, SourceError>> {
        std::future::ready(Err(SourceError::Unsupported))
    }

    pub fn is_resolvable(&self, _url: &str) -> std::future::Ready<Result<bool, SourceError>> {
        std::future::ready(Ok(false))
    }

    pub fn resolve(
        &self,
        _url: &str,
    ) -> std::future::Ready<Result<super::types::ResolvedResource, SourceError>> {
        std::future::ready(Err(SourceError::Unsupported))
    }

    pub async fn preferences(&self) -> Result<Vec<Preference>, SourceError> {
        self.client.preferences(self.info.id).await
    }

    pub async fn set_preference(
        &self,
        position: usize,
        value: PrefValue,
    ) -> Result<Vec<Preference>, SourceError> {
        self.client
            .set_preference(self.info.id, position, value)
            .await
    }
}
