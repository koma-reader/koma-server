use crate::opds::builder::tr_bundle;
use crate::opds::constants::{
    LINK_REL_FACET, LINK_REL_FIRST, LINK_REL_LAST, LINK_REL_NEXT, LINK_REL_PREV, LINK_REL_SEARCH,
    LINK_REL_SELF, LINK_REL_START, TYPE_ATOM_XML_FEED_ACQUISITION, TYPE_ATOM_XML_FEED_NAVIGATION,
    TYPE_OPENSEARCH_DESCRIPTION,
};
use crate::opds::date::format_current_instant_for_opds;
use crate::opds::dto::OpdsFacet;
use crate::opds::error::OpdsResult;
use crate::opds::i18n::Bundle;
use crate::opds::model::{
    OpdsAuthorXml, OpdsEntryXml, OpdsFeedXml, OpdsLinkXml, OpdsSearchQueryXml,
};

#[must_use]
pub fn link(rel: &str, href: String, type_: &str, title: String) -> OpdsLinkXml {
    OpdsLinkXml {
        rel: rel.to_owned(),
        href,
        type_: Some(type_.to_owned()),
        title: Some(title),
        ..OpdsLinkXml::default()
    }
}

#[must_use]
pub fn untitled_link(rel: &str, href: String, type_: &str) -> OpdsLinkXml {
    OpdsLinkXml {
        rel: rel.to_owned(),
        href,
        type_: Some(type_.to_owned()),
        ..OpdsLinkXml::default()
    }
}

pub struct FeedSpec<'a> {
    pub base_url: &'a str,
    pub lang_tag: &'a str,
    pub bundle: &'a Bundle,
    pub id_path: String,
    pub title: String,
    pub feed_type: &'static str,
    pub page_num: Option<i64>,
    pub explicit_query_params: Option<String>,
    pub current_sort: Option<String>,
    pub current_filter: Option<String>,
    pub is_search_feed: bool,
}

pub struct FeedBuilder<'a> {
    spec: FeedSpec<'a>,
    pub total_results: i64,
    pub is_last_page_known: bool,
    pub search_terms: Option<String>,
    pub icon: Option<String>,
    pub links: Vec<OpdsLinkXml>,
    pub facets: Vec<OpdsFacet>,
    pub entries: Vec<OpdsEntryXml>,
}

impl<'a> FeedBuilder<'a> {
    #[must_use]
    pub fn new(spec: FeedSpec<'a>) -> Self {
        Self {
            spec,
            total_results: 0,
            is_last_page_known: true,
            search_terms: None,
            icon: None,
            links: Vec::new(),
            facets: Vec::new(),
            entries: Vec::new(),
        }
    }

    fn url(&self, page: Option<i64>) -> String {
        let mut parts: Vec<String> = Vec::new();
        if let Some(explicit) = self
            .spec
            .explicit_query_params
            .as_deref()
            .filter(|value| !value.trim().is_empty())
        {
            parts.push(explicit.to_owned());
        }
        if let Some(page) = page {
            parts.push(format!("pageNumber={page}"));
        }
        if let Some(sort) = &self.spec.current_sort {
            parts.push(format!("sort={sort}"));
        }
        if let Some(filter) = &self.spec.current_filter {
            parts.push(format!("filter={filter}"));
        }
        parts.push(format!("lang={}", self.spec.lang_tag));
        format!(
            "{}/{}?{}",
            self.spec.base_url,
            self.spec.id_path,
            parts.join("&")
        )
    }

    fn urn(&self) -> String {
        let mut parts = vec![self.spec.lang_tag.to_owned()];
        if let Some(page) = self.spec.page_num {
            parts.push(format!("page{page}"));
        }
        if let Some(query) = &self.spec.explicit_query_params {
            parts.push(query.replace('&', ":").replace('=', "_"));
        }
        if let Some(sort) = &self.spec.current_sort {
            parts.push(format!("sort_{sort}"));
        }
        if let Some(filter) = &self.spec.current_filter {
            parts.push(format!("filter_{filter}"));
        }
        format!(
            "urn:suwayomi:feed:{}:{}",
            self.spec.id_path.replace('/', ":"),
            parts.join(":")
        )
    }

    fn pagination_links(&self, page_num: i64, items_per_page: i64) -> OpdsResult<Vec<OpdsLinkXml>> {
        let total_pages = if items_per_page > 0 {
            (self.total_results + items_per_page - 1) / items_per_page
        } else {
            0
        };
        if total_pages <= 1 {
            return Ok(Vec::new());
        }
        let bundle = self.spec.bundle;
        let feed_type = self.spec.feed_type;
        let current = page_num.max(1);
        let mut links = vec![link(
            LINK_REL_FIRST,
            self.url(Some(1)),
            feed_type,
            tr_bundle(bundle, "opds_linktitle_first_page")?,
        )];
        if current > 1 {
            links.push(link(
                LINK_REL_PREV,
                self.url(Some(current - 1)),
                feed_type,
                tr_bundle(bundle, "opds_linktitle_previous_page")?,
            ));
        }
        if current < total_pages {
            links.push(link(
                LINK_REL_NEXT,
                self.url(Some(current + 1)),
                feed_type,
                tr_bundle(bundle, "opds_linktitle_next_page")?,
            ));
        }
        if self.is_last_page_known {
            links.push(link(
                LINK_REL_LAST,
                self.url(Some(total_pages)),
                feed_type,
                tr_bundle(bundle, "opds_linktitle_last_page")?,
            ));
        }
        Ok(links)
    }

    pub fn build(mut self, items_per_page: i64) -> OpdsResult<OpdsFeedXml> {
        let bundle = self.spec.bundle;
        let lang_tag = self.spec.lang_tag;
        let show_open_search =
            self.spec.is_search_feed && self.spec.page_num.is_some() && self.total_results > 0;
        let id = self.urn();
        let self_url = self.url(self.spec.page_num);
        let pagination = match self.spec.page_num {
            Some(page_num) => self.pagination_links(page_num, items_per_page)?,
            None => Vec::new(),
        };

        let mut links = self.links;
        links.reserve(self.facets.len() + 3 + pagination.len());
        links.extend(self.facets.into_iter().map(|facet| {
            OpdsLinkXml {
                rel: LINK_REL_FACET.to_owned(),
                href: facet.href,
                type_: Some(TYPE_ATOM_XML_FEED_ACQUISITION.to_owned()),
                title: Some(facet.title),
                facet_group: Some(facet.group),
                active_facet: facet.is_active.then_some(true),
                thr_count: facet
                    .count
                    .map(|count| i32::try_from(count).unwrap_or(i32::MAX)),
                ..OpdsLinkXml::default()
            }
        }));
        links.push(link(
            LINK_REL_SELF,
            self_url,
            self.spec.feed_type,
            tr_bundle(bundle, "opds_linktitle_self_feed")?,
        ));
        links.push(link(
            LINK_REL_START,
            format!("{}?lang={lang_tag}", self.spec.base_url),
            TYPE_ATOM_XML_FEED_NAVIGATION,
            tr_bundle(bundle, "opds_linktitle_catalog_root")?,
        ));
        links.push(link(
            LINK_REL_SEARCH,
            format!("{}/search?lang={lang_tag}", self.spec.base_url),
            TYPE_OPENSEARCH_DESCRIPTION,
            tr_bundle(bundle, "opds_linktitle_search_catalog")?,
        ));
        links.extend(pagination);

        let start_index = match self.spec.page_num {
            Some(page) if show_open_search => {
                Some(i32::try_from((page - 1) * items_per_page + 1).unwrap_or(i32::MAX))
            }
            _ => None,
        };
        Ok(OpdsFeedXml {
            id,
            title: self.spec.title,
            updated: format_current_instant_for_opds(),
            icon: self.icon,
            author: Some(OpdsAuthorXml {
                name: String::from("Koma"),
                uri: Some(String::from("https://github.com/koma-reader/koma-server")),
                email: None,
            }),
            links,
            entries: self.entries,
            query: self
                .spec
                .is_search_feed
                .then(|| OpdsSearchQueryXml::new("request", self.search_terms.take())),
            total_results: show_open_search.then_some(self.total_results),
            items_per_page: show_open_search
                .then(|| i32::try_from(items_per_page).unwrap_or(i32::MAX)),
            start_index,
            ..OpdsFeedXml::default()
        })
    }
}
