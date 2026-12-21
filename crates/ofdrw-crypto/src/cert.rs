//! Lightweight DER X.509 certificate metadata parser (Subject, Issuer, Serial, Validity).

use serde::{Deserialize, Serialize};

use crate::asn1::{DerNode, DerTag};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CertSummary {
    pub serial_hex: String,
    pub issuer: String,
    pub subject: String,
    pub not_before: String,
    pub not_after: String,
}

/// Scan a DER blob (e.g. `SignedValue.dat` or `Seal.esl`) for an embedded X.509 certificate
/// and extract its readable summary metadata.
pub fn extract_cert_summary(data: &[u8]) -> Option<CertSummary> {
    fn walk(bytes: &[u8], depth: usize) -> Option<CertSummary> {
        if depth > 8 || bytes.is_empty() {
            return None;
        }
        let mut cur = bytes;
        while let Some((node, rem)) = DerNode::parse(cur) {
            if node.tag == DerTag::SEQUENCE {
                if let Some(summary) = try_parse_x509_cert(node) {
                    return Some(summary);
                }
                if let Some(found) = walk(node.value, depth + 1) {
                    return Some(found);
                }
            } else if node.tag == DerTag::OCTET_STRING || node.tag == DerTag::BIT_STRING {
                let payload = if node.tag == DerTag::BIT_STRING && !node.value.is_empty() {
                    &node.value[1..]
                } else {
                    node.value
                };
                if let Some(found) = walk(payload, depth + 1) {
                    return Some(found);
                }
            } else if node.tag.is_constructed() {
                if let Some(found) = walk(node.value, depth + 1) {
                    return Some(found);
                }
            }
            cur = rem;
        }
        None
    }
    walk(data, 0)
}

/// Attempt to parse a DER SEQUENCE as an X.509 Certificate:
/// `SEQUENCE { tbsCertificate, signatureAlgorithm, signatureValue }`.
pub fn try_parse_x509_cert(cert_seq: DerNode<'_>) -> Option<CertSummary> {
    if cert_seq.tag != DerTag::SEQUENCE {
        return None;
    }
    let top = cert_seq.children();
    if top.len() != 3
        || top[0].tag != DerTag::SEQUENCE
        || top[1].tag != DerTag::SEQUENCE
        || top[2].tag != DerTag::BIT_STRING
    {
        return None;
    }
    let tbs = top[0].children();
    if tbs.len() < 6 {
        return None;
    }
    // Optional explicit [0] version tag (0xa0)
    let offset = if tbs[0].tag.0 == 0xa0 { 1 } else { 0 };
    if tbs.len() < offset + 5 {
        return None;
    }
    let serial_node = tbs[offset];
    let sig_alg_node = tbs[offset + 1];
    let issuer_node = tbs[offset + 2];
    let validity_node = tbs[offset + 3];
    let subject_node = tbs[offset + 4];

    if serial_node.tag != DerTag::INTEGER
        || sig_alg_node.tag != DerTag::SEQUENCE
        || issuer_node.tag != DerTag::SEQUENCE
        || validity_node.tag != DerTag::SEQUENCE
        || subject_node.tag != DerTag::SEQUENCE
    {
        return None;
    }

    let val_kids = validity_node.children();
    if val_kids.len() < 2
        || (val_kids[0].tag != DerTag::UTC_TIME && val_kids[0].tag != DerTag::GENERALIZED_TIME)
        || (val_kids[1].tag != DerTag::UTC_TIME && val_kids[1].tag != DerTag::GENERALIZED_TIME)
    {
        return None;
    }

    let serial_hex = serial_node
        .value
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect::<String>();
    let issuer = format_dn(issuer_node);
    let subject = format_dn(subject_node);
    if issuer.is_empty() && subject.is_empty() {
        return None;
    }
    let not_before = format_asn1_time(val_kids[0]);
    let not_after = format_asn1_time(val_kids[1]);

    Some(CertSummary {
        serial_hex,
        issuer,
        subject,
        not_before,
        not_after,
    })
}

fn format_dn(seq: DerNode<'_>) -> String {
    let mut parts = Vec::new();
    for rdn in seq.children() {
        if rdn.tag != DerTag::SET {
            continue;
        }
        for atv in rdn.children() {
            if atv.tag != DerTag::SEQUENCE {
                continue;
            }
            let kids = atv.children();
            if kids.len() < 2 {
                continue;
            }
            let Some(oid) = kids[0].as_oid() else { continue; };
            let short = match oid.as_str() {
                "2.5.4.3" => "CN",
                "2.5.4.10" => "O",
                "2.5.4.11" => "OU",
                "2.5.4.6" => "C",
                _ => continue,
            };
            if let Some(val) = kids[1].as_utf8() {
                let trimmed = val.trim();
                if !trimmed.is_empty() {
                    parts.push(format!("{short}={trimmed}"));
                }
            }
        }
    }
    parts.join(", ")
}

fn format_asn1_time(node: DerNode<'_>) -> String {
    let raw = node.as_utf8().unwrap_or("").trim();
    if node.tag == DerTag::UTC_TIME && raw.len() >= 12 {
        let yy: u32 = raw[0..2].parse().unwrap_or(0);
        let year = if yy >= 50 { 1900 + yy } else { 2000 + yy };
        format!("{year:04}-{}-{} {}:{}:{}", &raw[2..4], &raw[4..6], &raw[6..8], &raw[8..10], &raw[10..12])
    } else if node.tag == DerTag::GENERALIZED_TIME && raw.len() >= 14 {
        format!("{}-{}-{} {}:{}:{}", &raw[0..4], &raw[4..6], &raw[6..8], &raw[8..10], &raw[10..12], &raw[12..14])
    } else {
        raw.to_string()
    }
}
