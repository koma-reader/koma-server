use crate::opds::constants::{
    NS_ATOM, NS_DUBLIN_CORE, NS_OPDS, NS_OPENSEARCH, NS_PSE, NS_THREAD, NS_XML_SCHEMA,
    NS_XML_SCHEMA_INSTANCE,
};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OpdsAuthorXml {
    pub name: String,
    pub uri: Option<String>,
    pub email: Option<String>,
}

impl OpdsAuthorXml {
    #[must_use]
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            ..Self::default()
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OpdsCategoryXml {
    pub scheme: Option<String>,
    pub term: String,
    pub label: String,
}

impl OpdsCategoryXml {
    #[must_use]
    pub fn new(term: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            scheme: None,
            term: term.into(),
            label: label.into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpdsContentXml {
    pub type_: String,
    pub value: String,
}

impl Default for OpdsContentXml {
    fn default() -> Self {
        Self {
            type_: String::from("text"),
            value: String::new(),
        }
    }
}

impl OpdsContentXml {
    #[must_use]
    pub fn with_value(mut self, value: impl Into<String>) -> Self {
        self.value = value.into();
        self
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpdsSummaryXml {
    pub type_: String,
    pub value: String,
}

impl Default for OpdsSummaryXml {
    fn default() -> Self {
        Self {
            type_: String::from("text"),
            value: String::new(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OpdsIndirectAcquisitionXml {
    pub type_: String,
    pub children: Option<Vec<Self>>,
}

impl OpdsIndirectAcquisitionXml {
    #[must_use]
    pub fn new(type_: impl Into<String>) -> Self {
        Self {
            type_: type_.into(),
            children: None,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OpdsLinkXml {
    pub rel: String,
    pub href: String,
    pub type_: Option<String>,
    pub title: Option<String>,
    pub facet_group: Option<String>,
    pub active_facet: Option<bool>,
    pub thr_count: Option<i32>,
    pub length: Option<i64>,
    pub pse_count: Option<i32>,
    pub pse_last_read: Option<i32>,
    pub pse_last_read_date: Option<String>,
    pub indirect_acquisition: Option<Vec<OpdsIndirectAcquisitionXml>>,
}

impl OpdsLinkXml {
    #[must_use]
    pub fn new(rel: impl Into<String>, href: impl Into<String>) -> Self {
        Self {
            rel: rel.into(),
            href: href.into(),
            ..Self::default()
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OpdsSearchQueryXml {
    pub role: String,
    pub search_terms: Option<String>,
}

impl OpdsSearchQueryXml {
    #[must_use]
    pub fn new(role: impl Into<String>, search_terms: Option<String>) -> Self {
        Self {
            role: role.into(),
            search_terms,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OpdsEntryXml {
    pub id: String,
    pub title: String,
    pub updated: String,
    pub summary: Option<OpdsSummaryXml>,
    pub content: Option<OpdsContentXml>,
    pub link: Vec<OpdsLinkXml>,
    pub authors: Option<Vec<OpdsAuthorXml>>,
    pub contributors: Option<Vec<OpdsAuthorXml>>,
    pub categories: Option<Vec<OpdsCategoryXml>>,
    pub extent: Option<String>,
    pub format: Option<String>,
    pub language: Option<String>,
    pub publisher: Option<String>,
    pub issued: Option<String>,
    pub identifier: Option<String>,
}

impl OpdsEntryXml {
    #[must_use]
    pub fn new(
        id: impl Into<String>,
        title: impl Into<String>,
        updated: impl Into<String>,
        link: Vec<OpdsLinkXml>,
    ) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            updated: updated.into(),
            link,
            ..Self::default()
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpdsFeedXml {
    pub xmlns: String,
    pub xmlns_xsd: String,
    pub xmlns_xsi: String,
    pub xmlns_opds: String,
    pub xmlns_dublin_core: String,
    pub xmlns_pse: String,
    pub xmlns_open_search: String,
    pub xmlns_thread: String,
    pub id: String,
    pub title: String,
    pub icon: Option<String>,
    pub updated: String,
    pub author: Option<OpdsAuthorXml>,
    pub links: Vec<OpdsLinkXml>,
    pub query: Option<OpdsSearchQueryXml>,
    pub total_results: Option<i64>,
    pub items_per_page: Option<i32>,
    pub start_index: Option<i32>,
    pub entries: Vec<OpdsEntryXml>,
}

impl Default for OpdsFeedXml {
    fn default() -> Self {
        Self {
            xmlns: String::from(NS_ATOM),
            xmlns_xsd: String::from(NS_XML_SCHEMA),
            xmlns_xsi: String::from(NS_XML_SCHEMA_INSTANCE),
            xmlns_opds: String::from(NS_OPDS),
            xmlns_dublin_core: String::from(NS_DUBLIN_CORE),
            xmlns_pse: String::from(NS_PSE),
            xmlns_open_search: String::from(NS_OPENSEARCH),
            xmlns_thread: String::from(NS_THREAD),
            id: String::new(),
            title: String::new(),
            icon: None,
            updated: String::new(),
            author: None,
            links: Vec::new(),
            query: None,
            total_results: None,
            items_per_page: None,
            start_index: None,
            entries: Vec::new(),
        }
    }
}

impl OpdsFeedXml {
    #[must_use]
    pub fn new(
        id: impl Into<String>,
        title: impl Into<String>,
        updated: impl Into<String>,
        links: Vec<OpdsLinkXml>,
        entries: Vec<OpdsEntryXml>,
    ) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            updated: updated.into(),
            links,
            entries,
            ..Self::default()
        }
    }
}
