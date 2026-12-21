//! OFD encryption inspection, signature XML parsing, and reference digest verification.

use base64::Engine;
use quick_xml::events::Event;
use quick_xml::Reader;
use serde::{Deserialize, Serialize};
use sha1::Digest as _;
use thiserror::Error;

use crate::asn1::extract_embedded_image;
use crate::cert::{extract_cert_summary, CertSummary};

#[derive(Debug, Error)]
pub enum CryptoError {
    #[error("XML parse error: {0}")]
    Xml(String),
    #[error("Unsupported digest algorithm: {0}")]
    UnsupportedAlgorithm(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EncryptionInfo {
    pub is_encrypted: bool,
    pub marker_files: Vec<String>,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReferenceCheck {
    pub file_ref: String,
    pub expected_base64: String,
    pub actual_base64: Option<String>,
    pub algorithm: String,
    pub status: ReferenceStatus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReferenceStatus {
    Valid,
    Mismatch,
    MissingFile,
    UnsupportedAlgorithm,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StampAnnotInfo {
    pub id: String,
    pub page_ref: String,
    pub boundary: Option<[f64; 4]>,
    pub clip: Option<[f64; 4]>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SignatureReport {
    pub id: String,
    pub sig_type: String,
    pub base_loc: String,
    pub provider_name: String,
    pub company: String,
    pub version: String,
    pub sign_method: String,
    pub sign_date: String,
    pub check_method: String,
    pub signed_value_loc: Option<String>,
    pub seal_loc: Option<String>,
    pub references: Vec<ReferenceCheck>,
    pub stamp_annots: Vec<StampAnnotInfo>,
    pub overall_valid: bool,
    pub cert_summary: Option<CertSummary>,
    #[serde(skip)]
    pub seal_image: Option<(String, Vec<u8>)>,
}

/// Detect whether an OFD package declares encryption based on its archive entry names.
pub fn detect_encryption<'a, I>(entry_names: I) -> EncryptionInfo
where
    I: IntoIterator<Item = &'a str>,
{
    let mut markers = Vec::new();
    for name in entry_names {
        let lower = name.trim_start_matches('/').to_ascii_lowercase();
        if lower == "encryptions.xml"
            || lower.ends_with("/encryptions.xml")
            || lower == "encryption.xml"
            || lower.ends_with("/encryption.xml")
        {
            markers.push(name.to_string());
        }
    }
    let is_encrypted = !markers.is_empty();
    let detail = if is_encrypted {
        format!("检测到加密描述文件: {}", markers.join(", "))
    } else {
        "未加密（明文 OFD 容器）".to_string()
    };
    EncryptionInfo {
        is_encrypted,
        marker_files: markers,
        detail,
    }
}

/// Compute digest bytes for SM3, SHA-1, or SHA-256 given an OFD CheckMethod OID/name.
pub fn compute_digest(algorithm: &str, data: &[u8]) -> Result<(String, Vec<u8>), CryptoError> {
    let norm = algorithm.trim().to_ascii_lowercase();
    if norm.contains("sm3") || norm == "1.2.156.10197.1.401" || norm == "1.2.156.10197.1.401.1" {
        let mut h = sm3::Sm3::new();
        h.update(data);
        Ok(("SM3".to_string(), h.finalize().to_vec()))
    } else if norm.contains("sha256")
        || norm.contains("sha-256")
        || norm == "2.16.840.1.101.3.4.2.1"
    {
        let mut h = sha2::Sha256::new();
        h.update(data);
        Ok(("SHA-256".to_string(), h.finalize().to_vec()))
    } else if norm.contains("sha1")
        || norm.contains("sha-1")
        || norm == "1.3.14.3.2.26"
    {
        let mut h = sha1::Sha1::new();
        h.update(data);
        Ok(("SHA-1".to_string(), h.finalize().to_vec()))
    } else {
        Err(CryptoError::UnsupportedAlgorithm(algorithm.to_string()))
    }
}

fn local_name(raw: &[u8]) -> String {
    let s = String::from_utf8_lossy(raw);
    match s.rsplit_once(':') {
        Some((_, name)) => name.to_string(),
        None => s.into_owned(),
    }
}

fn parse_box(s: &str) -> Option<[f64; 4]> {
    let vals: Vec<f64> = s
        .split(|c: char| c.is_ascii_whitespace() || c == ',')
        .filter(|p| !p.is_empty())
        .filter_map(|p| p.parse::<f64>().ok())
        .collect();
    if vals.len() >= 4 {
        Some([vals[0], vals[1], vals[2], vals[3]])
    } else {
        None
    }
}

/// Parse an OFD `Signature.xml` and verify its `<Reference>` digests against a file-loader closure.
pub fn verify_signature_xml<F>(
    id: &str,
    sig_type: &str,
    base_loc: &str,
    xml_bytes: &[u8],
    signed_value_bytes: Option<&[u8]>,
    mut load_file: F,
) -> Result<SignatureReport, CryptoError>
where
    F: FnMut(&str) -> Option<Vec<u8>>,
{
    let mut reader = Reader::from_reader(xml_bytes);
    reader.config_mut().trim_text(true);

    let mut report = SignatureReport {
        id: id.to_string(),
        sig_type: sig_type.to_string(),
        base_loc: base_loc.to_string(),
        provider_name: String::new(),
        company: String::new(),
        version: String::new(),
        sign_method: String::new(),
        sign_date: String::new(),
        check_method: String::new(),
        signed_value_loc: None,
        seal_loc: None,
        references: Vec::new(),
        stamp_annots: Vec::new(),
        overall_valid: false,
        cert_summary: signed_value_bytes.and_then(extract_cert_summary),
        seal_image: signed_value_bytes.and_then(|b| extract_embedded_image(b).map(|(ext, d)| (ext.to_string(), d))),
    };

    let mut stack: Vec<String> = Vec::new();
    let mut cur_file_ref = String::new();
    let mut cur_check_val = String::new();
    let mut buf = Vec::new();

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => {
                let name = local_name(e.name().as_ref());
                if name == "Provider" {
                    for attr in e.attributes().flatten() {
                        match local_name(attr.key.as_ref()).as_str() {
                            "ProviderName" => report.provider_name = attr.unescape_value().unwrap_or_default().into_owned(),
                            "Company" => report.company = attr.unescape_value().unwrap_or_default().into_owned(),
                            "Version" => report.version = attr.unescape_value().unwrap_or_default().into_owned(),
                            _ => {}
                        }
                    }
                } else if name == "References" {
                    for attr in e.attributes().flatten() {
                        if local_name(attr.key.as_ref()) == "CheckMethod" {
                            report.check_method = attr.unescape_value().unwrap_or_default().into_owned();
                        }
                    }
                } else if name == "Reference" {
                    cur_file_ref.clear();
                    cur_check_val.clear();
                    for attr in e.attributes().flatten() {
                        if local_name(attr.key.as_ref()) == "FileRef" {
                            cur_file_ref = attr.unescape_value().unwrap_or_default().into_owned();
                        }
                    }
                } else if name == "StampAnnot" {
                    let mut sa = StampAnnotInfo {
                        id: String::new(),
                        page_ref: String::new(),
                        boundary: None,
                        clip: None,
                    };
                    for attr in e.attributes().flatten() {
                        match local_name(attr.key.as_ref()).as_str() {
                            "ID" => sa.id = attr.unescape_value().unwrap_or_default().into_owned(),
                            "PageRef" => sa.page_ref = attr.unescape_value().unwrap_or_default().into_owned(),
                            "Boundary" => sa.boundary = parse_box(&attr.unescape_value().unwrap_or_default()),
                            "Clip" => sa.clip = parse_box(&attr.unescape_value().unwrap_or_default()),
                            _ => {}
                        }
                    }
                    report.stamp_annots.push(sa);
                }
                stack.push(name);
            }
            Ok(Event::Empty(e)) => {
                let name = local_name(e.name().as_ref());
                if name == "Provider" {
                    for attr in e.attributes().flatten() {
                        match local_name(attr.key.as_ref()).as_str() {
                            "ProviderName" => report.provider_name = attr.unescape_value().unwrap_or_default().into_owned(),
                            "Company" => report.company = attr.unescape_value().unwrap_or_default().into_owned(),
                            "Version" => report.version = attr.unescape_value().unwrap_or_default().into_owned(),
                            _ => {}
                        }
                    }
                } else if name == "StampAnnot" {
                    let mut sa = StampAnnotInfo {
                        id: String::new(),
                        page_ref: String::new(),
                        boundary: None,
                        clip: None,
                    };
                    for attr in e.attributes().flatten() {
                        match local_name(attr.key.as_ref()).as_str() {
                            "ID" => sa.id = attr.unescape_value().unwrap_or_default().into_owned(),
                            "PageRef" => sa.page_ref = attr.unescape_value().unwrap_or_default().into_owned(),
                            "Boundary" => sa.boundary = parse_box(&attr.unescape_value().unwrap_or_default()),
                            "Clip" => sa.clip = parse_box(&attr.unescape_value().unwrap_or_default()),
                            _ => {}
                        }
                    }
                    report.stamp_annots.push(sa);
                }
            }
            Ok(Event::Text(e)) => {
                let txt = e.unescape().unwrap_or_default().trim().to_string();
                if txt.is_empty() {
                    continue;
                }
                if let Some(top) = stack.last() {
                    match top.as_str() {
                        "SignatureMethod" => report.sign_method = txt,
                        "SignatureDateTime" => report.sign_date = txt,
                        "SignedValue" => report.signed_value_loc = Some(txt),
                        "BaseLoc" if stack.iter().any(|s| s == "Seal") => report.seal_loc = Some(txt),
                        "CheckValue" => cur_check_val = txt,
                        _ => {}
                    }
                }
            }
            Ok(Event::End(e)) => {
                let name = local_name(e.name().as_ref());
                if name == "Reference" && !cur_file_ref.is_empty() {
                    let check = verify_one_reference(
                        &cur_file_ref,
                        &cur_check_val,
                        &report.check_method,
                        &mut load_file,
                    );
                    report.references.push(check);
                    cur_file_ref.clear();
                    cur_check_val.clear();
                }
                stack.pop();
            }
            Ok(Event::Eof) => break,
            Err(err) => return Err(CryptoError::Xml(err.to_string())),
            _ => {}
        }
        buf.clear();
    }

    report.overall_valid = !report.references.is_empty()
        && report
            .references
            .iter()
            .all(|r| r.status == ReferenceStatus::Valid);

    Ok(report)
}

fn verify_one_reference<F>(
    file_ref: &str,
    expected_b64: &str,
    check_method: &str,
    load_file: &mut F,
) -> ReferenceCheck
where
    F: FnMut(&str) -> Option<Vec<u8>>,
{
    let Some(bytes) = load_file(file_ref) else {
        return ReferenceCheck {
            file_ref: file_ref.to_string(),
            expected_base64: expected_b64.to_string(),
            actual_base64: None,
            algorithm: check_method.to_string(),
            status: ReferenceStatus::MissingFile,
        };
    };

    let Ok((alg_name, digest)) = compute_digest(check_method, &bytes) else {
        return ReferenceCheck {
            file_ref: file_ref.to_string(),
            expected_base64: expected_b64.to_string(),
            actual_base64: None,
            algorithm: check_method.to_string(),
            status: ReferenceStatus::UnsupportedAlgorithm,
        };
    };

    let actual_b64 = base64::engine::general_purpose::STANDARD.encode(&digest);
    let clean_expected = expected_b64.replace(['\r', '\n', ' ', '\t'], "");
    let status = if actual_b64 == clean_expected {
        ReferenceStatus::Valid
    } else {
        ReferenceStatus::Mismatch
    };

    ReferenceCheck {
        file_ref: file_ref.to_string(),
        expected_base64: clean_expected,
        actual_base64: Some(actual_b64),
        algorithm: alg_name,
        status,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_sm3_digest_via_oid() {
        let (alg, bytes) = compute_digest("1.2.156.10197.1.401", b"abc").unwrap();
        assert_eq!(alg, "SM3");
        let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(
            hex,
            "66c7f0f462eeedd9d1f2d46bdc10e4e24167c4875cf2f7a2297da02b8f4ba8e0"
        );
    }

    #[test]
    fn test_detect_encryption() {
        let enc = detect_encryption(["OFD.xml", "Doc_0/Document.xml", "Encryptions.xml"]);
        assert!(enc.is_encrypted);
        let plain = detect_encryption(["OFD.xml", "Doc_0/Document.xml"]);
        assert!(!plain.is_encrypted);
    }
}
