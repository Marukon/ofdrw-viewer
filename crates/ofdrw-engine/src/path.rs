//! Safe OFD package path normalization and resolution (mirrors original `container/path.ts`).

use crate::error::{OfdError, Result};

/// Normalize a package-internal path: unify `/` separators, strip leading `/`,
/// collapse `.`, and reject `..` traversal, drive letters, UNC paths, or control chars.
pub fn normalize_package_path(path: &str) -> Result<String> {
    let raw = path.trim();
    if raw.is_empty() {
        return Ok(String::new());
    }
    if raw.chars().any(|c| (c as u32) < 0x20 || c == '\x7f') {
        return Err(OfdError::InvalidPackage(format!(
            "包内路径包含控制字符: {raw:?}"
        )));
    }
    let unified = raw.replace('\\', "/");
    if unified.starts_with("//") {
        return Err(OfdError::InvalidPackage(format!(
            "不允许 UNC/网络路径: {raw:?}"
        )));
    }
    if has_drive_or_scheme(&unified) {
        return Err(OfdError::InvalidPackage(format!(
            "不允许绝对文件系统路径或 URL: {raw:?}"
        )));
    }

    let mut segments: Vec<&str> = Vec::new();
    for seg in unified.split('/') {
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." {
            if segments.is_empty() {
                return Err(OfdError::InvalidPackage(format!(
                    "路径穿越包根: {raw:?}"
                )));
            }
            segments.pop();
            continue;
        }
        if seg.contains(':') {
            return Err(OfdError::InvalidPackage(format!(
                "包内路径段包含冒号: {raw:?}"
            )));
        }
        segments.push(seg);
    }
    Ok(segments.join("/"))
}

/// Resolve a relative or root-anchored OFD `ST_Loc` against `base_dir`.
pub fn resolve_package_path(base_dir: &str, relative: &str) -> Result<String> {
    let target = relative.trim();
    if target.starts_with('/') || target.starts_with('\\') || has_drive_or_scheme(target) {
        return normalize_package_path(target);
    }
    let base = normalize_package_path(base_dir)?;
    if target.is_empty() {
        return Ok(base);
    }
    if base.is_empty() {
        normalize_package_path(target)
    } else {
        normalize_package_path(&format!("{base}/{target}"))
    }
}

/// Return parent directory of a normalized package path (empty string at root).
pub fn dirname_of(path: &str) -> String {
    let norm = normalize_package_path(path).unwrap_or_default();
    match norm.rsplit_once('/') {
        Some((dir, _)) => dir.to_string(),
        None => String::new(),
    }
}

fn has_drive_or_scheme(s: &str) -> bool {
    let bytes = s.as_bytes();
    if bytes.is_empty() || !bytes[0].is_ascii_alphabetic() {
        return false;
    }
    for &b in &bytes[1..] {
        if b == b':' {
            return true;
        }
        if !(b.is_ascii_alphanumeric() || b == b'+' || b == b'.' || b == b'-') {
            return false;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_normalize_and_resolve() {
        assert_eq!(normalize_package_path("/Doc_0/./Res/../Document.xml").unwrap(), "Doc_0/Document.xml");
        assert_eq!(resolve_package_path("Doc_0/Pages/Page_0", "../../Res/font.ttf").unwrap(), "Doc_0/Res/font.ttf");
        assert_eq!(resolve_package_path("Doc_0", "/OFD.xml").unwrap(), "OFD.xml");
        assert!(normalize_package_path("../etc/passwd").is_err());
        assert!(normalize_package_path("C:\\Windows\\win.ini").is_err());
    }
}
