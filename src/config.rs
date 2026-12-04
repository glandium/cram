//! Read the small set of CLI defaults supplied by a Cram configuration file.

use std::collections::{HashMap, HashSet};
use std::ffi::{CStr, CString, OsStr, OsString};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::PathBuf;

pub fn read() -> Result<HashMap<String, String>, String> {
    let raw = std::env::var_os("CRAMRC").unwrap_or_else(|| ".cramrc".into());
    let path = expand(&raw);
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        // ConfigParser.read ignores filesystem errors when opening or reading
        // a configuration file, but does not suppress decoding errors.
        Err(err) if err.kind() != std::io::ErrorKind::InvalidData => return Ok(HashMap::new()),
        Err(err) => return Err(format!("cannot read {}: {err}", path.display())),
    };
    let mut section = String::new();
    let mut has_cram = false;
    let mut defaults: HashMap<String, String> = HashMap::new();
    let mut values: HashMap<String, String> = HashMap::new();
    let mut previous: Option<(String, usize)> = None;
    let mut seen_sections = HashSet::new();
    let mut seen_options = HashSet::new();
    for (number, raw_line) in text.lines().enumerate() {
        let line = raw_line.trim();
        if line.is_empty() {
            if let Some((key, _)) = &previous {
                let target = match section.as_str() {
                    "DEFAULT" => Some(&mut defaults),
                    "cram" => Some(&mut values),
                    _ => None,
                };
                if let Some(value) = target.and_then(|map| map.get_mut(key)) {
                    value.push('\n');
                }
            }
            continue;
        }
        if line.starts_with('#') || line.starts_with(';') {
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
                if section.is_empty() {
                    return Err(format!("invalid configuration at line {}", number + 1));
                }
                if section != "DEFAULT" && !seen_sections.insert(section.clone()) {
                    return Err(format!(
                        "duplicate configuration section '{section}' at line {}",
                        number + 1
                    ));
                }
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
        // Hyphens and underscores are interchangeable in option names.
        let key = key.trim().to_lowercase().replace('_', "-");
        if key.is_empty() {
            return Err(format!("invalid configuration at line {}", number + 1));
        }
        if !seen_options.insert((section.clone(), key.clone())) {
            return Err(format!(
                "duplicate configuration option '{key}' in section '{section}' at line {}",
                number + 1
            ));
        }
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
    for value in defaults.values_mut() {
        value.truncate(value.trim_end().len());
    }
    Ok(defaults)
}

fn expand(raw: &OsStr) -> PathBuf {
    let raw = raw.as_bytes();
    let mut result = Vec::new();
    let mut i = 0;
    while i < raw.len() {
        if raw[i] != b'$' {
            result.push(raw[i]);
            i += 1;
            continue;
        }
        let start = i;
        i += 1;
        let name;
        if raw.get(i) == Some(&b'{') {
            i += 1;
            let name_start = i;
            while i < raw.len() && raw[i] != b'}' {
                i += 1;
            }
            if i == raw.len() {
                result.extend_from_slice(&raw[start..]);
                break;
            }
            name = &raw[name_start..i];
            i += 1;
        } else {
            let name_start = i;
            while i < raw.len() && (raw[i].is_ascii_alphanumeric() || raw[i] == b'_') {
                i += 1;
            }
            name = &raw[name_start..i];
        }
        let value = if name.is_empty() || name.contains(&b'=') || name.contains(&0) {
            None
        } else {
            std::env::var_os(OsStr::from_bytes(name))
        };
        if let Some(value) = value {
            result.extend_from_slice(value.as_bytes());
        } else {
            result.extend_from_slice(&raw[start..i]);
        }
    }
    if result.first() == Some(&b'~') {
        let end = result
            .iter()
            .position(|&b| b == b'/')
            .unwrap_or(result.len());
        let user = &result[1..end];
        let home = if user.is_empty() {
            std::env::var_os("HOME")
                .map(|value| value.as_bytes().to_vec())
                .or_else(|| passwd_home(None))
        } else {
            passwd_home(Some(user))
        };
        if let Some(mut home) = home {
            while home.ends_with(b"/") {
                home.pop();
            }
            home.extend_from_slice(&result[end..]);
            result = if home.is_empty() { b"/".to_vec() } else { home };
        }
    }
    PathBuf::from(OsString::from_vec(result))
}

// Resolve passwd entries without using libc's non-reentrant static storage.
fn passwd_home(user: Option<&[u8]>) -> Option<Vec<u8>> {
    let username = match user {
        Some(bytes) => Some(CString::new(bytes).ok()?),
        None => None,
    };
    let mut capacity = 4096;
    loop {
        let mut buffer = vec![0u8; capacity];
        let mut entry: libc::passwd = unsafe { std::mem::zeroed() };
        let mut found = std::ptr::null_mut();
        // The buffer and passwd record remain alive until the home path is copied.
        let code = unsafe {
            match &username {
                Some(name) => libc::getpwnam_r(
                    name.as_ptr(),
                    &mut entry,
                    buffer.as_mut_ptr().cast(),
                    buffer.len(),
                    &mut found,
                ),
                None => libc::getpwuid_r(
                    libc::getuid(),
                    &mut entry,
                    buffer.as_mut_ptr().cast(),
                    buffer.len(),
                    &mut found,
                ),
            }
        };
        if code == libc::ERANGE && capacity < 1_048_576 {
            capacity *= 2;
            continue;
        }
        if code != 0 || found.is_null() || entry.pw_dir.is_null() {
            return None;
        }
        // libc returns a NUL-terminated path inside the supplied buffer.
        return Some(unsafe { CStr::from_ptr(entry.pw_dir) }.to_bytes().to_vec());
    }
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
