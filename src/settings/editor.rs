//! Edit TOML values at their source positions to preserve unrelated bytes.
use std::ops::Range;

use toml_edit::{Document, Item, Key, Table, TableLike};

fn parse(text: &str) -> Result<Document<&str>, String> {
    Document::parse(text).map_err(|e| format!("invalid TOML: {e}"))
}

fn span(item: &Item) -> Result<Range<usize>, String> {
    item.span().ok_or_else(|| "missing TOML source span".into())
}

fn line_start(text: &str, offset: usize) -> usize {
    text[..offset].rfind('\n').map_or(0, |i| i + 1)
}

fn line_end(text: &str, offset: usize) -> usize {
    text[offset..]
        .find('\n')
        .map_or(text.len(), |i| offset + i + 1)
}

fn newline(text: &str) -> &'static str {
    if text
        .split_once('\n')
        .is_some_and(|(line, _)| line.ends_with('\r'))
    {
        "\r\n"
    } else {
        "\n"
    }
}

fn dotted(key: &[String]) -> String {
    key.iter()
        .map(|k| Key::new(k).to_string())
        .collect::<Vec<_>>()
        .join(".")
}

// Inline keys share one assignment. A dotted key can start on a different line from its first segment.
fn anchor(doc: &Document<&str>, key: &[String]) -> Result<Option<usize>, String> {
    if key.is_empty() {
        return Err("empty setting path".into());
    }
    let mut item = doc.as_item();
    let mut assignment = None;
    for name in key {
        let Some(child) = item.get(name) else {
            return Ok(None);
        };
        if let Some(table) = item.as_table() {
            assignment = table.key(name).and_then(Key::span).map(|r| r.start);
        }
        item = child;
    }
    if item.is_table() {
        return Ok(Some(span(item)?.start));
    }
    Ok(assignment)
}

fn indent(line: &str) -> &str {
    &line[..line.len() - line.trim_start_matches([' ', '\t']).len()]
}

/// Compare positions in one snapshot to reject claims that share an inline assignment.
pub(super) fn marker_offset(text: &str, key: &[String]) -> Result<Option<usize>, String> {
    Ok(anchor(&parse(text)?, key)?.map(|offset| line_start(text, offset)))
}

pub(super) fn marked(text: &str, key: &[String], marker: &str) -> Result<bool, String> {
    let Some(start) = marker_offset(text, key)? else {
        return Ok(false);
    };
    Ok(text[..start]
        .lines()
        .next_back()
        .and_then(|line| line.strip_prefix(indent(&text[start..])))
        == Some(marker))
}

fn value_spans(item: &Item, ranges: &mut Vec<Range<usize>>) -> Result<(), String> {
    match item {
        Item::Value(_) => ranges.push(span(item)?),
        Item::Table(t) => {
            for (_, child) in t {
                value_spans(child, ranges)?;
            }
        }
        Item::ArrayOfTables(tables) => {
            for t in tables {
                for (_, child) in t {
                    value_spans(child, ranges)?;
                }
            }
        }
        Item::None => {}
    }
    Ok(())
}

pub(super) fn remove_orphans<'a>(
    text: &str,
    keys: impl Iterator<Item = &'a [String]>,
    marker: &str,
) -> Result<String, String> {
    let doc = parse(text)?;
    let mut anchors = std::collections::BTreeSet::new();
    for key in keys {
        if let Some(offset) = anchor(&doc, key)? {
            anchors.insert(line_start(text, offset));
        }
    }
    let mut spans = Vec::new();
    value_spans(doc.as_item(), &mut spans)?;
    let mut start = 0;
    let mut output = String::new();
    for line in text.split_inclusive('\n') {
        let end = start + line.len();
        if line
            .lines()
            .next()
            .unwrap_or_default()
            .trim_start_matches([' ', '\t'])
            != marker
            || anchors.contains(&end)
            || spans.iter().any(|span| span.contains(&start))
        {
            output.push_str(line);
        }
        start = end;
    }
    Ok(output)
}

fn normalize_marker(
    text: &str,
    key: &[String],
    marker: &str,
    manage: bool,
) -> Result<String, String> {
    let doc = parse(text)?;
    let target = anchor(&doc, key)?.map(|i| line_start(text, i));
    if manage && target.is_none() {
        return Err("no assignment for guidance marker".into());
    }
    // A standalone-looking line inside a multiline string is data.
    let mut values = Vec::new();
    value_spans(doc.as_item(), &mut values)?;
    let mut output = String::new();
    let mut start = 0;
    let mut pending = "";
    let legacy_marker = marker
        .strip_prefix("# Managed by Acme. The ")
        .and_then(|rest| rest.strip_suffix(" release-intent integration requires this version."))
        .map(|tool| format!(
            "# Managed by Acme. Edit acme.modules.release_intent.settings.{tool} in the factory config (default: factory/factory.toml)."
        ));
    for line in text.split_inclusive('\n') {
        let content = line.lines().next().unwrap_or_default();
        let trimmed = content.trim_start_matches([' ', '\t']);
        let is_marker = (trimmed == marker || legacy_marker.as_deref() == Some(trimmed))
            && !values.iter().any(|v| v.contains(&start));
        if is_marker {
            pending = line;
        } else {
            if Some(start) == target {
                if manage {
                    let prefix = indent(line);
                    if pending.strip_prefix(prefix).and_then(|s| s.lines().next()) == Some(marker) {
                        output.push_str(pending);
                    } else {
                        output.push_str(prefix);
                        output.push_str(marker);
                        output.push_str(newline(text));
                    }
                }
            } else if marker.contains("[[acme.settings]]")
                && !content.trim_start().starts_with('#')
                && !content.trim().is_empty()
            {
                // Other project claims use the same marker.
                output.push_str(pending);
            }
            pending = "";
            output.push_str(line);
        }
        start += line.len();
    }
    Ok(output)
}

/// Add a missing string field to a version pin. Change a string pin into an inline table.
pub(super) fn add_missing_field(
    text: &str,
    key: &[String],
    name: &str,
    value: &str,
) -> Result<String, String> {
    let doc = parse(text)?;
    let pin = key
        .iter()
        .try_fold(doc.as_item(), |item, part| item.get(part))
        .ok_or("missing version pin")?;
    if pin.get(name).is_some() {
        return Ok(text.to_owned());
    }
    let field = format!("{} = {}", Key::new(name), toml_edit::Value::from(value));
    let patch = if let Some(table) = pin.as_table() {
        insertion(text, table, None, &field)?
    } else if pin.is_inline_table() {
        let version = span(pin.get("version").ok_or("missing version pin")?)?;
        (version.end..version.end, format!(", {field}"))
    } else {
        let version = span(pin)?;
        let table = format!("{{ version = {}, {field} }}", &text[version.clone()]);
        (version, table)
    };
    Ok(apply(text, 0, vec![patch]))
}

pub(super) fn edit(
    text: &str,
    key: &[String],
    value: Option<&serde_json::Value>,
    marker: &str,
) -> Result<String, String> {
    if key.is_empty() {
        return Err("empty setting path".into());
    }
    let Some(value) = value else {
        return normalize_marker(text, key, marker, false);
    };
    let desired = toml::Value::try_from(value).map_err(|e| e.to_string())?;
    let doc = parse(text)?;
    let decoded = toml::Value::Table(toml::from_str(text).map_err(|e| e.to_string())?);
    let mut parent = doc.as_item();
    let mut current = &decoded;
    for (i, name) in key.iter().enumerate() {
        let Some(child) = parent.get(name) else {
            let table = parent.as_table().ok_or_else(|| unsupported(parent))?;
            let (leaf, parents) = key.split_last().ok_or("empty key")?;
            let header = (i < parents.len()).then(|| dotted(parents));
            let patch = insertion(
                text,
                table,
                header.as_deref(),
                &format!("{} = {}", Key::new(leaf), render(&desired)?),
            )?;
            return finish(text, key, marker, &desired, vec![patch]);
        };
        parent = child;
        current = &current[name];
    }
    validate(current)?;
    let mut patches = Vec::new();
    reconcile(text, parent, current, &desired, &mut patches)?;
    finish(text, key, marker, &desired, patches)
}

fn validate(value: &toml::Value) -> Result<(), String> {
    match value {
        toml::Value::Datetime(_) => Err("datetime settings are unsupported".into()),
        toml::Value::Float(n) if !n.is_finite() => Err("setting floats must be finite".into()),
        toml::Value::Table(t) => t.values().try_for_each(validate),
        toml::Value::Array(a) => a.iter().try_for_each(validate),
        _ => Ok(()),
    }
}

type Patch = (Range<usize>, String);

fn apply(text: &str, base: usize, mut patches: Vec<Patch>) -> String {
    patches.sort_by_key(|(range, _)| (range.start, range.end));
    let mut output = text.to_owned();
    for (range, replacement) in patches.into_iter().rev() {
        output.replace_range(range.start - base..range.end - base, &replacement);
    }
    output
}

fn finish(
    text: &str,
    key: &[String],
    marker: &str,
    desired: &toml::Value,
    patches: Vec<Patch>,
) -> Result<String, String> {
    let mut edited = apply(text, 0, patches);
    if !text.ends_with('\n') && edited.ends_with('\n') {
        edited.pop();
        if edited.ends_with('\r') {
            edited.pop();
        }
    }
    let output = normalize_marker(&edited, key, marker, true)?;
    let decoded = toml::Value::Table(toml::from_str(&output).map_err(|e| e.to_string())?);
    if key.iter().try_fold(&decoded, |item, name| item.get(name)) != Some(desired) {
        return Err(format!("{} did not read back as configured", dotted(key)));
    }
    Ok(output)
}

fn unsupported(parent: &Item) -> String {
    let reason = if parent.is_inline_table() {
        "inline table"
    } else if parent.is_array_of_tables() {
        "array of tables"
    } else {
        "non-table parent"
    };
    format!("cannot insert into {reason}; prepare an explicit table")
}

fn insertion(
    text: &str,
    table: &Table,
    header: Option<&str>,
    assignment: &str,
) -> Result<Patch, String> {
    let nl = newline(text);
    let mut block = String::new();
    let pos = if let Some(header) = header {
        block = format!("[{header}]{nl}");
        text.len()
    } else if table.is_dotted() || table.is_implicit() {
        return Err(
            "cannot insert into an implicit or dotted-key table; prepare an explicit table".into(),
        );
    } else {
        let header = table.span().ok_or("missing header span")?;
        if header.is_empty() {
            0
        } else {
            line_end(text, header.start)
        }
    };
    if pos > 0 && !text[..pos].ends_with('\n') {
        block.insert_str(0, nl);
    }
    block.push_str(assignment);
    block.push_str(nl);
    Ok((pos..pos, block))
}

fn remove(
    text: &str,
    table: &dyn TableLike,
    name: &str,
    item: &Item,
    patches: &mut Vec<Patch>,
) -> Result<(), String> {
    if item.is_array_of_tables() {
        return Err("array of tables is unsupported".into());
    }
    let start = if let Some(child) = item.as_table() {
        for (k, v) in child {
            remove(text, child, k, v, patches)?;
        }
        if child.is_implicit() || child.is_dotted() {
            return Ok(());
        }
        span(item)?.start
    } else {
        table
            .key(name)
            .and_then(Key::span)
            .ok_or("missing key span")?
            .start
    };
    patches.push((
        line_start(text, start)..line_end(text, span(item)?.end),
        String::new(),
    ));
    Ok(())
}

fn reconcile(
    text: &str,
    item: &Item,
    current: &toml::Value,
    desired: &toml::Value,
    patches: &mut Vec<Patch>,
) -> Result<(), String> {
    if item.is_array_of_tables() {
        return Err("array of tables is unsupported".into());
    }
    if current.is_table() != desired.is_table() {
        return Err("table/non-table conflict".into());
    }
    let Some(wanted) = desired.as_table() else {
        if current != desired {
            let range = span(item)?;
            let token = replacement(&text[range.clone()], desired, newline(text))?;
            patches.push((range, token));
        }
        return Ok(());
    };
    let table = item.as_table_like().ok_or("expected table")?;
    let mut changes = Vec::new();
    for (name, child) in table.iter() {
        if child.is_array_of_tables() {
            return Err("array of tables is unsupported".into());
        }
        if let Some(next) = wanted.get(name) {
            reconcile(text, child, &current[name], next, &mut changes)?;
        } else if item.is_table() {
            remove(text, table, name, child, &mut changes)?;
        }
    }
    if let Some(explicit) = item.as_table() {
        let mut additions = Vec::new();
        for (name, value) in wanted {
            if !table.contains_key(name) {
                additions.push(format!("{} = {}", Key::new(name), render(value)?));
            }
        }
        if !additions.is_empty() {
            changes.push(insertion(
                text,
                explicit,
                None,
                &additions.join(newline(text)),
            )?);
        }
        patches.extend(changes);
    } else if table.len() == wanted.len() && wanted.keys().all(|name| table.contains_key(name)) {
        patches.extend(changes);
    } else {
        let range = span(item)?;
        let token = apply(&text[range.clone()], range.start, changes);
        let mut value = token
            .parse::<toml_edit::Value>()
            .map_err(|e| e.to_string())?;
        let inline = value.as_inline_table_mut().ok_or("expected inline table")?;
        inline.retain(|name, _| wanted.contains_key(name));
        for (name, value) in wanted {
            if !inline.contains_key(name) {
                inline.insert(
                    name,
                    render(value)?
                        .parse::<toml_edit::Value>()
                        .map_err(|e| e.to_string())?,
                );
            }
        }
        patches.push((range, value.to_string().replace('\n', newline(text))));
    }
    Ok(())
}

fn basic_string(value: &str) -> Result<String, String> {
    serde_json::to_string(value)
        .map(|quoted| quoted.replace('\u{7f}', "\\u007f"))
        .map_err(|e| e.to_string())
}

// The TOML reader keeps CRLF in multiline strings. Escape newlines in new values.
fn render(value: &toml::Value) -> Result<String, String> {
    let token = value.to_string();
    if !token.contains('\n') {
        return Ok(token);
    }
    match value {
        toml::Value::String(s) => basic_string(s),
        toml::Value::Array(items) => {
            let values = items.iter().map(render).collect::<Result<Vec<_>, _>>()?;
            Ok(format!("[{}]", values.join(", ")))
        }
        toml::Value::Table(table) => {
            let mut fields = Vec::new();
            for (name, child) in table {
                fields.push(format!("{} = {}", Key::new(name), render(child)?));
            }
            Ok(format!("{{ {} }}", fields.join(", ")))
        }
        _ => Ok(token),
    }
}

fn replacement(token: &str, desired: &toml::Value, nl: &str) -> Result<String, String> {
    if let Some(value) = desired.as_str() {
        if token.starts_with('"') {
            let quoted = basic_string(value)?;
            return Ok(if token.starts_with("\"\"\"") {
                format!("\"\"{quoted}\"\"")
            } else {
                quoted
            });
        }
        for quote in ["'''", "'"] {
            if token.starts_with(quote) {
                let candidate = format!("{quote}{value}{quote}");
                if !value.replace(nl, "").contains('\n')
                    && candidate
                        .parse::<toml_edit::Value>()
                        .is_ok_and(|v| v.as_str() == Some(value))
                {
                    return Ok(candidate);
                }
                break;
            }
        }
    }
    render(desired)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const M: &str = "# Managed by Acme";

    fn path(parts: &[&str]) -> Vec<String> {
        parts.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn inline_children_share_a_marker_location_but_dotted_assignments_do_not() {
        let text = "[tools]\nchangie = { version = \"latest\", other = true }\nx.a=1\nx.b=2\n";
        let offset = |name, field| marker_offset(text, &path(&["tools", name, field])).unwrap();
        assert_eq!(offset("changie", "version"), Some(8));
        assert_eq!(offset("changie", "other"), Some(8));
        assert_ne!(offset("x", "a"), offset("x", "b"));
        let key = path(&["tools", "changie", "version"]);
        assert_eq!(
            edit(text, &key, Some(&json!("1.2.3")), M).unwrap(),
            format!(
                "[tools]\n{M}\nchangie = {{ version = \"1.2.3\", other = true }}\nx.a=1\nx.b=2\n"
            )
        );
    }

    #[test]
    fn root_insertion_precedes_first_header() {
        let output = edit("[a]\nx=1", &path(&["b"]), Some(&json!(true)), M).unwrap();
        assert_eq!(output, format!("{M}\nb = true\n[a]\nx=1"));
    }

    #[test]
    fn appends_to_unterminated_header_and_replaces_scalar_with_array() {
        let key = path(&["tools", "x"]);
        let output = edit("[tools]", &key, Some(&json!(3)), M).unwrap();
        assert_eq!(output, format!("[tools]\n{M}\nx = 3"));
        let value = json!([1, 1.0, {"a.b":true}]);
        let next = edit(&output, &key, Some(&value), M).unwrap();
        assert!(!next.ends_with('\n'));
        assert_eq!(edit(&next, &key, Some(&value), M).unwrap(), next);
    }

    #[test]
    fn preserves_inline_siblings_and_crlf_when_editing_multiline_strings() {
        let text = "x = { a = '''old''', b = 0x10 } # note\r\n";
        let value = json!({"a":"first\nlast","b":16});
        let output = edit(text, &path(&["x"]), Some(&value), M).unwrap();
        assert_eq!(
            output,
            format!("{M}\r\nx = {{ a = \"first\\nlast\", b = 0x10 }} # note\r\n")
        );
        let crlf = json!({"a":"first\r\nlast","b":16});
        let output = edit(text, &path(&["x"]), Some(&crlf), M).unwrap();
        assert_eq!(
            output,
            format!("{M}\r\nx = {{ a = '''first\r\nlast''', b = 0x10 }} # note\r\n")
        );
    }

    #[test]
    fn adding_siblings_under_an_empty_unterminated_table_needs_no_blank_lines() {
        let value = json!({"a":1,"b":2});
        assert_eq!(
            edit("[x]", &path(&["x"]), Some(&value), M).unwrap(),
            format!("{M}\n[x]\na = 1\nb = 2")
        );
    }

    #[test]
    fn escapes_basic_strings_and_retains_multiline_style() {
        for (before, after) in [
            ("\"old\"", "\"a\\\"b\""),
            ("\"\"\"old\"\"\"", "\"\"\"a\\\"b\"\"\""),
        ] {
            let input = format!("x={before}\r\n");
            let output = edit(&input, &path(&["x"]), Some(&json!("a\"b")), M).unwrap();
            assert_eq!(output, format!("{M}\r\nx={after}\r\n"));
        }
    }

    #[test]
    fn rejects_unsupported_values_inside_owned_subtree() {
        for input in [
            "[a]\nx=1979-05-27",
            "[a]\nx=nan",
            "[a]\n[[a.old.list]]\nx=1",
        ] {
            assert!(
                edit(input, &path(&["a"]), Some(&json!({})), M).is_err(),
                "{input}"
            );
        }
    }

    #[test]
    fn stale_module_marker_moves_even_when_attached_elsewhere() {
        let input = format!("[tools]\n{M}\njust='latest'\nchangie=\"latest\"\n");
        let key = path(&["tools", "changie"]);
        assert_eq!(
            edit(&input, &key, Some(&json!("1.28.0")), M).unwrap(),
            format!("[tools]\njust='latest'\n{M}\nchangie=\"1.28.0\"\n")
        );
    }

    #[test]
    fn inline_pin_preserves_spelling_indent_and_crlf() {
        let key = path(&["tools", "a.b", "version"]);
        let input = "[tools]\r\n  'a.b'={ version='latest', opt=true } # note";
        let expected =
            "[tools]\r\n  # Managed by Acme\r\n  'a.b'={ version='1.2', opt=true } # note";
        let output = edit(input, &key, Some(&json!("1.2")), M).unwrap();
        assert_eq!(output, expected);
        assert!(marked(&output, &key, M).unwrap());
        assert_eq!(
            edit(&output, &key, None, M).unwrap(),
            input.replace("latest", "1.2")
        );
    }

    #[test]
    fn only_real_exact_markers_move() {
        let key = path(&["x"]);
        let prefix = "s='''\n# Managed by Acme\nx=2\n'''\n# Managed by Acme \n";
        let input = format!("{prefix}{M}\n# user\n{M}\n{M}\nx=0x10\n");
        let output = edit(&input, &key, Some(&json!(16)), M).unwrap();
        assert_eq!(output, format!("{prefix}# user\n{M}\nx=0x10\n"));
        assert_eq!(
            edit(&output, &key, None, M).unwrap(),
            format!("{prefix}# user\nx=0x10\n")
        );
        assert!(!marked(prefix, &key, M).unwrap());
    }

    #[test]
    fn shared_project_markers_are_independent() {
        let marker = "# Edit the matching [[acme.settings]] entry";
        let input = format!("{marker}\na=1\n{marker}\nb=2\n");
        assert_eq!(
            edit(&input, &path(&["b"]), None, marker).unwrap(),
            format!("{marker}\na=1\nb=2\n")
        );
    }

    #[test]
    fn inserts_at_header_or_appends_quoted_parent() {
        let key = path(&["a.b", "x.y"]);
        assert_eq!(
            edit("# hi", &key, Some(&json!(true)), M).unwrap(),
            format!("# hi\n[\"a.b\"]\n{M}\n\"x.y\" = true")
        );
        assert_eq!(
            edit("['a.b'] # hi\nz=1\r\n", &key, Some(&json!(true)), M).unwrap(),
            format!("['a.b'] # hi\n{M}\n\"x.y\" = true\nz=1\r\n")
        );
    }

    #[test]
    fn refuses_unsupported_parents_and_invalid_documents() {
        for input in ["[a.child]", "a={}", "a.other=1", "[[a]]", "a=1", "a=1\na=2"] {
            assert!(
                edit(input, &path(&["a", "x"]), Some(&json!(2)), M).is_err(),
                "{input}"
            );
        }
    }

    #[test]
    fn reconciles_noncontiguous_nested_tables_without_touching_neighbors() {
        let input = "[a]\nx = 'old' # keep\nobsolete=1\n[b]\ny=3\n[a.n]\nv=1\n[a.old]\nz=1\n";
        let value = json!({"x":"new","n":{"v":1.0,"extra":false}});
        let key = path(&["a"]);
        let output = edit(input, &key, Some(&value), M).unwrap();
        assert_eq!(
            output,
            format!("{M}\n[a]\nx = 'new' # keep\n[b]\ny=3\n[a.n]\nextra = false\nv=1.0\n")
        );
        assert_eq!(edit(&output, &key, Some(&value), M).unwrap(), output);
    }

    #[test]
    fn inline_subtree_stays_inline_and_rejects_nested_shape_changes() {
        let input = "a = { n = { v = 'old', gone = 1 }, k = 2 } # note\n";
        let key = path(&["a"]);
        let value = json!({"n":{"v":"new","x":[{"id":1}]},"k":2});
        let output = edit(input, &key, Some(&value), M).unwrap();
        assert!(output.contains("a = { n = { v = 'new'"));
        assert!(output.ends_with("} # note\n"));
        assert_eq!(edit(&output, &key, Some(&value), M).unwrap(), output);
        for invalid in [json!(1), json!({"n":1}), json!({"k":{}})] {
            assert!(edit(input, &key, Some(&invalid), M).is_err());
        }
    }
}
