use std::fmt;

use crate::opds::constants::{NS_ATOM, NS_DUBLIN_CORE, NS_OPDS, NS_OPENSEARCH, NS_PSE, NS_THREAD};
use crate::opds::model::{OpdsAuthorXml, OpdsCategoryXml, OpdsEntryXml, OpdsFeedXml, OpdsLinkXml};

const OPDS: (&str, &str) = ("opds", NS_OPDS);
const DC: (&str, &str) = ("dc", NS_DUBLIN_CORE);
const PSE: (&str, &str) = ("pse", NS_PSE);
const OPENSEARCH: (&str, &str) = ("opensearch", NS_OPENSEARCH);
const THREAD: (&str, &str) = ("thr", NS_THREAD);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct XmlError {
    message: String,
}

impl XmlError {
    fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }

    #[must_use]
    pub fn message(&self) -> &str {
        &self.message
    }
}

impl fmt::Display for XmlError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for XmlError {}

struct Attribute {
    prefix: Option<(&'static str, &'static str)>,
    name: &'static str,
    value: String,
}

struct Element {
    prefix: Option<(&'static str, &'static str)>,
    name: &'static str,
    attrs: Vec<Attribute>,
    children: Vec<Element>,
    text: Option<String>,
}

fn attr(name: &'static str, value: impl Into<String>) -> Attribute {
    Attribute {
        prefix: None,
        name,
        value: value.into(),
    }
}

fn ns_attr(
    name: &'static str,
    value: impl Into<String>,
    (prefix, uri): (&'static str, &'static str),
) -> Attribute {
    Attribute {
        prefix: Some((prefix, uri)),
        name,
        value: value.into(),
    }
}

fn element(
    name: &'static str,
    attrs: Vec<Attribute>,
    children: Vec<Element>,
    text: Option<String>,
) -> Element {
    Element {
        prefix: None,
        name,
        attrs,
        children,
        text,
    }
}

fn prefixed_element(
    (prefix, uri): (&'static str, &'static str),
    name: &'static str,
    attrs: Vec<Attribute>,
    children: Vec<Element>,
    text: Option<String>,
) -> Element {
    Element {
        prefix: Some((prefix, uri)),
        name,
        attrs,
        children,
        text,
    }
}

fn text_element(name: &'static str, value: &str) -> Element {
    element(name, Vec::new(), Vec::new(), Some(value.to_owned()))
}

fn author_element(author: &OpdsAuthorXml) -> Element {
    let mut children = vec![text_element("name", &author.name)];
    if let Some(uri) = &author.uri {
        children.push(text_element("uri", uri));
    }
    if let Some(email) = &author.email {
        children.push(text_element("email", email));
    }
    element("author", Vec::new(), children, None)
}

fn link_element(link: &OpdsLinkXml) -> Element {
    let mut attrs = vec![
        attr("rel", link.rel.clone()),
        attr("href", link.href.clone()),
    ];
    if let Some(value) = &link.type_ {
        attrs.push(attr("type", value.clone()));
    }
    if let Some(value) = &link.title {
        attrs.push(attr("title", value.clone()));
    }
    if let Some(value) = &link.facet_group {
        attrs.push(ns_attr("facetGroup", value.clone(), OPDS));
    }
    if let Some(value) = link.active_facet {
        attrs.push(ns_attr("activeFacet", value.to_string(), OPDS));
    }
    if let Some(value) = link.thr_count {
        attrs.push(ns_attr("count", value.to_string(), THREAD));
    }
    if let Some(value) = link.length {
        attrs.push(attr("length", value.to_string()));
    }
    if let Some(value) = link.pse_count {
        attrs.push(ns_attr("count", value.to_string(), PSE));
    }
    if let Some(value) = link.pse_last_read {
        attrs.push(ns_attr("lastRead", value.to_string(), PSE));
    }
    if let Some(value) = &link.pse_last_read_date {
        attrs.push(ns_attr("lastReadDate", value.clone(), PSE));
    }
    let children = link
        .indirect_acquisition
        .iter()
        .flatten()
        .map(indirect_acquisition_element)
        .collect();
    element("link", attrs, children, None)
}

fn indirect_acquisition_element(value: &crate::opds::model::OpdsIndirectAcquisitionXml) -> Element {
    let children = value
        .children
        .iter()
        .flatten()
        .map(indirect_acquisition_element)
        .collect();
    prefixed_element(
        OPDS,
        "indirectAcquisition",
        vec![attr("type", value.type_.clone())],
        children,
        None,
    )
}

fn category_element(category: &OpdsCategoryXml) -> Element {
    let mut attrs = Vec::new();
    if let Some(scheme) = &category.scheme {
        attrs.push(attr("scheme", scheme.clone()));
    }
    attrs.push(attr("term", category.term.clone()));
    attrs.push(attr("label", category.label.clone()));
    element("category", attrs, Vec::new(), None)
}

fn entry_element(entry: &OpdsEntryXml) -> Element {
    let mut children = vec![
        text_element("id", &entry.id),
        text_element("title", &entry.title),
        text_element("updated", &entry.updated),
    ];
    if let Some(summary) = &entry.summary {
        children.push(element(
            "summary",
            vec![attr("type", summary.type_.clone())],
            Vec::new(),
            Some(summary.value.clone()),
        ));
    }
    if let Some(content) = &entry.content {
        children.push(element(
            "content",
            vec![attr("type", content.type_.clone())],
            Vec::new(),
            Some(content.value.clone()),
        ));
    }
    children.extend(entry.link.iter().map(link_element));
    if let Some(authors) = &entry.authors {
        children.extend(authors.iter().map(author_element));
    }
    if let Some(contributors) = &entry.contributors {
        children.extend(contributors.iter().map(|a| {
            let mut el = author_element(a);
            el.name = "contributor";
            el
        }));
    }
    if let Some(categories) = &entry.categories {
        children.extend(categories.iter().map(category_element));
    }
    let dc_fields = [
        ("extent", &entry.extent),
        ("format", &entry.format),
        ("language", &entry.language),
        ("publisher", &entry.publisher),
        ("issued", &entry.issued),
        ("identifier", &entry.identifier),
    ];
    for (name, value) in dc_fields {
        if let Some(value) = value {
            children.push(prefixed_element(
                DC,
                name,
                Vec::new(),
                Vec::new(),
                Some(value.clone()),
            ));
        }
    }
    element("entry", Vec::new(), children, None)
}

fn feed_element(feed: &OpdsFeedXml) -> Element {
    let attrs = vec![
        attr("xmlns", NS_ATOM),
        attr("xmlns:xsd", feed.xmlns_xsd.clone()),
        attr("xmlns:xsi", feed.xmlns_xsi.clone()),
        attr("xmlns:opds", feed.xmlns_opds.clone()),
        attr("xmlns:dc", feed.xmlns_dublin_core.clone()),
        attr("xmlns:pse", feed.xmlns_pse.clone()),
        attr("xmlns:opensearch", feed.xmlns_open_search.clone()),
        attr("xmlns:thr", feed.xmlns_thread.clone()),
    ];
    let mut children = vec![
        text_element("id", &feed.id),
        text_element("title", &feed.title),
    ];
    if let Some(icon) = &feed.icon {
        children.push(text_element("icon", icon));
    }
    children.push(text_element("updated", &feed.updated));
    if let Some(author) = &feed.author {
        let mut el = author_element(author);
        el.name = "author";
        children.push(el);
    }
    children.extend(feed.links.iter().map(link_element));
    if let Some(query) = &feed.query {
        let mut query_attrs = vec![attr("role", query.role.clone())];
        if let Some(terms) = &query.search_terms {
            query_attrs.push(attr("searchTerms", terms.clone()));
        }
        children.push(prefixed_element(
            OPENSEARCH,
            "Query",
            query_attrs,
            Vec::new(),
            None,
        ));
    }
    if let Some(value) = feed.total_results {
        children.push(prefixed_element(
            OPENSEARCH,
            "totalResults",
            Vec::new(),
            Vec::new(),
            Some(value.to_string()),
        ));
    }
    if let Some(value) = feed.items_per_page {
        children.push(prefixed_element(
            OPENSEARCH,
            "itemsPerPage",
            Vec::new(),
            Vec::new(),
            Some(value.to_string()),
        ));
    }
    if let Some(value) = feed.start_index {
        children.push(prefixed_element(
            OPENSEARCH,
            "startIndex",
            Vec::new(),
            Vec::new(),
            Some(value.to_string()),
        ));
    }
    children.extend(feed.entries.iter().map(entry_element));
    element("feed", attrs, children, None)
}

fn is_valid_char(c: char) -> bool {
    matches!(
        c,
        '\u{9}' | '\u{A}' | '\u{D}' | '\u{20}'..='\u{D7FF}' | '\u{E000}'..='\u{FFFD}' | '\u{10000}'..='\u{10FFFF}'
    )
}

fn validate(value: &str) -> Result<(), XmlError> {
    match value.chars().find(|c| !is_valid_char(*c)) {
        Some(c) => Err(XmlError::new(format!(
            "In xml 1.0 the character 0x{:x} is not valid",
            u32::from(c)
        ))),
        None => Ok(()),
    }
}

fn escape_text(value: &str) -> Result<String, XmlError> {
    validate(value)?;
    let mut out = String::with_capacity(value.len());
    for c in value.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ => out.push(c),
        }
    }
    Ok(out)
}

fn escape_attribute(value: &str) -> Result<String, XmlError> {
    validate(value)?;
    let quote = if value.contains('"') { '\'' } else { '"' };
    let mut out = String::with_capacity(value.len() + 2);
    out.push(quote);
    for c in value.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '"' if quote == '"' => out.push_str("&quot;"),
            '\'' if quote == '\'' => out.push_str("&apos;"),
            '\t' => out.push_str("&#x9;"),
            '\n' => out.push_str("&#xa;"),
            '\r' => out.push_str("&#xd;"),
            _ => out.push(c),
        }
    }
    out.push(quote);
    Ok(out)
}

struct Writer {
    out: String,
    declared: Vec<&'static str>,
}

impl Writer {
    fn is_declared(&self, prefix: &str) -> bool {
        self.declared.contains(&prefix)
    }

    fn declare(
        &mut self,
        prefix: &'static str,
        uri: &'static str,
        decls: &mut Vec<&'static str>,
    ) -> Result<(), XmlError> {
        self.out.push_str(" xmlns:");
        self.out.push_str(prefix);
        self.out.push('=');
        self.out.push_str(&escape_attribute(uri)?);
        self.declared.push(prefix);
        decls.push(prefix);
        Ok(())
    }

    fn open(
        &mut self,
        prefix: Option<&'static str>,
        name: &str,
        own: Option<(&'static str, &'static str)>,
        attrs: &[Attribute],
    ) -> Result<Vec<&'static str>, XmlError> {
        let mut decls = Vec::new();
        self.out.push('<');
        if let Some(prefix) = prefix {
            self.out.push_str(prefix);
            self.out.push(':');
        }
        self.out.push_str(name);
        if let Some((prefix, uri)) = own
            && !self.is_declared(prefix)
        {
            self.declare(prefix, uri, &mut decls)?;
        }
        for attribute in attrs {
            if let Some((prefix, uri)) = attribute.prefix {
                if !self.is_declared(prefix) {
                    self.declare(prefix, uri, &mut decls)?;
                }
                self.out.push(' ');
                self.out.push_str(prefix);
                self.out.push(':');
            } else {
                self.out.push(' ');
            }
            self.out.push_str(attribute.name);
            self.out.push('=');
            self.out.push_str(&escape_attribute(&attribute.value)?);
        }
        Ok(decls)
    }

    fn write_element(&mut self, el: &Element, depth: usize) -> Result<(), XmlError> {
        self.out.push_str(&"  ".repeat(depth));
        let prefix = el.prefix.map(|(p, _)| p);
        let decls = self.open(prefix, el.name, el.prefix, &el.attrs)?;
        let has_text = el.text.as_ref().is_some_and(|t| !t.is_empty());
        if let Some(text) = &el.text {
            if has_text {
                self.out.push('>');
                self.out.push_str(&escape_text(text)?);
                self.close(el.name, prefix);
            } else {
                self.out.push_str(" />");
            }
        } else if el.children.is_empty() {
            self.out.push_str(" />");
        } else {
            self.out.push('>');
            for child in &el.children {
                self.out.push('\n');
                self.write_element(child, depth + 1)?;
            }
            self.out.push('\n');
            self.out.push_str(&"  ".repeat(depth));
            self.close(el.name, prefix);
        }
        self.declared.truncate(self.declared.len() - decls.len());
        Ok(())
    }

    fn close(&mut self, name: &str, prefix: Option<&str>) {
        self.out.push_str("</");
        if let Some(prefix) = prefix {
            self.out.push_str(prefix);
            self.out.push(':');
        }
        self.out.push_str(name);
        self.out.push('>');
    }
}

pub fn serialize_feed(feed: &OpdsFeedXml) -> Result<String, XmlError> {
    let mut writer = Writer {
        out: String::from("<?xml version='1.0' encoding='UTF-8' ?>\n"),
        declared: Vec::new(),
    };
    writer.write_element(&feed_element(feed), 0)?;
    Ok(writer.out)
}

#[cfg(test)]
mod tests {
    use super::serialize_feed;
    use crate::opds::constants::{
        LINK_REL_ACQUISITION_OPEN_ACCESS, TYPE_ATOM_XML_FEED_ACQUISITION,
        TYPE_ATOM_XML_FEED_NAVIGATION,
    };
    use crate::opds::model::{
        OpdsAuthorXml, OpdsCategoryXml, OpdsContentXml, OpdsEntryXml, OpdsFeedXml,
        OpdsIndirectAcquisitionXml, OpdsLinkXml, OpdsSearchQueryXml, OpdsSummaryXml,
    };

    fn check(feed: &OpdsFeedXml, expected: &str) {
        assert_eq!(serialize_feed(feed).unwrap(), expected);
    }

    #[test]
    fn minimal_feed_matches_the_original() {
        let feed = OpdsFeedXml::new(
            "urn:suwayomi:feed::en",
            "Suwayomi OPDS Catalog",
            "2023-05-23T15:30:00Z",
            Vec::new(),
            Vec::new(),
        );
        check(
            &feed,
            include_str!("../../tests/fixtures/opds/xml/feed-minimal.xml"),
        );
    }

    #[test]
    fn feed_metadata_matches_the_original() {
        let feed = OpdsFeedXml {
            id: String::from("urn:suwayomi:feed:library:series:en:page1:"),
            title: String::from("All Series"),
            icon: Some(String::from("/api/v1/manga/1/thumbnail?opds=true")),
            updated: String::from("2024-01-02T03:04:05Z"),
            author: Some(OpdsAuthorXml {
                name: String::from("Suwayomi"),
                uri: Some(String::from("https://suwayomi.org/")),
                email: None,
            }),
            links: vec![
                OpdsLinkXml {
                    rel: String::from("self"),
                    href: String::from("/api/opds/v1.2/library/series?pageNumber=1&lang=en"),
                    type_: Some(String::from(TYPE_ATOM_XML_FEED_ACQUISITION)),
                    title: Some(String::from("Current Feed")),
                    ..OpdsLinkXml::default()
                },
                OpdsLinkXml {
                    rel: String::from("start"),
                    href: String::from("/api/opds/v1.2?lang=en"),
                    type_: Some(String::from(TYPE_ATOM_XML_FEED_NAVIGATION)),
                    title: Some(String::from("Catalog Root")),
                    ..OpdsLinkXml::default()
                },
            ],
            query: Some(OpdsSearchQueryXml::new(
                "searchTerms",
                Some(String::from("fixture & co")),
            )),
            total_results: Some(3),
            items_per_page: Some(2),
            start_index: Some(1),
            ..OpdsFeedXml::default()
        };
        check(
            &feed,
            include_str!("../../tests/fixtures/opds/xml/feed-context.xml"),
        );
    }

    #[test]
    fn entry_with_all_fields_matches_the_original() {
        let entry = OpdsEntryXml {
            id: String::from("eid"),
            title: String::from("etitle"),
            updated: String::from("2024-01-02T03:04:05Z"),
            summary: Some(OpdsSummaryXml {
                type_: String::from("text"),
                value: String::from("the summary"),
            }),
            content: Some(OpdsContentXml {
                type_: String::from("text"),
                value: String::from("the content"),
            }),
            link: vec![
                OpdsLinkXml {
                    rel: String::from("alternate"),
                    href: String::from("https://example.com/a?b=1&c=2"),
                    type_: Some(String::from("text/html")),
                    title: Some(String::from("View on Web")),
                    ..OpdsLinkXml::default()
                },
                OpdsLinkXml {
                    rel: String::from("subsection"),
                    href: String::from("/api/opds/v1.2/series/1/chapters?lang=en"),
                    type_: Some(String::from(TYPE_ATOM_XML_FEED_ACQUISITION)),
                    title: Some(String::from("Fixture A")),
                    ..OpdsLinkXml::default()
                },
            ],
            authors: Some(vec![
                OpdsAuthorXml::new("Alice"),
                OpdsAuthorXml {
                    name: String::from("Bob"),
                    uri: Some(String::from("https://b.example/")),
                    email: Some(String::from("bob@example.com")),
                },
            ]),
            contributors: Some(vec![OpdsAuthorXml {
                name: String::from("Carol"),
                uri: None,
                email: Some(String::from("carol@example.com")),
            }]),
            categories: Some(vec![
                OpdsCategoryXml {
                    scheme: Some(String::from("http://opds-spec.org/category/genre")),
                    term: String::from("Action"),
                    label: String::from("Action & Adventure"),
                },
                OpdsCategoryXml::new("Drama", "Drama"),
            ]),
            extent: Some(String::from("150 pages")),
            format: Some(String::from("application/pdf")),
            language: Some(String::from("en")),
            publisher: Some(String::from("Random House")),
            issued: Some(String::from("2023-05-23")),
            identifier: Some(String::from("urn:isbn:0-486-27557-4")),
        };
        let feed = OpdsFeedXml::new(
            "fid",
            "ftitle",
            "2024-01-02T03:04:05Z",
            vec![OpdsLinkXml::new("self", "/x")],
            vec![entry],
        );
        check(
            &feed,
            include_str!("../../tests/fixtures/opds/xml/feed-entry-all-fields.xml"),
        );
    }

    #[test]
    fn summary_only_entry_matches_the_original() {
        let entry = OpdsEntryXml {
            summary: Some(OpdsSummaryXml {
                type_: String::from("text"),
                value: String::from("only summary"),
            }),
            ..OpdsEntryXml::new("e", "t", "u", Vec::new())
        };
        let feed = OpdsFeedXml::new("i", "t", "u", Vec::new(), vec![entry]);
        check(
            &feed,
            include_str!("../../tests/fixtures/opds/xml/feed-entry-summary-only.xml"),
        );
    }

    #[test]
    fn default_content_and_summary_match_the_original() {
        let entry = OpdsEntryXml {
            summary: Some(OpdsSummaryXml::default()),
            content: Some(OpdsContentXml::default()),
            ..OpdsEntryXml::new("e", "t", "u", Vec::new())
        };
        let feed = OpdsFeedXml::new("i", "t", "u", Vec::new(), vec![entry]);
        check(
            &feed,
            include_str!("../../tests/fixtures/opds/xml/feed-entry-content-defaults.xml"),
        );
    }

    #[test]
    fn empty_strings_match_the_original() {
        let link = OpdsLinkXml {
            rel: String::new(),
            href: String::new(),
            type_: Some(String::new()),
            title: Some(String::new()),
            facet_group: Some(String::new()),
            active_facet: Some(false),
            thr_count: Some(0),
            length: Some(0),
            pse_count: Some(0),
            pse_last_read: Some(0),
            pse_last_read_date: Some(String::new()),
            indirect_acquisition: None,
        };
        let entry = OpdsEntryXml {
            summary: Some(OpdsSummaryXml {
                type_: String::new(),
                value: String::new(),
            }),
            content: Some(OpdsContentXml {
                type_: String::new(),
                value: String::new(),
            }),
            link: vec![OpdsLinkXml::new("", "")],
            authors: Some(Vec::new()),
            contributors: Some(Vec::new()),
            categories: Some(Vec::new()),
            extent: Some(String::new()),
            format: Some(String::new()),
            language: Some(String::new()),
            publisher: Some(String::new()),
            issued: Some(String::new()),
            identifier: Some(String::new()),
            ..OpdsEntryXml::new("", "", "", Vec::new())
        };
        let feed = OpdsFeedXml {
            id: String::new(),
            title: String::new(),
            icon: Some(String::new()),
            updated: String::new(),
            author: Some(OpdsAuthorXml {
                name: String::new(),
                uri: Some(String::new()),
                email: Some(String::new()),
            }),
            links: vec![link],
            query: Some(OpdsSearchQueryXml::new("", Some(String::new()))),
            total_results: Some(0),
            items_per_page: Some(0),
            start_index: Some(0),
            entries: vec![entry],
            ..OpdsFeedXml::default()
        };
        check(
            &feed,
            include_str!("../../tests/fixtures/opds/xml/feed-empty-strings.xml"),
        );
    }

    #[test]
    fn numbers_match_the_original() {
        let feed = OpdsFeedXml {
            id: String::from("i"),
            title: String::from("t"),
            updated: String::from("u"),
            links: vec![
                OpdsLinkXml {
                    rel: String::from("http://vaemendis.net/opds-pse/stream"),
                    href: String::from("/x"),
                    thr_count: Some(i32::MIN),
                    length: Some(i64::MIN),
                    pse_count: Some(i32::MAX),
                    pse_last_read: Some(i32::MIN),
                    ..OpdsLinkXml::default()
                },
                OpdsLinkXml {
                    rel: String::from("r"),
                    href: String::from("h"),
                    thr_count: Some(0),
                    length: Some(i64::MAX),
                    pse_count: Some(0),
                    ..OpdsLinkXml::default()
                },
            ],
            total_results: Some(i64::MAX),
            items_per_page: Some(i32::MAX),
            start_index: Some(i32::MIN),
            entries: Vec::new(),
            ..OpdsFeedXml::default()
        };
        check(
            &feed,
            include_str!("../../tests/fixtures/opds/xml/feed-numbers.xml"),
        );
    }

    #[test]
    fn custom_namespace_fields_match_the_original() {
        let feed = OpdsFeedXml {
            xmlns: String::from("urn:custom:atom"),
            xmlns_xsd: String::from("urn:custom:xsd"),
            xmlns_xsi: String::from("urn:x"),
            xmlns_opds: String::from("urn:y"),
            xmlns_dublin_core: String::from("urn:z"),
            xmlns_pse: String::from("urn:p"),
            xmlns_open_search: String::from("urn:o"),
            xmlns_thread: String::from("urn:t"),
            id: String::from("i"),
            title: String::from("t"),
            updated: String::from("u"),
            links: Vec::new(),
            entries: Vec::new(),
            ..OpdsFeedXml::default()
        };
        check(
            &feed,
            include_str!("../../tests/fixtures/opds/xml/feed-custom-xmlns.xml"),
        );
    }

    #[test]
    fn indirect_acquisition_matches_the_original() {
        let feed = OpdsFeedXml {
            id: String::from("i"),
            title: String::from("t"),
            updated: String::from("u"),
            links: vec![OpdsLinkXml {
                rel: String::from(LINK_REL_ACQUISITION_OPEN_ACCESS),
                href: String::from("/download/1"),
                type_: Some(String::from(
                    "application/atom+xml;type=entry;profile=opds-catalog",
                )),
                title: Some(String::from("Download")),
                indirect_acquisition: Some(vec![
                    OpdsIndirectAcquisitionXml {
                        type_: String::from("application/vnd.readium.lcp.license.v1.0+json"),
                        children: Some(vec![
                            OpdsIndirectAcquisitionXml::new("application/epub+zip"),
                            OpdsIndirectAcquisitionXml {
                                type_: String::from("application/pdf"),
                                children: None,
                            },
                        ]),
                    },
                    OpdsIndirectAcquisitionXml {
                        type_: String::from("application/epub+zip"),
                        children: Some(Vec::new()),
                    },
                ]),
                ..OpdsLinkXml::default()
            }],
            entries: Vec::new(),
            ..OpdsFeedXml::default()
        };
        check(
            &feed,
            include_str!("../../tests/fixtures/opds/xml/feed-indirect-acquisition.xml"),
        );
    }

    #[test]
    fn link_attribute_combinations_match_the_original() {
        let feed = OpdsFeedXml {
            id: String::from("i"),
            title: String::from("t"),
            updated: String::from("u"),
            links: vec![
                OpdsLinkXml {
                    rel: String::from("r1"),
                    href: String::from("h1"),
                    facet_group: Some(String::from("Group")),
                    active_facet: Some(true),
                    ..OpdsLinkXml::default()
                },
                OpdsLinkXml {
                    rel: String::from("r2"),
                    href: String::from("h2"),
                    facet_group: Some(String::from("Group")),
                    active_facet: Some(false),
                    ..OpdsLinkXml::default()
                },
                OpdsLinkXml {
                    rel: String::from("r3"),
                    href: String::from("h3"),
                    active_facet: Some(true),
                    thr_count: Some(7),
                    ..OpdsLinkXml::default()
                },
                OpdsLinkXml {
                    rel: String::from("r4"),
                    href: String::from("h4"),
                    length: Some(1_234_567_890_123),
                    ..OpdsLinkXml::default()
                },
                OpdsLinkXml {
                    rel: String::from("r5"),
                    href: String::from("h5"),
                    pse_count: Some(12),
                    pse_last_read: Some(3),
                    pse_last_read_date: Some(String::from("2024-01-02T03:04:05Z")),
                    ..OpdsLinkXml::default()
                },
                OpdsLinkXml {
                    rel: String::from("r6"),
                    href: String::from("h6"),
                    facet_group: Some(String::from("G")),
                    thr_count: Some(1),
                    pse_count: Some(2),
                    ..OpdsLinkXml::default()
                },
                OpdsLinkXml {
                    rel: String::from("r7"),
                    href: String::from("h7"),
                    indirect_acquisition: Some(Vec::new()),
                    ..OpdsLinkXml::default()
                },
            ],
            entries: Vec::new(),
            ..OpdsFeedXml::default()
        };
        check(
            &feed,
            include_str!("../../tests/fixtures/opds/xml/feed-link-attribute-combos.xml"),
        );
    }

    #[test]
    fn multiple_entries_match_the_original() {
        let entries = vec![
            OpdsEntryXml {
                content: Some(OpdsContentXml::default().with_value("first")),
                authors: Some(vec![OpdsAuthorXml::new("X"), OpdsAuthorXml::new("Y")]),
                ..OpdsEntryXml::new("a", "A", "u", vec![OpdsLinkXml::new("subsection", "/a")])
            },
            OpdsEntryXml {
                contributors: Some(vec![OpdsAuthorXml {
                    name: String::from("Z"),
                    uri: Some(String::from("u")),
                    email: None,
                }]),
                ..OpdsEntryXml::new(
                    "b",
                    "B",
                    "u",
                    vec![
                        OpdsLinkXml::new("subsection", "/b"),
                        OpdsLinkXml {
                            rel: String::from("image"),
                            href: String::from("/b.png"),
                            type_: Some(String::from("image/png")),
                            ..OpdsLinkXml::default()
                        },
                    ],
                )
            },
        ];
        let feed = OpdsFeedXml::new("i", "t", "u", Vec::new(), entries);
        check(
            &feed,
            include_str!("../../tests/fixtures/opds/xml/feed-multiple-entries.xml"),
        );
    }

    #[test]
    fn null_optionals_are_omitted() {
        let feed = OpdsFeedXml::new(
            "i",
            "t",
            "u",
            Vec::new(),
            vec![OpdsEntryXml::new("e", "t", "u", Vec::new())],
        );
        check(
            &feed,
            include_str!("../../tests/fixtures/opds/xml/feed-nulls.xml"),
        );
    }

    #[test]
    fn prefixed_elements_use_annotation_namespaces() {
        let feed = OpdsFeedXml {
            xmlns_dublin_core: String::from("urn:custom:dc"),
            xmlns_thread: String::from("urn:custom:thr"),
            id: String::from("i"),
            title: String::from("t"),
            updated: String::from("u"),
            links: vec![OpdsLinkXml {
                rel: String::from("r"),
                href: String::from("h"),
                thr_count: Some(1),
                ..OpdsLinkXml::default()
            }],
            entries: vec![OpdsEntryXml {
                issued: Some(String::from("x")),
                ..OpdsEntryXml::new("e", "t", "u", Vec::new())
            }],
            ..OpdsFeedXml::default()
        };
        check(
            &feed,
            include_str!("../../tests/fixtures/opds/xml/custom-xmlns-prefixed.xml"),
        );
    }

    #[test]
    fn invalid_characters_are_rejected() {
        let feed = OpdsFeedXml {
            title: String::from("bell\u{1}char"),
            ..OpdsFeedXml::new("i", "", "u", Vec::new(), Vec::new())
        };
        let error = serialize_feed(&feed).unwrap_err();
        assert!(error.message().contains("0x1"));
    }

    #[test]
    fn escaping_matches_the_original() {
        let cases = [
            ("gt", "a>b"),
            ("dq", "a\"b"),
            ("sq", "a'b"),
            ("both-quotes", "a\"b'c"),
            ("amp-lt-gt", "a&b<c>d"),
            ("newline", "a\nb"),
            ("tab", "a\tb"),
            ("crlf", "a\r\nb"),
            ("cdn-end", "a]]>b"),
            ("spaces", " "),
            ("newline-only", "\n"),
            ("unicode", "é 你好 😀 \u{a0} \u{200b}"),
            ("leading-space", "  padded  "),
        ];
        let fixtures = [
            include_str!("../../tests/fixtures/opds/xml/escape-gt.xml"),
            include_str!("../../tests/fixtures/opds/xml/escape-dq.xml"),
            include_str!("../../tests/fixtures/opds/xml/escape-sq.xml"),
            include_str!("../../tests/fixtures/opds/xml/escape-both-quotes.xml"),
            include_str!("../../tests/fixtures/opds/xml/escape-amp-lt-gt.xml"),
            include_str!("../../tests/fixtures/opds/xml/escape-newline.xml"),
            include_str!("../../tests/fixtures/opds/xml/escape-tab.xml"),
            include_str!("../../tests/fixtures/opds/xml/escape-crlf.xml"),
            include_str!("../../tests/fixtures/opds/xml/escape-cdn-end.xml"),
            include_str!("../../tests/fixtures/opds/xml/escape-spaces.xml"),
            include_str!("../../tests/fixtures/opds/xml/escape-newline-only.xml"),
            include_str!("../../tests/fixtures/opds/xml/escape-unicode.xml"),
            include_str!("../../tests/fixtures/opds/xml/escape-leading-space.xml"),
        ];
        for ((_, value), expected) in cases.into_iter().zip(fixtures) {
            let feed = OpdsFeedXml {
                title: String::from(value),
                links: vec![OpdsLinkXml {
                    rel: String::from("r"),
                    href: String::from(value),
                    type_: Some(String::from(value)),
                    title: Some(String::from(value)),
                    ..OpdsLinkXml::default()
                }],
                entries: vec![OpdsEntryXml {
                    content: Some(OpdsContentXml::default().with_value(value)),
                    ..OpdsEntryXml::new("e", value, "u", Vec::new())
                }],
                ..OpdsFeedXml::new("i", "", "u", Vec::new(), Vec::new())
            };
            assert_eq!(serialize_feed(&feed).unwrap(), expected, "value {value:?}");
        }
    }
}
