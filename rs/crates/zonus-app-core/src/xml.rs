//! Just enough XML to read a ReaPack index: elements, attributes in double or single quotes, the
//! five entities and numeric character references, and the text between tags (its `<source>` URLs).
//! No CDATA, namespaces or DTDs -- those files have none, and a general parser is not an agreed
//! dependency.

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Element {
    pub name: String,
    pub attrs: Vec<(String, String)>,
    pub children: Vec<Element>,
    /// The text directly inside it, unescaped (its children's not included).
    pub text: String,
}

impl Element {
    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }
}

fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let Some(end) = rest.find(';') else {
            break;
        };
        let ent = &rest[1..end];
        let ch = match ent {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ if ent.starts_with("#x") || ent.starts_with("#X") => {
                u32::from_str_radix(&ent[2..], 16)
                    .ok()
                    .and_then(char::from_u32)
            }
            _ if ent.starts_with('#') => ent[1..].parse().ok().and_then(char::from_u32),
            _ => None,
        };
        match ch {
            Some(c) => {
                out.push(c);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// The top-level elements of `text`, each with its children; anything unreadable ends the list.
pub fn elements(text: &str) -> Vec<Element> {
    let mut stack: Vec<Element> = vec![Element::default()];
    let mut rest = text;
    while let Some(i) = rest.find('<') {
        let between = &rest[..i];
        if !between.trim().is_empty() {
            stack.last_mut().unwrap().text.push_str(&unescape(between));
        }
        rest = &rest[i + 1..];
        if rest.starts_with('?') || rest.starts_with('!') {
            // A declaration or a comment: skip to its end.
            let end = if rest.starts_with("!--") {
                rest.find("-->").map(|e| e + 3)
            } else {
                rest.find('>').map(|e| e + 1)
            };
            let Some(end) = end else { break };
            rest = &rest[end..];
            continue;
        }
        let Some(end) = rest.find('>') else { break };
        let tag = &rest[..end];
        rest = &rest[end + 1..];
        if let Some(name) = tag.strip_prefix('/') {
            if stack.len() > 1 && stack.last().is_some_and(|e| e.name == name.trim()) {
                let done = stack.pop().unwrap();
                stack.last_mut().unwrap().children.push(done);
            }
            continue;
        }
        let self_closing = tag.trim_end().ends_with('/');
        let tag = tag.trim_end().trim_end_matches('/');
        let name_end = tag.find(char::is_whitespace).unwrap_or(tag.len());
        let mut e = Element {
            name: tag[..name_end].to_string(),
            ..Element::default()
        };
        let mut a = &tag[name_end..];
        loop {
            a = a.trim_start();
            let Some(eq) = a.find('=') else { break };
            let key = a[..eq].trim().to_string();
            a = a[eq + 1..].trim_start();
            let Some(q) = a.chars().next().filter(|c| *c == '"' || *c == '\'') else {
                break;
            };
            let Some(close) = a[1..].find(q) else { break };
            e.attrs.push((key, unescape(&a[1..1 + close])));
            a = &a[close + 2..];
        }
        if self_closing {
            stack.last_mut().unwrap().children.push(e);
        } else {
            stack.push(e);
        }
    }
    while stack.len() > 1 {
        let done = stack.pop().unwrap();
        stack.last_mut().unwrap().children.push(done);
    }
    stack.pop().map(|r| r.children).unwrap_or_default()
}
