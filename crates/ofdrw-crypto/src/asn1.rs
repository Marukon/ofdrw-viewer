//! Minimal ASN.1 DER reader for inspecting OFD electronic seals (SESv1/SESv4) and certificates.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DerTag(pub u8);

impl DerTag {
    pub const INTEGER: Self = Self(0x02);
    pub const BIT_STRING: Self = Self(0x03);
    pub const OCTET_STRING: Self = Self(0x04);
    pub const OID: Self = Self(0x06);
    pub const UTF8_STRING: Self = Self(0x0c);
    pub const PRINTABLE_STRING: Self = Self(0x13);
    pub const IA5_STRING: Self = Self(0x16);
    pub const UTC_TIME: Self = Self(0x17);
    pub const GENERALIZED_TIME: Self = Self(0x18);
    pub const SEQUENCE: Self = Self(0x30);
    pub const SET: Self = Self(0x31);

    pub fn is_constructed(self) -> bool {
        (self.0 & 0x20) != 0
    }
}

#[derive(Debug, Clone, Copy)]
pub struct DerNode<'a> {
    pub tag: DerTag,
    pub value: &'a [u8],
    pub total: &'a [u8],
}

impl<'a> DerNode<'a> {
    /// Parse a single DER TLV element from the start of `input`.
    /// Returns the parsed node and the remaining slice.
    pub fn parse(input: &'a [u8]) -> Option<(Self, &'a [u8])> {
        let &tag_byte = input.first()?;
        let rest = &input[1..];
        let (len, after_len) = parse_length(rest)?;
        if after_len.len() < len {
            return None;
        }
        let header_len = input.len() - after_len.len();
        let value = &after_len[..len];
        let total = &input[..header_len + len];
        let remaining = &after_len[len..];
        Some((
            Self {
                tag: DerTag(tag_byte),
                value,
                total,
            },
            remaining,
        ))
    }

    /// Iterate direct child elements if this node is constructed or holds nested DER.
    pub fn children(self) -> Vec<DerNode<'a>> {
        let mut out = Vec::new();
        let mut cur = self.value;
        while let Some((node, rem)) = Self::parse(cur) {
            out.push(node);
            cur = rem;
        }
        out
    }

    /// Decode a DER OCTET STRING or string tag as UTF-8 text if possible.
    pub fn as_utf8(self) -> Option<&'a str> {
        std::str::from_utf8(self.value).ok()
    }

    /// Decode a DER OBJECT IDENTIFIER into dotted decimal form (e.g. `"1.2.156.10197.1.401"`).
    pub fn as_oid(self) -> Option<String> {
        if self.tag != DerTag::OID || self.value.is_empty() {
            return None;
        }
        let first = self.value[0];
        let mut parts = vec![(first / 40) as u64, (first % 40) as u64];
        let mut acc: u64 = 0;
        let mut in_arc = false;
        for &b in &self.value[1..] {
            in_arc = true;
            acc = acc.checked_shl(7)?.checked_add((b & 0x7f) as u64)?;
            if (b & 0x80) == 0 {
                parts.push(acc);
                acc = 0;
                in_arc = false;
            }
        }
        if in_arc {
            return None;
        }
        Some(
            parts
                .into_iter()
                .map(|p| p.to_string())
                .collect::<Vec<_>>()
                .join("."),
        )
    }
}

fn parse_length(input: &[u8]) -> Option<(usize, &[u8])> {
    let &first = input.first()?;
    let rest = &input[1..];
    if (first & 0x80) == 0 {
        return Some((first as usize, rest));
    }
    let num_bytes = (first & 0x7f) as usize;
    if num_bytes == 0 || num_bytes > std::mem::size_of::<usize>() || rest.len() < num_bytes {
        return None;
    }
    let mut len = 0usize;
    for &b in &rest[..num_bytes] {
        len = (len << 8) | (b as usize);
    }
    Some((len, &rest[num_bytes..]))
}

/// Extract an embedded seal image (PNG / JPEG / GIF / BMP / OFD) by scanning DER octet strings
/// inside an OFD `SignedValue.dat` / `SES_Signature` structure.
pub fn extract_embedded_image(data: &[u8]) -> Option<(&'static str, Vec<u8>)> {
    fn walk(bytes: &[u8], depth: usize) -> Option<(&'static str, Vec<u8>)> {
        if depth > 10 || bytes.is_empty() {
            return None;
        }
        let mut cur = bytes;
        while let Some((node, rem)) = DerNode::parse(cur) {
            if node.tag == DerTag::OCTET_STRING || node.tag == DerTag::BIT_STRING {
                let payload = if node.tag == DerTag::BIT_STRING && !node.value.is_empty() {
                    &node.value[1..]
                } else {
                    node.value
                };
                if let Some(ext) = sniff_image_format(payload) {
                    return Some((ext, payload.to_vec()));
                }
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

fn sniff_image_format(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("png")
    } else if bytes.starts_with(b"\xff\xd8\xff") {
        Some("jpg")
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some("gif")
    } else if bytes.len() > 2 && bytes[0] == b'B' && bytes[1] == b'M' {
        Some("bmp")
    } else if bytes.len() > 12 && bytes.starts_with(b"RIFF") && &bytes[8..12] == b"WEBP" {
        Some("webp")
    } else if bytes.starts_with(b"II*\x00") || bytes.starts_with(b"MM\x00*") {
        Some("tiff")
    } else if bytes.len() > 22 && bytes.starts_with(b"PK\x03\x04") {
        Some("ofd")
    } else {
        None
    }
}
