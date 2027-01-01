use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

const MAX_DEPTH: usize = 128;

#[derive(Clone, Debug)]
pub(super) struct Node {
    pub span: Range<usize>,
    pub value: Value,
    pub properties: Vec<Property>,
}

#[derive(Clone, Debug)]
pub(super) struct Property {
    pub name: String,
    pub key_span: Range<usize>,
    pub value: Node,
    pub comma: Option<usize>,
}

#[derive(Clone, Debug)]
pub(super) struct Comment {
    pub(super) span: Range<usize>,
    pub(super) text: String,
}

fn newline(text: &str) -> &'static str {
    text.find('\n').map_or("\n", |index| {
        if index > 0 && text.as_bytes()[index - 1] == b'\r' {
            "\r\n"
        } else {
            "\n"
        }
    })
}

#[derive(Debug)]
struct Parser<'a> {
    text: &'a str,
    index: usize,
    comments: Vec<Comment>,
    jsonc: bool,
}

pub(super) fn parse(text: &str, jsonc: bool) -> Result<(Node, Vec<Comment>), String> {
    let mut parser = Parser {
        text,
        index: 0,
        comments: Vec::new(),
        jsonc,
    };
    parser.trivia()?;
    let root = parser.value(0)?;
    parser.trivia()?;
    if parser.index != text.len() {
        return Err("unexpected content after JSON value".into());
    }
    Ok((root, parser.comments))
}

impl Parser<'_> {
    fn trivia(&mut self) -> Result<(), String> {
        loop {
            while self
                .text
                .as_bytes()
                .get(self.index)
                .is_some_and(|byte| matches!(byte, b' ' | b'\t' | b'\n' | b'\r'))
            {
                self.index += 1;
            }
            if self.text.as_bytes().get(self.index) != Some(&b'/') {
                return Ok(());
            }
            let bytes = self.text.as_bytes();
            match bytes.get(self.index + 1) {
                Some(b'/') if self.jsonc => {
                    let start = self.index;
                    self.index += 2;
                    while bytes
                        .get(self.index)
                        .is_some_and(|byte| !matches!(byte, b'\n' | b'\r'))
                    {
                        self.index += 1;
                    }
                    self.comments.push(Comment {
                        span: start..self.index,
                        text: self.text[start + 2..self.index].to_owned(),
                    });
                }
                Some(b'*') if self.jsonc => {
                    let start = self.index;
                    self.index += 2;
                    let Some(end) = self.text[self.index..].find("*/") else {
                        return Err("unterminated JSONC block comment".into());
                    };
                    self.index += end + 2;
                    self.comments.push(Comment {
                        span: start..self.index,
                        text: self.text[start + 2..self.index - 2].to_owned(),
                    });
                }
                _ => return Err("comments are not allowed in strict JSON".into()),
            }
        }
    }

    fn value(&mut self, depth: usize) -> Result<Node, String> {
        if depth > MAX_DEPTH {
            return Err("JSON nesting exceeds the supported depth".into());
        }
        self.trivia()?;
        let start = self.index;
        let Some(byte) = self.text.as_bytes().get(self.index).copied() else {
            return Err("expected JSON value".into());
        };
        match byte {
            b'{' => self.object(depth),
            b'[' => self.array(depth),
            b'"' => {
                let string = self.string()?;
                Ok(Node {
                    span: start..self.index,
                    value: Value::String(string),
                    properties: Vec::new(),
                })
            }
            b't' => self.literal("true", Value::Bool(true)),
            b'f' => self.literal("false", Value::Bool(false)),
            b'n' => self.literal("null", Value::Null),
            b'-' | b'0'..=b'9' => self.number(),
            _ => Err("expected JSON value".into()),
        }
    }

    fn object(&mut self, depth: usize) -> Result<Node, String> {
        let start = self.index;
        self.index += 1;
        self.trivia()?;
        let mut properties = Vec::new();
        let mut names = BTreeSet::new();
        if self.take(b'}') {
            return Ok(Node {
                span: start..self.index,
                value: Value::Object(BTreeMap::new().into_iter().collect()),
                properties,
            });
        }
        loop {
            self.trivia()?;
            let key_start = self.index;
            let name = self.string()?;
            let key_span = key_start..self.index;
            if !names.insert(name.clone()) {
                return Err("duplicate JSON object key".into());
            }
            self.trivia()?;
            self.expect(b':')?;
            let value = self.value(depth + 1)?;
            properties.push(Property {
                name,
                key_span,
                value,
                comma: None,
            });
            self.trivia()?;
            if self.take(b'}') {
                break;
            }
            self.expect(b',')?;
            let comma = self.index - 1;
            properties.last_mut().expect("object has a property").comma = Some(comma);
            self.trivia()?;
            if self.take(b'}') {
                if !self.jsonc {
                    return Err("trailing commas are not allowed in strict JSON".into());
                }
                break;
            }
        }
        let value = properties
            .iter()
            .map(|property| (property.name.clone(), property.value.value.clone()))
            .collect();
        Ok(Node {
            span: start..self.index,
            value: Value::Object(value),
            properties,
        })
    }

    fn array(&mut self, depth: usize) -> Result<Node, String> {
        let start = self.index;
        self.index += 1;
        self.trivia()?;
        let mut items: Vec<Node> = Vec::new();
        if self.take(b']') {
            return Ok(Node {
                span: start..self.index,
                value: Value::Array(Vec::new()),
                properties: Vec::new(),
            });
        }
        loop {
            items.push(self.value(depth + 1)?);
            self.trivia()?;
            if self.take(b']') {
                break;
            }
            self.expect(b',')?;
            self.trivia()?;
            if self.take(b']') {
                if !self.jsonc {
                    return Err("trailing commas are not allowed in strict JSON".into());
                }
                break;
            }
        }
        Ok(Node {
            span: start..self.index,
            value: Value::Array(items.iter().map(|item| item.value.clone()).collect()),
            properties: Vec::new(),
        })
    }

    fn string(&mut self) -> Result<String, String> {
        let start = self.index;
        self.expect(b'"')?;
        let bytes = self.text.as_bytes();
        while let Some(byte) = bytes.get(self.index).copied() {
            match byte {
                b'"' => {
                    self.index += 1;
                    return serde_json::from_str(&self.text[start..self.index])
                        .map_err(|_| "invalid JSON string".into());
                }
                b'\\' => self.index = (self.index + 2).min(bytes.len()),
                0..=0x1f => return Err("control character in JSON string".into()),
                _ => self.index += 1,
            }
        }
        Err("unterminated JSON string".into())
    }

    fn literal(&mut self, literal: &str, value: Value) -> Result<Node, String> {
        let start = self.index;
        let end = start + literal.len();
        if self.text.get(start..end) != Some(literal) {
            return Err("invalid JSON value".into());
        }
        self.index = end;
        Ok(Node {
            span: start..end,
            value,
            properties: Vec::new(),
        })
    }

    fn number(&mut self) -> Result<Node, String> {
        let start = self.index;
        let bytes = self.text.as_bytes();
        while bytes.get(self.index).is_some_and(|byte| {
            !byte.is_ascii_whitespace() && !matches!(*byte, b',' | b']' | b'}' | b'/')
        }) {
            self.index += 1;
        }
        let token = &self.text[start..self.index];
        let value: Value =
            serde_json::from_str(token).map_err(|_| "invalid JSON number".to_owned())?;
        Ok(Node {
            span: start..self.index,
            value,
            properties: Vec::new(),
        })
    }

    fn expect(&mut self, byte: u8) -> Result<(), String> {
        if self.take(byte) {
            Ok(())
        } else {
            Err("invalid JSON structure".into())
        }
    }

    fn take(&mut self, byte: u8) -> bool {
        if self.text.as_bytes().get(self.index) == Some(&byte) {
            self.index += 1;
            true
        } else {
            false
        }
    }
}

fn target<'a>(root: &'a Node, key: &[String]) -> Option<(&'a Node, &'a Range<usize>)> {
    let mut node = root;
    let mut span = None;
    for segment in key {
        let property = node.properties.iter().find(|item| item.name == *segment)?;
        node = &property.value;
        span = Some((node, &property.key_span));
    }
    span
}

fn target_key<'a>(root: &'a Node, key: &[String]) -> Option<&'a Range<usize>> {
    target(root, key).map(|(_, key)| key)
}

fn marker_lines(text: &str, comments: &[Comment], marker: &str) -> Vec<Range<usize>> {
    comments
        .iter()
        .filter_map(|comment| {
            let line_start = text[..comment.span.start].rfind('\n').map_or(0, |i| i + 1);
            let line_end = text[comment.span.end..]
                .find('\n')
                .map_or(text.len(), |i| comment.span.end + i);
            let line = &text[line_start..line_end];
            let prefix = &text[line_start..comment.span.start];
            let suffix = &text[comment.span.end..line_end];
            (comment.text == marker
                && prefix.trim_matches([' ', '\t', '\r']).is_empty()
                && suffix.trim_matches([' ', '\t', '\r']).is_empty()
                && line.trim_matches([' ', '\t', '\r']) == format!("//{marker}"))
            .then(|| {
                let end = if text.as_bytes().get(line_end) == Some(&b'\n') {
                    line_end + 1
                } else {
                    line_end
                };
                line_start..end
            })
        })
        .collect()
}

pub(super) fn marked(text: &str, key: &[String], marker: &str) -> Result<bool, String> {
    let (root, comments) = parse(text, true)?;
    let Some(key_span) = target_key(&root, key) else {
        return Ok(false);
    };
    let key_line = text[..key_span.start].rfind('\n').map_or(0, |i| i + 1);
    let marker_line = text[..key_line.saturating_sub(1)]
        .rfind('\n')
        .map_or(0, |i| i + 1);
    Ok(marker_lines(text, &comments, marker)
        .iter()
        .any(|range| range.start == marker_line))
}

fn normalize_marker(
    text: &str,
    key: &[String],
    marker: &str,
    manage: bool,
) -> Result<String, String> {
    let (root, comments) = parse(text, true)?;
    let target_key = target_key(&root, key);
    if manage && target_key.is_none() {
        return Err("no assignment for JSONC guidance marker".into());
    }
    let target_line = target_key.map(|span| text[..span.start].rfind('\n').map_or(0, |i| i + 1));
    let markers = marker_lines(text, &comments, marker);
    let attached: Vec<_> = target_line
        .into_iter()
        .flat_map(|line| {
            markers.iter().filter(move |range| {
                let next_start = text[..range.end].rfind('\n').map_or(0, |i| i + 1);
                next_start == line
            })
        })
        .cloned()
        .collect();
    let mut output = text.to_owned();
    let keep = manage.then(|| attached.first()).flatten();
    for range in attached.iter().rev() {
        if Some(range) != keep {
            output.replace_range(range.clone(), "");
        }
    }
    if manage && attached.is_empty() {
        let key_span = target_key.expect("managed marker has a target");
        let line = text[..key_span.start].rfind('\n').map_or(0, |i| i + 1);
        let prefix = &text[line..key_span.start];
        if !prefix.chars().all(|ch| matches!(ch, ' ' | '\t')) {
            return Err("cannot place a standalone marker above a key that shares a line; use a multiline JSONC object".into());
        }
        let ending = newline(text);
        let indent = prefix;
        output.insert_str(line, &format!("{indent}//{marker}{ending}"));
    }
    Ok(output)
}

fn insert(
    text: &str,
    parent: &Node,
    remaining: &[String],
    value: &Value,
) -> Result<String, String> {
    let Value::Object(_) = parent.value else {
        return Err("cannot insert below a non-object JSON value".into());
    };
    let mut nested = value.clone();
    for name in remaining.iter().skip(1).rev() {
        nested = Value::Object(std::iter::once((name.clone(), nested)).collect());
    }
    let name = remaining.first().ok_or("empty JSON key path")?;
    let encoded = serde_json::to_string(name).map_err(|error| error.to_string())?;
    let close = parent.span.end - 1;
    let has_properties = !parent.properties.is_empty();
    let nl = newline(text);
    let open_line = text[..parent.span.start].rfind('\n').map_or(0, |i| i + 1);
    let open_prefix = &text[open_line..parent.span.start];
    let close_line = text[..close].rfind('\n').map_or(0, |i| i + 1);
    let close_prefix = &text[close_line..close];
    let parent_indent = if close_prefix.chars().all(|ch| matches!(ch, ' ' | '\t')) {
        close_prefix
    } else {
        let length = open_prefix
            .chars()
            .take_while(|ch| matches!(ch, ' ' | '\t'))
            .map(char::len_utf8)
            .sum();
        &open_prefix[..length]
    };
    let indent = format!("{parent_indent}  ");
    let rendered = serde_json::to_string_pretty(&nested).map_err(|error| error.to_string())?;
    let rendered = rendered.replace('\n', &format!("{nl}{indent}"));
    let entry = format!("{indent}{encoded}: {rendered}");
    let insertion = format!("{nl}{entry}{nl}{parent_indent}");
    let mut output = text.to_owned();
    output.insert_str(close, &insertion);
    if has_properties {
        let last = parent.properties.last().expect("nonempty object");
        if last.comma.is_none() {
            output.insert(last.value.span.end, ',');
        }
    }
    Ok(output)
}

pub(super) fn lookup<'a>(root: &'a Node, key: &[String]) -> Option<&'a Node> {
    let mut node = root;
    for segment in key {
        node = &node.properties.iter().find(|p| p.name == *segment)?.value;
    }
    Some(node)
}

pub(super) fn edit(
    text: &str,
    key: &[String],
    value: Option<&Value>,
    format: &str,
    marker: &str,
    old_marker: &str,
    old_jsonc: bool,
) -> Result<String, String> {
    let mut base = text.to_owned();
    if old_jsonc && format == "json" {
        let (root, comments) = parse(&base, true)?;
        let _ = root;
        for range in marker_lines(&base, &comments, old_marker).into_iter().rev() {
            base.replace_range(range, "");
        }
    }
    let jsonc = format == "jsonc";
    let (root, _) = parse(&base, jsonc)?;
    if let Some(value) = value {
        if let Some(node) = lookup(&root, key) {
            if node.value != *value {
                if node.value.is_object() != value.is_object() {
                    return Err("table/non-table conflict".into());
                }
                base.replace_range(
                    node.span.clone(),
                    &serde_json::to_string(value).map_err(|e| e.to_string())?,
                );
            }
        } else {
            let mut parent = &root;
            let mut parent_index = 0;
            for (index, segment) in key.iter().enumerate() {
                if let Some(child) = parent.properties.iter().find(|p| p.name == *segment) {
                    parent = &child.value;
                    parent_index = index + 1;
                } else {
                    break;
                }
            }
            base = insert(&base, parent, &key[parent_index..], value)?;
        }
        if jsonc {
            base = normalize_marker(&base, key, marker, true)?;
        }
    } else if jsonc {
        base = normalize_marker(&base, key, marker, false)?;
    }
    let (candidate, _) = parse(&base, jsonc)?;
    if let Some(value) = value
        && lookup(&candidate, key).map(|node| &node.value) != Some(value)
    {
        return Err("JSON edit did not read back as configured".into());
    }
    Ok(base)
}

pub(super) fn remove_orphans<'a>(
    text: &str,
    keys: impl Iterator<Item = &'a [String]>,
    marker: &str,
) -> Result<String, String> {
    let (_, comments) = parse(text, true)?;
    let mut keep = BTreeSet::new();
    for key in keys {
        if marked(text, key, marker)? {
            let (root, _) = parse(text, true)?;
            if let Some(span) = target_key(&root, key) {
                let line = text[..span.start].rfind('\n').map_or(0, |i| i + 1);
                let marker_line = text[..line.saturating_sub(1)]
                    .rfind('\n')
                    .map_or(0, |i| i + 1);
                keep.insert(marker_line);
            }
        }
    }
    let ranges = marker_lines(text, &comments, marker);
    let mut output = text.to_owned();
    for range in ranges.iter().rev() {
        if !keep.contains(&range.start) {
            output.replace_range(range.clone(), "");
        }
    }
    Ok(output)
}

pub(super) fn marker_offset(text: &str, key: &[String]) -> Result<Option<usize>, String> {
    let (root, _) = parse(text, true)?;
    Ok(target_key(&root, key).map(|span| text[..span.start].rfind('\n').map_or(0, |i| i + 1)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn path(parts: &[&str]) -> Vec<String> {
        parts.iter().map(|part| (*part).to_owned()).collect()
    }

    const MARKER: &str = " Managed by Acme. Edit the matching [[acme.settings]] entry in the factory config (default: factory/factory.toml).";

    #[test]
    fn parses_strict_json_and_jsonc_without_treating_comment_tokens_in_strings_as_comments() {
        let strict = r#"{"url":"https://host/path//part","text":"/* value */"}"#;
        assert!(parse(strict, false).is_ok());
        assert!(parse("{\"x\":1 // note\n}", false).is_err());
        assert!(parse("{\"x\":1}\u{000b}", false).is_err());
        assert!(parse("{\"x\":1}\u{000c}", false).is_err());
        assert!(parse("{\"x\":9223372036854775808}", false).is_ok());
        assert!(parse("{\"x\":1 // note\n}", true).is_ok());
    }

    #[test]
    fn rejects_duplicate_keys_at_any_depth() {
        for input in [
            r#"{"x":1,"x":2}"#,
            r#"{"outer":{"same":1,"same":2}}"#,
            r#"{"items":[{"same":1,"same":2}]}"#,
        ] {
            assert!(parse(input, false).is_err(), "{input}");
            assert!(parse(input, true).is_err(), "{input}");
        }
    }

    #[test]
    fn preserves_comments_around_a_replaced_value() {
        let key = path(&["settings", "level"]);
        let text = "{\n  \"settings\": {\n    // before value\n    \"level\": 1 /* after value */,\n    \"keep\": true\n  }\n}\n";
        let next = edit(text, &key, Some(&json!(2)), "jsonc", MARKER, MARKER, false).unwrap();
        assert!(next.contains("// before value"));
        assert!(next.contains("\"level\": 2 /* after value */"));
        assert!(next.contains("\"keep\": true"));
    }

    #[test]
    fn refuses_marker_placement_on_a_shared_or_minified_property_line() {
        for text in [r#"{"a":1,"b":2}"#, "{\n  \"a\": 1, \"b\": 2\n}\n"] {
            assert!(
                edit(
                    text,
                    &path(&["b"]),
                    Some(&json!(3)),
                    "jsonc",
                    MARKER,
                    MARKER,
                    false,
                )
                .is_err()
            );
        }
    }

    #[test]
    fn inserts_missing_nested_keys_without_repeating_the_first_segment() {
        let text = "{\n  \"settings\": {}\n}\n";
        let output = edit(
            text,
            &path(&["settings", "tools", "just"]),
            Some(&json!("1.2.3")),
            "json",
            MARKER,
            MARKER,
            false,
        )
        .unwrap();
        let parsed: Value = serde_json::from_str(&output).unwrap();
        assert_eq!(parsed["settings"]["tools"]["just"], "1.2.3");
        assert!(parsed["settings"].get("settings").is_none());
    }

    #[test]
    fn inserts_after_existing_properties_with_valid_json_and_byte_preservation() {
        let text = "{\n  \"settings\": {\"keep\": 1},\n  \"outside\": true\n}\n";
        let output = edit(
            text,
            &path(&["settings", "new"]),
            Some(&json!(2)),
            "json",
            MARKER,
            MARKER,
            false,
        )
        .unwrap();
        let parsed: Value = serde_json::from_str(&output).unwrap();
        assert_eq!(parsed["settings"]["keep"], 1);
        assert_eq!(parsed["settings"]["new"], 2);
        assert!(output.contains("\"outside\": true"));
    }

    #[test]
    fn keeps_the_first_line_ending_when_it_inserts_a_jsonc_marker() {
        let text = "{\r\n  \"value\": 1,\n  \"other\": 2\r\n}\n";
        let output = edit(
            text,
            &path(&["value"]),
            Some(&json!(3)),
            "jsonc",
            MARKER,
            MARKER,
            false,
        )
        .unwrap();
        assert!(output.contains(&format!("  //{MARKER}\r\n  \"value\": 3")));
        assert!(output.contains("\n  \"other\": 2\r\n"));
    }

    #[test]
    fn rejects_excessive_nesting() {
        let text = format!(
            "{}0{}",
            "[".repeat(MAX_DEPTH + 1),
            "]".repeat(MAX_DEPTH + 1)
        );
        assert!(parse(&text, false).is_err());
    }

    #[test]
    fn exact_markers_ignore_string_and_block_comment_contents() {
        let text =
            format!("{{\n  \"label\": \"//{MARKER}\",\n  /* //{MARKER} */\n  \"value\": 1\n}}\n");
        let cleaned = remove_orphans(&text, std::iter::empty(), MARKER).unwrap();
        assert_eq!(cleaned, text);
    }
}
