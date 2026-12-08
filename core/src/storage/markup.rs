use quick_xml::escape::unescape;
use quick_xml::events::{BytesStart, Event};
use quick_xml::reader::Reader;

#[derive(Debug, Default, Clone)]
pub struct Element {
    pub name: String,
    pub attrs: Vec<(String, String)>,
    pub children: Vec<Self>,
    pub text: String,
}

impl Element {
    #[must_use]
    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }

    #[must_use]
    pub fn children_named(&self, name: &str) -> Vec<&Self> {
        self.children
            .iter()
            .filter(|child| child.name == name)
            .collect()
    }
}

const VOID: &[&str] = &[
    "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param", "source",
    "track", "wbr",
];

fn is_void(name: &str) -> bool {
    VOID.contains(&name)
}

fn normalize_name(name: &str) -> String {
    let lower = name.to_ascii_lowercase();
    if lower == "image" {
        "img".to_owned()
    } else {
        lower
    }
}

fn element_from_start(start: &BytesStart<'_>) -> Element {
    let mut attrs = Vec::new();
    for attr in start.attributes().flatten() {
        let key = attr.key.as_ref().to_ascii_lowercase();
        let value =
            unescape(&attr.value).map_or_else(|_| String::new(), std::borrow::Cow::into_owned);
        attrs.push((key, value));
    }
    Element {
        name: normalize_name(start.name().as_ref()),
        attrs,
        children: Vec::new(),
        text: String::new(),
    }
}

fn append(roots: &mut Vec<Element>, stack: &mut [Element], element: Element) {
    if let Some(parent) = stack.last_mut() {
        parent.children.push(element);
    } else {
        roots.push(element);
    }
}

fn append_text(stack: &mut [Element], text: &str) {
    if let Some(element) = stack.last_mut() {
        element.text.push_str(text);
    }
}

#[must_use]
pub fn parse(bytes: &[u8]) -> Vec<Element> {
    let mut reader = Reader::from_reader(bytes);
    reader.config_mut().trim_text(false);
    reader.config_mut().allow_dangling_amp = true;
    let mut roots = Vec::new();
    let mut stack: Vec<Element> = Vec::new();
    let mut escaped = String::new();
    loop {
        let event = match reader.read_event() {
            Ok(Event::Text(text)) => {
                escaped.push_str(&text);
                continue;
            }
            Ok(Event::GeneralRef(reference)) => {
                escaped.push('&');
                escaped.push_str(&reference);
                escaped.push(';');
                continue;
            }
            event => event,
        };
        if !escaped.is_empty() {
            if let Ok(text) = unescape(&escaped) {
                append_text(&mut stack, &text);
            }
            escaped.clear();
        }
        match event {
            Ok(Event::Start(start) | Event::Empty(start)) => {
                let element = element_from_start(&start);
                if is_void(&element.name) {
                    append(&mut roots, &mut stack, element);
                } else {
                    stack.push(element);
                }
            }
            Ok(Event::End(end)) => {
                let name = normalize_name(end.name().as_ref());
                while let Some(element) = stack.pop() {
                    let matched = element.name == name;
                    append(&mut roots, &mut stack, element);
                    if matched {
                        break;
                    }
                }
            }
            Ok(Event::CData(data)) => {
                append_text(&mut stack, &data);
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    roots
}

fn collect<'a>(element: &'a Element, name: &str, out: &mut Vec<&'a Element>) {
    if element.name == name {
        out.push(element);
    }
    for child in &element.children {
        collect(child, name, out);
    }
}

#[must_use]
pub fn find_all<'a>(roots: &'a [Element], name: &str) -> Vec<&'a Element> {
    let mut out = Vec::new();
    for root in roots {
        collect(root, name, &mut out);
    }
    out
}

#[must_use]
pub fn find_first<'a>(roots: &'a [Element], name: &str) -> Option<&'a Element> {
    for element in roots {
        if element.name == name {
            return Some(element);
        }
        if let Some(found) = find_first(&element.children, name) {
            return Some(found);
        }
    }
    None
}

pub fn for_each<'a>(roots: &'a [Element], visit: &mut impl FnMut(&'a Element)) {
    for root in roots {
        visit(root);
        for_each(&root.children, visit);
    }
}

const WHITESPACE: &[char] = &[' ', '\t', '\n', '\u{c}', '\r', '\u{a0}'];
const INVISIBLE: &[char] = &['\u{200b}', '\u{ad}', '\0'];

#[must_use]
pub fn normalize_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut pending_space = false;
    for c in text.chars() {
        if WHITESPACE.contains(&c) {
            pending_space = !out.is_empty();
        } else if !INVISIBLE.contains(&c) {
            if pending_space {
                out.push(' ');
                pending_space = false;
            }
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::parse;

    #[test]
    fn decodes_xml_references_and_skips_invalid_text_runs() {
        let roots = parse(b"<p>A &amp; B&#33;<![CDATA[ & ]]>drop &bogus; here<br/>tail</p>");
        assert_eq!(roots[0].text, "A & B! & tail");
    }
}
