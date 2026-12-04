//! Read the small set of CLI defaults supplied by a Cram configuration file.

use std::collections::HashMap;
use std::path::PathBuf;

pub fn read() -> Result<HashMap<String, String>, String> {
    let raw = std::env::var("CRAMRC").unwrap_or_else(|_| ".cramrc".into());
    let path = expand(&raw);
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(HashMap::new()),
        Err(err) => return Err(format!("cannot read {}: {err}", path.display())),
    };
    let mut section = String::new();
    let mut has_cram = false;
    let mut defaults: HashMap<String, String> = HashMap::new();
    let mut values: HashMap<String, String> = HashMap::new();
    let mut previous: Option<(String, usize)> = None;
    for (number, raw_line) in text.lines().enumerate() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        let indentation = raw_line.len() - raw_line.trim_start().len();
        if let Some((key, last_indent)) = &previous {
            if indentation > *last_indent {
                let target = match section.as_str() {
                    "DEFAULT" => Some(&mut defaults),
                    "cram" => Some(&mut values),
                    _ => None,
                };
                if let Some(value) = target.and_then(|map| map.get_mut(key)) {
                    value.push('\n');
                    value.push_str(line);
                }
                continue;
            }
        }
        if let Some(rest) = line.strip_prefix('[') {
            if let Some((name, _)) = rest.split_once(']') {
                section = name.to_owned();
                has_cram |= section == "cram";
                previous = None;
                continue;
            }
        }
        let Some((key, value)) = line.split_once(['=', ':']) else {
            return Err(format!("invalid configuration at line {}", number + 1));
        };
        if section.is_empty() {
            return Err(format!(
                "missing configuration section at line {}",
                number + 1
            ));
        }
        let key = key.trim().to_ascii_lowercase();
        previous = Some((key.clone(), indentation));
        let target = match section.as_str() {
            "DEFAULT" => &mut defaults,
            "cram" => &mut values,
            _ => continue,
        };
        target.insert(key, value.trim().to_owned());
    }
    if !has_cram {
        return Ok(HashMap::new());
    }
    defaults.extend(values);
    Ok(defaults)
}

fn expand(raw: &str) -> PathBuf {
    let raw = if raw == "~" || raw.starts_with("~/") {
        format!(
            "{}{}",
            std::env::var("HOME").unwrap_or_else(|_| "~".into()),
            &raw[1..]
        )
    } else {
        raw.to_owned()
    };
    let mut result = String::new();
    let mut chars = raw.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '$' {
            result.push(c);
            continue;
        }
        let braced = chars.peek() == Some(&'{');
        if braced {
            chars.next();
        }
        let mut name = String::new();
        while chars
            .peek()
            .is_some_and(|c| c.is_ascii_alphanumeric() || *c == '_')
        {
            name.push(chars.next().unwrap());
        }
        if braced && chars.peek() == Some(&'}') {
            chars.next();
        }
        if name.is_empty() {
            result.push('$');
            if braced {
                result.push('{');
            }
            continue;
        }
        if let Ok(value) = std::env::var(&name) {
            result.push_str(&value);
        } else {
            result.push('$');
            if braced {
                result.push('{');
            }
            result.push_str(&name);
            if braced {
                result.push('}');
            }
        }
    }
    result.into()
}

pub fn boolean(key: &str, value: &str) -> Result<bool, String> {
    match value.to_ascii_lowercase().as_str() {
        "1" | "yes" | "true" | "on" => Ok(true),
        "0" | "no" | "false" | "off" => Ok(false),
        _ => {
            let value = value
                .replace('\\', "\\\\")
                .replace('\n', "\\n")
                .replace('\r', "\\r")
                .replace('\t', "\\t")
                .replace('\'', "\\'");
            Err(format!("--{key}: invalid boolean value: '{value}'"))
        }
    }
}
