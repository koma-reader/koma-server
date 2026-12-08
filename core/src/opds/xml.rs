use std::fmt::{self, Write as _};

use crate::opds::constants::{NS_ATOM, NS_DUBLIN_CORE, NS_OPDS, NS_OPENSEARCH, NS_PSE, NS_THREAD};
use crate::opds::model::{
    OpdsAuthorXml, OpdsCategoryXml, OpdsEntryXml, OpdsFeedXml, OpdsIndirectAcquisitionXml,
    OpdsLinkXml,
};

#[derive(Clone, Copy)]
struct Ns {
    bit: u8,
    prefix: &'static str,
    uri: &'static str,
}

const OPDS: Ns = Ns {
    bit: 1 << 0,
    prefix: "opds",
    uri: NS_OPDS,
};
const DC: Ns = Ns {
    bit: 1 << 1,
    prefix: "dc",
    uri: NS_DUBLIN_CORE,
};
const PSE: Ns = Ns {
    bit: 1 << 2,
    prefix: "pse",
    uri: NS_PSE,
};
const OPENSEARCH: Ns = Ns {
    bit: 1 << 3,
    prefix: "opensearch",
    uri: NS_OPENSEARCH,
};
const THREAD: Ns = Ns {
    bit: 1 << 4,
    prefix: "thr",
    uri: NS_THREAD,
};

const INDENTS: &str = "                                ";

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

fn is_valid_char(c: char) -> bool {
    matches!(
        c,
        '\u{9}' | '\u{A}' | '\u{D}' | '\u{20}'..='\u{D7FF}' | '\u{E000}'..='\u{FFFD}' | '\u{10000}'..='\u{10FFFF}'
    )
}

fn push_indent(out: &mut String, depth: usize) {
    let spaces = depth * 2;
    if spaces <= INDENTS.len() {
        out.push_str(&INDENTS[..spaces]);
    } else {
        for _ in 0..depth {
            out.push_str("  ");
        }
    }
}

fn push_escaped_text(out: &mut String, value: &str) -> Result<(), XmlError> {
    let mut last = 0;
    for (index, c) in value.char_indices() {
        let escaped = match c {
            '&' => "&amp;",
            '<' => "&lt;",
            '>' => "&gt;",
            _ if !is_valid_char(c) => {
                return Err(XmlError::new(format!(
                    "In xml 1.0 the character 0x{:x} is not valid",
                    u32::from(c)
                )));
            }
            _ => continue,
        };
        out.push_str(&value[last..index]);
        out.push_str(escaped);
        last = index + c.len_utf8();
    }
    out.push_str(&value[last..]);
    Ok(())
}

fn push_escaped_attr(out: &mut String, value: &str) -> Result<(), XmlError> {
    let quote = if value.contains('"') { '\'' } else { '"' };
    out.push(quote);
    let mut last = 0;
    for (index, c) in value.char_indices() {
        let escaped = match c {
            '&' => "&amp;",
            '<' => "&lt;",
            '"' if quote == '"' => "&quot;",
            '\'' if quote == '\'' => "&apos;",
            '\t' => "&#x9;",
            '\n' => "&#xa;",
            '\r' => "&#xd;",
            _ if !is_valid_char(c) => {
                return Err(XmlError::new(format!(
                    "In xml 1.0 the character 0x{:x} is not valid",
                    u32::from(c)
                )));
            }
            _ => continue,
        };
        out.push_str(&value[last..index]);
        out.push_str(escaped);
        last = index + c.len_utf8();
    }
    out.push_str(&value[last..]);
    out.push(quote);
    Ok(())
}

struct Writer {
    out: String,
    declared: u8,
}

impl Writer {
    fn ensure_declared(&mut self, ns: Ns) -> Result<(), XmlError> {
        if self.declared & ns.bit == 0 {
            self.out.push_str(" xmlns:");
            self.out.push_str(ns.prefix);
            self.out.push('=');
            push_escaped_attr(&mut self.out, ns.uri)?;
            self.declared |= ns.bit;
        }
        Ok(())
    }

    fn attr(&mut self, name: &str, value: &str) -> Result<(), XmlError> {
        self.out.push(' ');
        self.out.push_str(name);
        self.out.push('=');
        push_escaped_attr(&mut self.out, value)
    }

    fn attr_display(&mut self, name: &str, value: impl fmt::Display) {
        self.out.push(' ');
        self.out.push_str(name);
        self.out.push_str("=\"");
        let _ = write!(self.out, "{value}");
        self.out.push('"');
    }

    fn ns_attr(&mut self, ns: Ns, name: &str, value: &str) -> Result<(), XmlError> {
        self.ensure_declared(ns)?;
        self.out.push(' ');
        self.out.push_str(ns.prefix);
        self.out.push(':');
        self.out.push_str(name);
        self.out.push('=');
        push_escaped_attr(&mut self.out, value)
    }

    fn ns_attr_display(
        &mut self,
        ns: Ns,
        name: &str,
        value: impl fmt::Display,
    ) -> Result<(), XmlError> {
        self.ensure_declared(ns)?;
        self.out.push(' ');
        self.out.push_str(ns.prefix);
        self.out.push(':');
        self.out.push_str(name);
        self.out.push_str("=\"");
        let _ = write!(self.out, "{value}");
        self.out.push('"');
        Ok(())
    }

    fn text_el(&mut self, depth: usize, name: &str, value: &str) -> Result<(), XmlError> {
        self.out.push('\n');
        push_indent(&mut self.out, depth);
        self.out.push('<');
        self.out.push_str(name);
        if value.is_empty() {
            self.out.push_str(" />");
        } else {
            self.out.push('>');
            push_escaped_text(&mut self.out, value)?;
            self.out.push_str("</");
            self.out.push_str(name);
            self.out.push('>');
        }
        Ok(())
    }

    fn typed_text_el(
        &mut self,
        depth: usize,
        name: &str,
        type_: &str,
        value: &str,
    ) -> Result<(), XmlError> {
        self.out.push('\n');
        push_indent(&mut self.out, depth);
        self.out.push('<');
        self.out.push_str(name);
        self.attr("type", type_)?;
        if value.is_empty() {
            self.out.push_str(" />");
        } else {
            self.out.push('>');
            push_escaped_text(&mut self.out, value)?;
            self.out.push_str("</");
            self.out.push_str(name);
            self.out.push('>');
        }
        Ok(())
    }

    fn ns_text_el(
        &mut self,
        depth: usize,
        ns: Ns,
        name: &str,
        value: &str,
    ) -> Result<(), XmlError> {
        let saved = self.declared;
        self.out.push('\n');
        push_indent(&mut self.out, depth);
        self.out.push('<');
        self.out.push_str(ns.prefix);
        self.out.push(':');
        self.out.push_str(name);
        self.ensure_declared(ns)?;
        if value.is_empty() {
            self.out.push_str(" />");
        } else {
            self.out.push('>');
            push_escaped_text(&mut self.out, value)?;
            self.out.push_str("</");
            self.out.push_str(ns.prefix);
            self.out.push(':');
            self.out.push_str(name);
            self.out.push('>');
        }
        self.declared = saved;
        Ok(())
    }

    fn ns_display_el(
        &mut self,
        depth: usize,
        ns: Ns,
        name: &str,
        value: impl fmt::Display,
    ) -> Result<(), XmlError> {
        let saved = self.declared;
        self.out.push('\n');
        push_indent(&mut self.out, depth);
        self.out.push('<');
        self.out.push_str(ns.prefix);
        self.out.push(':');
        self.out.push_str(name);
        self.ensure_declared(ns)?;
        self.out.push('>');
        let _ = write!(self.out, "{value}");
        self.out.push_str("</");
        self.out.push_str(ns.prefix);
        self.out.push(':');
        self.out.push_str(name);
        self.out.push('>');
        self.declared = saved;
        Ok(())
    }

    fn write_author(
        &mut self,
        depth: usize,
        tag: &str,
        author: &OpdsAuthorXml,
    ) -> Result<(), XmlError> {
        self.out.push('\n');
        push_indent(&mut self.out, depth);
        self.out.push('<');
        self.out.push_str(tag);
        self.out.push('>');
        self.text_el(depth + 1, "name", &author.name)?;
        if let Some(uri) = &author.uri {
            self.text_el(depth + 1, "uri", uri)?;
        }
        if let Some(email) = &author.email {
            self.text_el(depth + 1, "email", email)?;
        }
        self.out.push('\n');
        push_indent(&mut self.out, depth);
        self.out.push_str("</");
        self.out.push_str(tag);
        self.out.push('>');
        Ok(())
    }

    fn write_indirect_acquisition(
        &mut self,
        depth: usize,
        value: &OpdsIndirectAcquisitionXml,
    ) -> Result<(), XmlError> {
        let saved = self.declared;
        self.out.push('\n');
        push_indent(&mut self.out, depth);
        self.out.push_str("<opds:indirectAcquisition");
        self.ensure_declared(OPDS)?;
        self.attr("type", &value.type_)?;
        let children = value.children.as_deref().unwrap_or(&[]);
        if children.is_empty() {
            self.out.push_str(" />");
        } else {
            self.out.push('>');
            for child in children {
                self.write_indirect_acquisition(depth + 1, child)?;
            }
            self.out.push('\n');
            push_indent(&mut self.out, depth);
            self.out.push_str("</opds:indirectAcquisition>");
        }
        self.declared = saved;
        Ok(())
    }

    fn write_link(&mut self, depth: usize, link: &OpdsLinkXml) -> Result<(), XmlError> {
        let saved = self.declared;
        self.out.push('\n');
        push_indent(&mut self.out, depth);
        self.out.push_str("<link");
        self.attr("rel", &link.rel)?;
        self.attr("href", &link.href)?;
        if let Some(value) = &link.type_ {
            self.attr("type", value)?;
        }
        if let Some(value) = &link.title {
            self.attr("title", value)?;
        }
        if let Some(value) = &link.facet_group {
            self.ns_attr(OPDS, "facetGroup", value)?;
        }
        if let Some(value) = link.active_facet {
            self.ns_attr(OPDS, "activeFacet", if value { "true" } else { "false" })?;
        }
        if let Some(value) = link.thr_count {
            self.ns_attr_display(THREAD, "count", value)?;
        }
        if let Some(value) = link.length {
            self.attr_display("length", value);
        }
        if let Some(value) = link.pse_count {
            self.ns_attr_display(PSE, "count", value)?;
        }
        if let Some(value) = link.pse_last_read {
            self.ns_attr_display(PSE, "lastRead", value)?;
        }
        if let Some(value) = &link.pse_last_read_date {
            self.ns_attr(PSE, "lastReadDate", value)?;
        }
        let children = link.indirect_acquisition.as_deref().unwrap_or(&[]);
        if children.is_empty() {
            self.out.push_str(" />");
        } else {
            self.out.push('>');
            for child in children {
                self.write_indirect_acquisition(depth + 1, child)?;
            }
            self.out.push('\n');
            push_indent(&mut self.out, depth);
            self.out.push_str("</link>");
        }
        self.declared = saved;
        Ok(())
    }

    fn write_category(&mut self, depth: usize, category: &OpdsCategoryXml) -> Result<(), XmlError> {
        self.out.push('\n');
        push_indent(&mut self.out, depth);
        self.out.push_str("<category");
        if let Some(scheme) = &category.scheme {
            self.attr("scheme", scheme)?;
        }
        self.attr("term", &category.term)?;
        self.attr("label", &category.label)?;
        self.out.push_str(" />");
        Ok(())
    }

    fn write_entry(&mut self, depth: usize, entry: &OpdsEntryXml) -> Result<(), XmlError> {
        self.out.push('\n');
        push_indent(&mut self.out, depth);
        self.out.push_str("<entry>");
        self.text_el(depth + 1, "id", &entry.id)?;
        self.text_el(depth + 1, "title", &entry.title)?;
        self.text_el(depth + 1, "updated", &entry.updated)?;
        if let Some(summary) = &entry.summary {
            self.typed_text_el(depth + 1, "summary", &summary.type_, &summary.value)?;
        }
        if let Some(content) = &entry.content {
            self.typed_text_el(depth + 1, "content", &content.type_, &content.value)?;
        }
        for link in &entry.link {
            self.write_link(depth + 1, link)?;
        }
        if let Some(authors) = &entry.authors {
            for author in authors {
                self.write_author(depth + 1, "author", author)?;
            }
        }
        if let Some(contributors) = &entry.contributors {
            for contributor in contributors {
                self.write_author(depth + 1, "contributor", contributor)?;
            }
        }
        if let Some(categories) = &entry.categories {
            for category in categories {
                self.write_category(depth + 1, category)?;
            }
        }
        for (name, value) in [
            ("extent", &entry.extent),
            ("format", &entry.format),
            ("language", &entry.language),
            ("publisher", &entry.publisher),
            ("issued", &entry.issued),
            ("identifier", &entry.identifier),
        ] {
            if let Some(value) = value {
                self.ns_text_el(depth + 1, DC, name, value)?;
            }
        }
        self.out.push('\n');
        push_indent(&mut self.out, depth);
        self.out.push_str("</entry>");
        Ok(())
    }

    fn write_feed(&mut self, feed: &OpdsFeedXml) -> Result<(), XmlError> {
        self.out.push_str("<feed");
        self.attr("xmlns", NS_ATOM)?;
        self.attr("xmlns:xsd", &feed.xmlns_xsd)?;
        self.attr("xmlns:xsi", &feed.xmlns_xsi)?;
        self.attr("xmlns:opds", &feed.xmlns_opds)?;
        self.attr("xmlns:dc", &feed.xmlns_dublin_core)?;
        self.attr("xmlns:pse", &feed.xmlns_pse)?;
        self.attr("xmlns:opensearch", &feed.xmlns_open_search)?;
        self.attr("xmlns:thr", &feed.xmlns_thread)?;
        self.out.push('>');

        self.text_el(1, "id", &feed.id)?;
        self.text_el(1, "title", &feed.title)?;
        if let Some(icon) = &feed.icon {
            self.text_el(1, "icon", icon)?;
        }
        self.text_el(1, "updated", &feed.updated)?;
        if let Some(author) = &feed.author {
            self.write_author(1, "author", author)?;
        }
        for link in &feed.links {
            self.write_link(1, link)?;
        }
        if let Some(query) = &feed.query {
            let saved = self.declared;
            self.out.push('\n');
            push_indent(&mut self.out, 1);
            self.out.push_str("<opensearch:Query");
            self.ensure_declared(OPENSEARCH)?;
            self.attr("role", &query.role)?;
            if let Some(terms) = &query.search_terms {
                self.attr("searchTerms", terms)?;
            }
            self.out.push_str(" />");
            self.declared = saved;
        }
        if let Some(value) = feed.total_results {
            self.ns_display_el(1, OPENSEARCH, "totalResults", value)?;
        }
        if let Some(value) = feed.items_per_page {
            self.ns_display_el(1, OPENSEARCH, "itemsPerPage", value)?;
        }
        if let Some(value) = feed.start_index {
            self.ns_display_el(1, OPENSEARCH, "startIndex", value)?;
        }
        for entry in &feed.entries {
            self.write_entry(1, entry)?;
        }
        self.out.push_str("\n</feed>");
        Ok(())
    }
}

pub fn serialize_feed(feed: &OpdsFeedXml) -> Result<String, XmlError> {
    let capacity = 512 + feed.links.len() * 160 + feed.entries.len() * 512;
    let mut out = String::with_capacity(capacity);
    out.push_str("<?xml version='1.0' encoding='UTF-8' ?>\n");
    let mut writer = Writer { out, declared: 0 };
    writer.write_feed(feed)?;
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
