use std::borrow::Cow;
use std::collections::HashMap;

use indexmap::IndexMap;

struct Field<'a> {
    start: usize,
    path: Vec<Cow<'a, str>>,
    value_start: usize,
    value_end: usize,
}

struct Scanner<'a> {
    text: &'a str,
    b: &'a [u8],
    i: usize,
}

impl<'a> Scanner<'a> {
    fn peek(&self, k: usize) -> Option<u8> {
        self.b.get(self.i + k).copied()
    }

    fn skip_line(&mut self) {
        while let Some(c) = self.peek(0) {
            if c == b'\n' {
                return;
            }
            self.i += 1;
        }
    }

    fn at_comment(&self) -> bool {
        self.peek(0) == Some(b'#') || (self.peek(0) == Some(b'/') && self.peek(1) == Some(b'/'))
    }

    fn skip_string(&mut self) {
        if self.peek(1) == Some(b'"') && self.peek(2) == Some(b'"') {
            self.i += 3;
            while self.i < self.b.len() {
                if self.b[self.i..].starts_with(b"\"\"\"") {
                    self.i += 3;
                    while self.peek(0) == Some(b'"') {
                        self.i += 1;
                    }
                    return;
                }
                self.i += 1;
            }
            return;
        }
        self.i += 1;
        while let Some(c) = self.peek(0) {
            self.i += 1;
            match c {
                b'\\' => self.i += 1,
                b'"' | b'\n' => return,
                _ => {}
            }
        }
    }

    fn key(&mut self) -> Vec<Cow<'a, str>> {
        let mut path = Vec::new();
        loop {
            let from = self.i;
            if self.peek(0) == Some(b'"') {
                self.skip_string();
                let raw = self.text.get(from..self.i).map_or_else(
                    || String::from_utf8_lossy(&self.b[from..self.i]),
                    Cow::Borrowed,
                );
                path.push(match serde_json::from_str::<String>(raw.as_ref()) {
                    Ok(decoded) => Cow::Owned(decoded),
                    Err(_) => raw,
                });
            } else {
                while let Some(c) = self.peek(0) {
                    if matches!(
                        c,
                        b' ' | b'\t' | b'.' | b'=' | b':' | b'{' | b'"' | b'\n' | b'\r' | b'+'
                    ) {
                        break;
                    }
                    self.i += 1;
                }
                let segment = self.text.get(from..self.i).map_or_else(
                    || String::from_utf8_lossy(&self.b[from..self.i]),
                    Cow::Borrowed,
                );
                path.push(segment);
            }
            if self.peek(0) == Some(b'.') {
                self.i += 1;
            } else {
                return path;
            }
        }
    }

    fn value_end(&mut self) -> usize {
        let mut depth = 0usize;
        let mut end = self.i;
        while let Some(c) = self.peek(0) {
            match c {
                b'"' => {
                    self.skip_string();
                    end = self.i;
                    continue;
                }
                b'{' | b'[' => depth += 1,
                b'}' | b']' => {
                    if depth == 0 {
                        break;
                    }
                    depth -= 1;
                }
                b'\n' | b',' if depth == 0 => break,
                b'#' | b'/' if self.at_comment() => {
                    if depth == 0 {
                        break;
                    }
                    self.skip_line();
                    continue;
                }
                b' ' | b'\t' | b'\r' => {
                    self.i += 1;
                    continue;
                }
                _ => {}
            }
            self.i += 1;
            end = self.i;
        }
        end
    }
}

fn fields(text: &str) -> Option<Vec<Field<'_>>> {
    let mut s = Scanner {
        text,
        b: text.as_bytes(),
        i: 0,
    };
    let mut out = Vec::new();
    while let Some(c) = s.peek(0) {
        match c {
            b' ' | b'\t' | b'\r' | b'\n' | b',' => s.i += 1,
            b'{' if out.is_empty() => return None,
            _ if s.at_comment() => s.skip_line(),
            _ => {
                let start = s.i;
                let path = s.key();
                while matches!(s.peek(0), Some(b' ' | b'\t')) {
                    s.i += 1;
                }
                if s.peek(0) == Some(b'+') {
                    s.i += 1;
                }
                if matches!(s.peek(0), Some(b'=' | b':')) {
                    s.i += 1;
                }
                while matches!(s.peek(0), Some(b' ' | b'\t')) {
                    s.i += 1;
                }
                let value_start = s.i;
                let value_end = s.value_end();
                if s.i == start {
                    s.i += 1;
                }
                out.push(Field {
                    start,
                    path,
                    value_start,
                    value_end,
                });
            }
        }
    }
    Some(out)
}

fn line_indent(text: &str, at: usize) -> &str {
    let line_start = text[..at].rfind('\n').map_or(0, |p| p + 1);
    &text[line_start..at]
}

fn push_indented(out: &mut String, rendered: &str, indent: &str) {
    if indent.trim().is_empty() && !indent.is_empty() {
        for (idx, line) in rendered.split('\n').enumerate() {
            if idx > 0 {
                out.push('\n');
                out.push_str(indent);
            }
            out.push_str(line);
        }
    } else {
        out.push_str(rendered);
    }
}

#[must_use]
pub fn set_server_value(text: &str, key: &str, rendered: &str) -> Option<String> {
    let fields = fields(text)?;
    if fields
        .iter()
        .any(|f| f.path.len() == 1 && f.path[0] == "server")
    {
        return None;
    }
    let is_desired = |p: &[Cow<'_, str>]| p.len() >= 2 && p[0] == "server" && p[1] == key;
    let last = fields
        .iter()
        .rposition(|f| f.path.len() == 2 && is_desired(&f.path));
    let mut out = text.to_owned();
    for (i, f) in fields.iter().enumerate().rev() {
        if !is_desired(&f.path) {
            continue;
        }
        if Some(i) == last {
            let indent = line_indent(text, f.start);
            let mut value = String::with_capacity(rendered.len());
            push_indented(&mut value, rendered, indent);
            out.replace_range(f.value_start..f.value_end, &value);
        } else {
            let mut end = f.value_end;
            while matches!(text.as_bytes().get(end), Some(b' ' | b'\t' | b',')) {
                end += 1;
            }
            out.replace_range(f.start..end, "");
        }
    }
    if last.is_none() {
        out.push_str("\nserver : {\n  ");
        out.push_str(key);
        out.push_str(" : ");
        push_indented(&mut out, rendered, "  ");
        out.push_str("\n}");
    }
    Some(out)
}

#[must_use]
pub(crate) fn set_server_values(text: &str, updates: &IndexMap<String, String>) -> Option<String> {
    let fields = fields(text)?;
    if fields
        .iter()
        .any(|f| f.path.len() == 1 && f.path[0] == "server")
    {
        return None;
    }
    let mut last_index: HashMap<&str, usize> = HashMap::with_capacity(updates.len());
    for (i, f) in fields.iter().enumerate() {
        if f.path.len() == 2
            && f.path[0] == "server"
            && let Some((key, _)) = updates.get_key_value(f.path[1].as_ref())
        {
            last_index.insert(key.as_str(), i);
        }
    }
    let mut out = String::with_capacity(text.len() + 256);
    let mut cursor = 0;
    for (i, f) in fields.iter().enumerate() {
        if f.path.len() >= 2
            && f.path[0] == "server"
            && let Some(rendered) = updates.get(f.path[1].as_ref())
        {
            if last_index.get(f.path[1].as_ref()) == Some(&i) {
                out.push_str(&text[cursor..f.value_start]);
                push_indented(&mut out, rendered, line_indent(text, f.start));
                cursor = f.value_end;
            } else {
                out.push_str(&text[cursor..f.start]);
                let mut end = f.value_end;
                while matches!(text.as_bytes().get(end), Some(b' ' | b'\t' | b',')) {
                    end += 1;
                }
                cursor = end;
            }
        }
    }
    out.push_str(&text[cursor..]);
    for (key, rendered) in updates {
        if !last_index.contains_key(key.as_str()) {
            out.push_str("\nserver : {\n  ");
            out.push_str(key);
            out.push_str(" : ");
            push_indented(&mut out, rendered, "  ");
            out.push_str("\n}");
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::set_server_value;

    const DOC: &str = "# Network\nserver.ip = \"0.0.0.0\" # default: \"0.0.0.0\"\nserver.port = 4567 # default: 4567 ; range: [1, 65535]\nserver.downloadConversions = {}\n # default: {} ; map\nserver.authMode = NONE # default: NONE\n";

    #[test]
    fn replaces_value_and_keeps_trailing_comment() {
        let out = set_server_value(DOC, "port", "4599").unwrap();
        assert!(out.contains("server.port = 4599 # default: 4567 ; range: [1, 65535]\n"));
        let out = set_server_value(DOC, "authMode", "\"UI_LOGIN\"").unwrap();
        assert!(out.contains("server.authMode = \"UI_LOGIN\" # default: NONE\n"));
    }

    #[test]
    fn replaces_object_and_keeps_standalone_comment() {
        let out =
            set_server_value(DOC, "downloadConversions", "{\n    \"default\" : {}\n}").unwrap();
        assert!(out.contains(
            "server.downloadConversions = {\n    \"default\" : {}\n}\n # default: {} ; map\n"
        ));
    }

    #[test]
    fn last_duplicate_wins_and_earlier_ones_go() {
        let doc = "server.port = 1 # a\nserver.port = 2 # b\n";
        assert_eq!(
            set_server_value(doc, "port", "3").unwrap(),
            "# a\nserver.port = 3 # b\n"
        );
    }

    #[test]
    fn missing_key_is_appended_as_object() {
        let out = set_server_value("server.ip = \"x\"\n", "port", "4599").unwrap();
        assert_eq!(out, "server.ip = \"x\"\n\nserver : {\n  port : 4599\n}");
    }

    #[test]
    fn block_style_is_not_edited() {
        assert!(set_server_value("server {\n  port = 1\n}\n", "port", "2").is_none());
    }

    #[test]
    fn batch_set_server_values_matches_sequential() {
        let doc = "server.port = 1 # a\nserver.port = 2 # b\nserver.ip = \"0.0.0.0\" # c\n";
        let mut updates = super::IndexMap::new();
        updates.insert("port".to_owned(), "4599".to_owned());
        updates.insert("ip".to_owned(), "\"127.0.0.1\"".to_owned());
        updates.insert("extra".to_owned(), "true".to_owned());
        let batch = super::set_server_values(doc, &updates).unwrap();
        let seq = set_server_value(doc, "port", "4599").unwrap();
        let seq = set_server_value(&seq, "ip", "\"127.0.0.1\"").unwrap();
        let seq = set_server_value(&seq, "extra", "true").unwrap();
        assert_eq!(batch, seq);
    }
}
