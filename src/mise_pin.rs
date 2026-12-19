use std::ops::Range;
use std::path::Path;
use toml_edit::{Document, Item, Value};

const MARKER: &str = "# Managed by Acme. Edit acme.modules.release_intent.changie.pin_version in the factory config (default: factory/factory.toml).";
const FILES: [&str; 2] = [".mise.toml", "mise.toml"];

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum PinForm {
    String,
    Table,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PinState {
    pub form: Option<PinForm>,
    pub value: Option<String>,
    pub marker: bool,
}

pub fn read_root(root: &Path) -> Result<(String, Vec<u8>), String> {
    let mut existing = Vec::new();
    for path in FILES {
        if let Some(bytes) =
            crate::render::read_regular(&root.join(path)).map_err(|error| error.to_string())?
        {
            existing.push((path.to_owned(), bytes));
        }
    }
    match existing.as_slice() {
        [(path, bytes)] => Ok((path.clone(), bytes.clone())),
        [] => Err("expected exactly one root mise.toml or .mise.toml".to_owned()),
        _ => Err("both root mise.toml and .mise.toml are present".to_owned()),
    }
}

pub fn observe(path: &str, bytes: &[u8]) -> Result<PinState, String> {
    let source = utf8(path, bytes)?;
    let document = parse(path, source)?;
    let pin = locate_pin(&document, path, source)?;
    let marker = pin
        .as_ref()
        .is_some_and(|pin| marker_is_at(source, pin.assignment.start));
    Ok(PinState {
        form: pin.as_ref().map(|pin| pin.form),
        value: pin.map(|pin| pin.value),
        marker,
    })
}

pub fn manage(path: &str, bytes: &[u8], configured: &str) -> Result<Vec<u8>, String> {
    let source = utf8(path, bytes)?;
    let document = parse(path, source)?;
    let Some(pin) = locate_pin(&document, path, source)? else {
        let inserted = insert_pin(path, source, &document, configured)?;
        let normalized = normalize_marker(path, &inserted)?;
        verify_pin(path, &normalized, configured)?;
        return Ok(normalized.into_bytes());
    };

    let mut edited = source.to_owned();
    if pin.value != configured {
        edited.replace_range(
            pin.value_span.clone(),
            &replace_quoted_value(path, source, &pin.value_span, configured)?,
        );
    }
    let normalized = normalize_marker(path, &edited)?;
    verify_pin(path, &normalized, configured)?;
    Ok(normalized.into_bytes())
}

pub fn relinquish(path: &str, bytes: &[u8]) -> Result<Vec<u8>, String> {
    let source = utf8(path, bytes)?;
    parse(path, source)?;
    Ok(remove_markers(source).into_bytes())
}

pub fn exact_pin(path: &str, bytes: &[u8]) -> Result<String, String> {
    let source = utf8(path, bytes)?;
    let document = parse(path, source)?;
    locate_pin(&document, path, source)?
        .map(|pin| pin.value)
        .ok_or_else(|| format!("{path} must define mise [tools].changie"))
}

struct LocatedPin {
    form: PinForm,
    value: String,
    value_span: Range<usize>,
    assignment: Range<usize>,
}

fn locate_pin(
    document: &Document<String>,
    path: &str,
    source: &str,
) -> Result<Option<LocatedPin>, String> {
    let Some(tools_item) = document.get("tools") else {
        return Ok(None);
    };
    let Some(tools) = tools_item.as_table() else {
        return Err(format!("{path} [tools] must be a regular table"));
    };
    let Some(changie) = tools.get("changie") else {
        return Ok(None);
    };
    let (form, version, assignment, value_span) = match changie {
        Item::Value(Value::String(version)) => (
            PinForm::String,
            version.value().as_str(),
            tools
                .key("changie")
                .and_then(toml_edit::Key::span)
                .ok_or_else(|| format!("{path} has no source span for mise [tools].changie"))?,
            version
                .span()
                .ok_or_else(|| format!("{path} has no source span for the Changie version"))?,
        ),
        Item::Value(Value::InlineTable(table)) => {
            let version = table.get("version").ok_or_else(|| {
                format!("{path} mise [tools].changie inline table needs a string version")
            })?;
            (
                PinForm::Table,
                version.as_str().ok_or_else(|| {
                    format!("{path} mise [tools].changie must contain a string version")
                })?,
                tools
                    .key("changie")
                    .and_then(toml_edit::Key::span)
                    .ok_or_else(|| format!("{path} has no source span for mise [tools].changie"))?,
                version
                    .span()
                    .ok_or_else(|| format!("{path} has no source span for the Changie version"))?,
            )
        }
        Item::Table(table) => {
            let version = table
                .get("version")
                .and_then(Item::as_value)
                .ok_or_else(|| {
                    format!("{path} mise [tools].changie table needs a string version")
                })?;
            let assignment = table
                .key("version")
                .and_then(toml_edit::Key::span)
                .ok_or_else(|| {
                    format!("{path} has no source span for mise [tools].changie.version")
                })?;
            (
                PinForm::Table,
                version.as_str().ok_or_else(|| {
                    format!("{path} mise [tools].changie must contain a string version")
                })?,
                assignment,
                version
                    .span()
                    .ok_or_else(|| format!("{path} has no source span for the Changie version"))?,
            )
        }
        _ => {
            return Err(format!(
                "{path} mise [tools].changie must be a string or table"
            ));
        }
    };
    if value_span.end > source.len() || assignment.end > source.len() {
        return Err(format!(
            "{path} has invalid source spans for the Changie pin"
        ));
    }
    Ok(Some(LocatedPin {
        form,
        value: version.to_owned(),
        value_span,
        assignment,
    }))
}

fn insert_pin(
    path: &str,
    source: &str,
    document: &Document<String>,
    configured: &str,
) -> Result<String, String> {
    let newline = line_ending(source);
    let final_newline = source.ends_with('\n');
    let Some(tools_item) = document.get("tools") else {
        let mut output = source.to_owned();
        if !source.is_empty() && !final_newline {
            output.push_str(newline);
        }
        output.push_str("[tools]");
        output.push_str(newline);
        output.push_str(MARKER);
        output.push_str(newline);
        output.push_str(&format!("changie = \"{configured}\""));
        if final_newline {
            output.push_str(newline);
        }
        return Ok(output);
    };
    let Some(tools) = tools_item.as_table() else {
        return Err(format!(
            "{path} cannot insert Changie into an inline or non-table tools value"
        ));
    };
    if tools.is_implicit() {
        return Err(format!(
            "{path} cannot insert Changie into an implicit [tools] table"
        ));
    }
    let header = tools
        .span()
        .ok_or_else(|| format!("{path} has no source span for the [tools] header"))?;
    let line_end = source[header.start..]
        .find('\n')
        .map(|offset| header.start + offset + 1);
    let Some(insert_at) = line_end else {
        let mut output = source.to_owned();
        output.push_str(newline);
        output.push_str(MARKER);
        output.push_str(newline);
        output.push_str(&format!("changie = \"{configured}\""));
        return Ok(output);
    };
    let mut output = source.to_owned();
    output.insert_str(
        insert_at,
        &format!("{MARKER}{newline}changie = \"{configured}\"{newline}"),
    );
    Ok(output)
}

fn replace_quoted_value(
    path: &str,
    source: &str,
    span: &Range<usize>,
    configured: &str,
) -> Result<String, String> {
    let token = source
        .get(span.clone())
        .ok_or_else(|| format!("{path} has an invalid Changie version span"))?;
    let quote = if token.starts_with("\"\"\"") || token.starts_with("'''") {
        3
    } else if token.starts_with('"') || token.starts_with('\'') {
        1
    } else {
        return Err(format!(
            "{path} Changie version is not a quoted TOML string"
        ));
    };
    if token.len() < quote * 2 || !token.ends_with(&token[..quote]) {
        return Err(format!("{path} Changie version has invalid TOML quotes"));
    }
    Ok(format!(
        "{}{configured}{}",
        &token[..quote],
        &token[token.len() - quote..]
    ))
}

fn normalize_marker(path: &str, source: &str) -> Result<String, String> {
    let document = parse(path, source)?;
    let pin = locate_pin(&document, path, source)?
        .ok_or_else(|| format!("{path} has no Changie pin after editing"))?;
    let target_line = line_start(source, pin.assignment.start);
    let lines = lines(source);
    let target_index = lines
        .iter()
        .position(|(start, end)| *start <= target_line && target_line < *end)
        .ok_or_else(|| format!("{path} has no assignment line for the Changie pin"))?;
    let indent = source[target_line..pin.assignment.start]
        .chars()
        .take_while(|character| matches!(character, ' ' | '\t'))
        .collect::<String>();
    let keep_marker = target_index.checked_sub(1).filter(|index| {
        let (start, end) = lines[*index];
        marker_line(
            &source[start..line_content_end(source, start, end)],
            &indent,
        )
    });
    let newline = line_ending(source);
    let mut output = String::with_capacity(source.len() + MARKER.len() + newline.len());
    for (index, (start, end)) in lines.iter().copied().enumerate() {
        if index == target_index && keep_marker.is_none() {
            output.push_str(&indent);
            output.push_str(MARKER);
            output.push_str(newline);
        }
        let content_end = line_content_end(source, start, end);
        if !is_marker_line(&source[start..content_end]) || keep_marker == Some(index) {
            output.push_str(&source[start..end]);
        }
    }
    Ok(output)
}

fn verify_pin(path: &str, source: &str, configured: &str) -> Result<(), String> {
    let state = observe(path, source.as_bytes())?;
    if state.value.as_deref() != Some(configured) || !state.marker {
        return Err(format!("{path} failed to apply the managed Changie pin"));
    }
    Ok(())
}

fn remove_markers(source: &str) -> String {
    lines(source)
        .into_iter()
        .filter_map(|(start, end)| {
            let content_end = line_content_end(source, start, end);
            (!is_marker_line(&source[start..content_end])).then(|| source[start..end].to_owned())
        })
        .collect()
}

fn marker_is_at(source: &str, assignment: usize) -> bool {
    let target_line = line_start(source, assignment);
    let lines = lines(source);
    let Some(target_index) = lines
        .iter()
        .position(|(start, end)| *start <= target_line && target_line < *end)
    else {
        return false;
    };
    let Some(previous_index) = target_index.checked_sub(1) else {
        return false;
    };
    let indent = source[target_line..assignment]
        .chars()
        .take_while(|character| matches!(character, ' ' | '\t'))
        .collect::<String>();
    let (start, end) = lines[previous_index];
    marker_line(
        &source[start..line_content_end(source, start, end)],
        &indent,
    )
}

fn marker_line(line: &str, indent: &str) -> bool {
    line.strip_prefix(indent) == Some(MARKER)
}

fn is_marker_line(line: &str) -> bool {
    let indent_len = line.len() - line.trim_start_matches([' ', '\t']).len();
    line.get(indent_len..) == Some(MARKER)
}

fn lines(source: &str) -> Vec<(usize, usize)> {
    let mut result = Vec::new();
    let mut start = 0;
    for (index, byte) in source.bytes().enumerate() {
        if byte == b'\n' {
            result.push((start, index + 1));
            start = index + 1;
        }
    }
    if start < source.len() {
        result.push((start, source.len()));
    }
    result
}

fn line_start(source: &str, offset: usize) -> usize {
    source[..offset].rfind('\n').map_or(0, |index| index + 1)
}

const fn line_content_end(source: &str, start: usize, end: usize) -> usize {
    if end > start && source.as_bytes()[end - 1] == b'\n' {
        if end - start > 1 && source.as_bytes()[end - 2] == b'\r' {
            end - 2
        } else {
            end - 1
        }
    } else {
        end
    }
}

fn line_ending(source: &str) -> &'static str {
    if source.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    }
}

fn utf8<'a>(path: &str, bytes: &'a [u8]) -> Result<&'a str, String> {
    std::str::from_utf8(bytes).map_err(|_| format!("{path} must contain valid UTF-8 TOML"))
}

fn parse(path: &str, source: &str) -> Result<Document<String>, String> {
    Document::parse(source.to_owned()).map_err(|_| format!("{path} must contain valid UTF-8 TOML"))
}

#[cfg(test)]
mod tests {
    use super::{MARKER, PinForm, exact_pin, manage, observe, relinquish};

    #[test]
    fn managed_pin_updates_values_and_marker_without_changing_other_bytes() {
        for (contents, expected, form) in [
            (
                "[tools]\r\njust = 'latest' # local\r\nchangie = 'latest' # note\r\n[other]\r\nx = 1\r\n",
                format!(
                    "[tools]\r\njust = 'latest' # local\r\n{MARKER}\r\nchangie = '1.28.0' # note\r\n[other]\r\nx = 1\r\n"
                ),
                PinForm::String,
            ),
            (
                "[tools]\nchangie = { version = \"latest\", os = [\"linux\"] }\n",
                format!(
                    "[tools]\n{MARKER}\nchangie = {{ version = \"1.28.0\", os = [\"linux\"] }}\n"
                ),
                PinForm::Table,
            ),
            (
                "[tools.changie]\nversion = 'latest' # local\nsource = \"aqua\"\n",
                format!(
                    "[tools.changie]\n{MARKER}\nversion = '1.28.0' # local\nsource = \"aqua\"\n"
                ),
                PinForm::Table,
            ),
        ] {
            let actual = manage("mise.toml", contents.as_bytes(), "1.28.0").unwrap();
            assert_eq!(String::from_utf8(actual.clone()).unwrap(), expected);
            let state = observe("mise.toml", &actual).unwrap();
            assert_eq!(state.form, Some(form));
            assert_eq!(state.value.as_deref(), Some("1.28.0"));
            assert!(state.marker);
            assert_eq!(manage("mise.toml", &actual, "1.28.0").unwrap(), actual);
        }
    }

    #[test]
    fn managed_pin_inserts_only_in_supported_root_tools_forms() {
        let cases = [
            (
                "just = \"latest\"\n",
                format!("just = \"latest\"\n[tools]\n{MARKER}\nchangie = \"1.28.0\"\n"),
            ),
            (
                "[tools]\njust = \"latest\"\n",
                format!("[tools]\n{MARKER}\nchangie = \"1.28.0\"\njust = \"latest\"\n"),
            ),
            (
                "[tools]",
                format!("[tools]\n{MARKER}\nchangie = \"1.28.0\""),
            ),
        ];
        for (contents, expected) in cases {
            assert_eq!(
                String::from_utf8(manage("mise.toml", contents.as_bytes(), "1.28.0").unwrap())
                    .unwrap(),
                expected
            );
        }
        assert!(manage("mise.toml", b"[tools.other]\nfoo = \"x\"\n", "1.28.0").is_err());
        assert!(manage("mise.toml", b"tools = {}\n", "1.28.0").is_err());
    }

    #[test]
    fn managed_pin_rejects_unsupported_versions_and_relinquishes_only_exact_markers() {
        assert!(
            manage(
                "mise.toml",
                b"[tools]\nchangie = { os = [\"linux\"] }\n",
                "1.28.0"
            )
            .is_err()
        );
        assert!(exact_pin("mise.toml", b"[tools]\nchangie = \"latest\"\n").is_ok());
        let source = format!("[tools]\n{MARKER}\njust = \"latest\"\n");
        let actual = relinquish("mise.toml", source.as_bytes()).unwrap();
        assert_eq!(
            String::from_utf8(actual).unwrap(),
            "[tools]\njust = \"latest\"\n"
        );
    }
}
