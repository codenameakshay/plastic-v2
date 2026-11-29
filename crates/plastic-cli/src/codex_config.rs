//! Append or remove one owned named TOML table without reserializing the config.

use anyhow::{Context, Result, bail, ensure};

const HEADER: &str = "[mcp_servers.plastic]";

pub fn registration(original: &str, bin: &str) -> Result<Option<String>> {
    let command = serde_json::to_string(bin)?;
    let mut existing = (false, false);
    let mut found = false;
    visit(original, |keys, value, _| {
        if value.is_none() {
            if keys == ["mcp_servers", "plastic"] {
                ensure!(!found, "more than one {HEADER} table");
                found = true;
            } else if keys.starts_with(&["mcp_servers".into(), "plastic".into()]) && !found {
                bail!("plastic is already configured in a nested TOML table");
            }
        } else if keys == ["mcp_servers"]
            || keys.starts_with(&["mcp_servers".into(), "plastic".into()])
        {
            if !found {
                bail!("move inline or dotted MCP entries to named TOML tables before installing");
            }
            match (
                keys.get(2).map(String::as_str),
                value.context("missing value")?.trim(),
            ) {
                (Some("command"), arg) if keys.len() == 3 => {
                    existing.0 = arg == command
                        || arg.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')) == Some(bin);
                }
                (Some("args"), arg) if keys.len() == 3 => {
                    existing.1 = arg == "[\"mcp\"]" || arg == "['mcp']";
                }
                _ => {}
            }
        }
        Ok(())
    })?;
    if found {
        ensure!(
            existing == (true, true),
            "plastic is already configured; remove or rename that entry before installing"
        );
        return Ok(None);
    }

    let eol = if original.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let mut suffix = String::new();
    if !original.is_empty() && !original.ends_with(&format!("{eol}{eol}")) {
        if !original.ends_with('\n') {
            suffix.push_str(eol);
        }
        suffix.push_str(eol);
    }
    suffix.push_str(&format!(
        "{HEADER}{eol}command = {command}{eol}args = [\"mcp\"]{eol}"
    ));
    Ok(Some(suffix))
}

pub fn remove_owned(original: &str, suffix: &str) -> Result<Option<String>> {
    let Some(header) = suffix.find(HEADER) else {
        bail!("invalid Plastic TOML install receipt")
    };
    let mut span = None;
    let mut modified = false;
    visit(original, |keys, value, offset| {
        if keys.starts_with(&["mcp_servers".into(), "plastic".into()]) {
            if value.is_none() && keys.len() == 2 && span.is_none() {
                if let Some(start) = offset
                    .checked_sub(header)
                    .filter(|&i| original[i..].starts_with(suffix))
                {
                    span = Some(start..start + suffix.len());
                } else {
                    modified = true;
                }
            } else if span.as_ref().is_none_or(|r| !r.contains(&offset)) {
                // Extra keys or nested tables now belong to the user.
                modified = true;
            }
        }
        Ok(())
    })?;
    let Some(span) = span.filter(|_| !modified) else {
        return Ok(None);
    };
    let mut result = original[..span.start].to_owned();
    let tail = &original[span.end..];
    if !tail.is_empty() && !result.is_empty() && !result.ends_with('\n') {
        result.push_str(if suffix.ends_with("\r\n") {
            "\r\n"
        } else {
            "\n"
        });
    }
    result.push_str(tail);
    Ok(Some(result))
}

fn visit(
    original: &str,
    mut f: impl FnMut(&[String], Option<&str>, usize) -> Result<()>,
) -> Result<()> {
    let mut lines = original.split_inclusive('\n');
    let mut root = Vec::new();
    let mut offset = 0;
    while let Some(line) = lines.next() {
        let start = offset;
        offset += line.len();
        let line = line.trim_start();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(header) = line.strip_prefix('[') {
            let (array, header) = header
                .strip_prefix('[')
                .map_or((false, header), |s| (true, s));
            let (name, rest) = quoted_split(header, ']').context("unterminated TOML header")?;
            let rest = if array {
                rest.strip_prefix(']')
                    .context("unterminated TOML array header")?
            } else {
                rest
            };
            ensure!(
                rest.trim().is_empty() || rest.trim_start().starts_with('#'),
                "invalid TOML header"
            );
            root = dotted(name)?;
            ensure!(
                !(array
                    && root.first().is_some_and(|k| k == "mcp_servers")
                    && (root.len() == 1 || root[1] == "plastic")),
                "MCP servers must be named TOML tables"
            );
            f(&root, None, start)?;
            continue;
        }
        let (key, value) = quoted_split(line, '=').context("expected TOML assignment")?;
        let mut full = root.clone();
        full.extend(dotted(key)?);
        let mut scanner = ValueScanner::default();
        let comment = scanner.scan(value)?;
        f(
            &full,
            Some(comment.map_or(value, |idx| &value[..idx])),
            start,
        )?;
        while scanner.continues() {
            let next = lines.next().context("unterminated TOML value")?;
            scanner.scan(next)?;
            offset += next.len();
        }
    }
    Ok(())
}

fn quoted_split(text: &str, at: char) -> Option<(&str, &str)> {
    let mut quote = None;
    let mut escaped = false;
    for (index, c) in text.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        match quote {
            Some(q) if c == q => quote = None,
            Some('"') if c == '\\' => escaped = true,
            None if c == at => return Some((&text[..index], &text[index + c.len_utf8()..])),
            None if matches!(c, '"' | '\'') => quote = Some(c),
            _ => {}
        }
    }
    None
}

fn dotted(mut key: &str) -> Result<Vec<String>> {
    let decode = |part: &str| {
        let part = part.trim();
        if let Some(literal) = part.strip_prefix('\'').and_then(|p| p.strip_suffix('\'')) {
            Ok(literal.to_owned())
        } else if part.starts_with('"') {
            // Refuse unfamiliar key escapes instead of missing a conflicting server name.
            serde_json::from_str::<String>(part).context("unsupported TOML key escape")
        } else {
            ensure!(
                !part.is_empty()
                    && part
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b)),
                "invalid bare TOML key"
            );
            Ok(part.to_owned())
        }
    };
    let mut parts = Vec::new();
    while let Some((part, rest)) = quoted_split(key, '.') {
        parts.push(decode(part)?);
        key = rest;
    }
    parts.push(decode(key)?);
    Ok(parts)
}

#[derive(Default)]
struct ValueScanner {
    quote: Option<(u8, bool)>,
    brackets: Vec<u8>,
}

impl ValueScanner {
    fn continues(&self) -> bool {
        self.quote.is_some() || !self.brackets.is_empty()
    }

    fn scan(&mut self, line: &str) -> Result<Option<usize>> {
        let bytes = line.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            let b = bytes[i];
            if let Some((quote, triple)) = self.quote {
                if b == b'\\' && quote == b'"' {
                    i += 2;
                    continue;
                }
                if b == quote && (!triple || bytes.get(i..i + 3) == Some(&[b; 3])) {
                    self.quote = None;
                    if triple {
                        i += bytes[i..].iter().take_while(|&&next| next == b).count();
                        continue;
                    }
                }
            } else {
                match b {
                    b'#' => return Ok(Some(i)),
                    b'"' | b'\'' => {
                        let triple = bytes.get(i..i + 3) == Some(&[b; 3]);
                        self.quote = Some((b, triple));
                        if triple {
                            i += 2;
                        }
                    }
                    b'[' => self.brackets.push(b']'),
                    b'{' => self.brackets.push(b'}'),
                    b']' | b'}' => {
                        ensure!(self.brackets.pop() == Some(b), "unmatched TOML bracket")
                    }
                    _ => {}
                }
            }
            i += 1;
        }
        ensure!(
            !matches!(self.quote, Some((_, false))),
            "unterminated TOML string"
        );
        Ok(None)
    }
}
