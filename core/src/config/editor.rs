struct Field {
    start: usize,
    path: Vec<String>,
    value_start: usize,
    value_end: usize,
}

struct Scanner<'a> {
    b: &'a [u8],
    i: usize,
}

impl Scanner<'_> {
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

    fn key(&mut self) -> Vec<String> {
        let mut path = Vec::new();
        loop {
            if self.peek(0) == Some(b'"') {
                let from = self.i;
                self.skip_string();
                let raw = String::from_utf8_lossy(&self.b[from..self.i]).into_owned();
                path.push(serde_json::from_str::<String>(&raw).unwrap_or(raw));
            } else {
                let from = self.i;
                while let Some(c) = self.peek(0) {
                    if matches!(
                        c,
                        b' ' | b'\t' | b'.' | b'=' | b':' | b'{' | b'"' | b'\n' | b'\r' | b'+'
                    ) {
                        break;
                    }
                    self.i += 1;
                }
                path.push(String::from_utf8_lossy(&self.b[from..self.i]).into_owned());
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

fn fields(text: &str) -> Option<Vec<Field>> {
    let mut s = Scanner {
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

#[must_use]
pub fn set_server_value(text: &str, key: &str, rendered: &str) -> Option<String> {
    let fields = fields(text)?;
    if fields
        .iter()
        .any(|f| f.path.len() == 1 && f.path[0] == "server")
    {
        return None;
    }
    let is_desired = |p: &[String]| p.len() >= 2 && p[0] == "server" && p[1] == key;
    let last = fields
        .iter()
        .rposition(|f| f.path.len() == 2 && is_desired(&f.path));
    let mut out = text.to_string();
    for (i, f) in fields.iter().enumerate().rev() {
        if !is_desired(&f.path) {
            continue;
        }
        if Some(i) == last {
            let indent = line_indent(text, f.start);
            let value = if indent.trim().is_empty() && !indent.is_empty() {
                rendered.replace('\n', &format!("\n{indent}"))
            } else {
                rendered.to_string()
            };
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
        out = out + "\nserver : {\n  " + key + " : " + &rendered.replace('\n', "\n  ") + "\n}";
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
}
