//! Lightweight XML DOM parser using `quick-xml` plus OFD value decoders.

use std::collections::HashMap;

use quick_xml::events::Event;
use quick_xml::Reader;

use crate::error::{OfdError, Result};
use crate::model::{Box2D, Matrix2D};

/// A namespace-stripped XML element node.
#[derive(Debug, Clone)]
pub struct XmlNode {
    pub name: String,
    pub attrs: HashMap<String, String>,
    pub children: Vec<XmlNode>,
    pub text: String,
}

impl XmlNode {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        // Strip UTF-8 BOM if present.
        let data = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
        let mut reader = Reader::from_reader(data);
        reader.config_mut().trim_text(false);

        let mut stack: Vec<XmlNode> = Vec::new();
        let mut root: Option<XmlNode> = None;
        let mut buf = Vec::new();

        loop {
            match reader.read_event_into(&mut buf) {
                Ok(Event::Start(e)) => {
                    let node = Self::from_start(&e);
                    stack.push(node);
                }
                Ok(Event::Empty(e)) => {
                    let node = Self::from_start(&e);
                    if let Some(parent) = stack.last_mut() {
                        parent.children.push(node);
                    } else {
                        root = Some(node);
                    }
                }
                Ok(Event::Text(e)) => {
                    if let Some(top) = stack.last_mut() {
                        match e.unescape() {
                            Ok(t) => top.text.push_str(&t),
                            Err(_) => top.text.push_str(&String::from_utf8_lossy(e.as_ref())),
                        }
                    }
                }
                Ok(Event::CData(e)) => {
                    if let Some(top) = stack.last_mut() {
                        if let Ok(t) = std::str::from_utf8(e.as_ref()) {
                            top.text.push_str(t);
                        }
                    }
                }
                Ok(Event::End(_)) => {
                    if let Some(node) = stack.pop() {
                        if let Some(parent) = stack.last_mut() {
                            parent.children.push(node);
                        } else {
                            root = Some(node);
                        }
                    }
                }
                Ok(Event::Eof) => break,
                Err(err) => return Err(OfdError::Xml(err.to_string())),
                _ => {}
            }
            buf.clear();
        }

        root.ok_or_else(|| OfdError::Xml("Empty XML document".to_string()))
    }

    fn from_start(e: &quick_xml::events::BytesStart<'_>) -> Self {
        let name = strip_ns(e.name().as_ref());
        let mut attrs = HashMap::new();
        for attr in e.attributes().flatten() {
            let key = strip_ns(attr.key.as_ref());
            let val = attr
                .unescape_value()
                .map(|c| c.into_owned())
                .unwrap_or_default();
            attrs.insert(key, val);
        }
        Self {
            name,
            attrs,
            children: Vec::new(),
            text: String::new(),
        }
    }

    pub fn attr(&self, key: &str) -> Option<&str> {
        self.attrs.get(key).map(|s| s.as_str())
    }

    pub fn attr_f64(&self, key: &str) -> Option<f64> {
        self.attr(key).and_then(|s| s.trim().parse::<f64>().ok())
    }

    pub fn attr_bool(&self, key: &str) -> Option<bool> {
        self.attr(key).and_then(|s| match s.trim().to_ascii_lowercase().as_str() {
            "true" | "1" => Some(true),
            "false" | "0" => Some(false),
            _ => None,
        })
    }

    pub fn child(&self, name: &str) -> Option<&XmlNode> {
        self.children.iter().find(|c| c.name == name)
    }

    pub fn children_named<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a XmlNode> {
        self.children.iter().filter(move |c| c.name == name)
    }

    pub fn child_text(&self, name: &str) -> Option<String> {
        self.child(name).map(|c| c.text.trim().to_string()).filter(|s| !s.is_empty())
    }

    pub fn trimmed_text(&self) -> &str {
        self.text.trim()
    }
}

fn strip_ns(raw: &[u8]) -> String {
    let s = String::from_utf8_lossy(raw);
    match s.rsplit_once(':') {
        Some((_, local)) => local.to_string(),
        None => s.into_owned(),
    }
}

pub fn parse_f64_list(raw: &str) -> Vec<f64> {
    raw.split(|c: char| c.is_ascii_whitespace() || c == ',')
        .filter(|s| !s.is_empty())
        .filter_map(|s| s.parse::<f64>().ok())
        .filter(|v| v.is_finite())
        .collect()
}

pub fn parse_box(raw: &str) -> Option<Box2D> {
    let nums = parse_f64_list(raw);
    if nums.len() >= 4 {
        Some(Box2D::new(nums[0], nums[1], nums[2], nums[3]))
    } else {
        None
    }
}

pub fn parse_point(raw: &str) -> Option<(f64, f64)> {
    let nums = parse_f64_list(raw);
    if nums.len() >= 2 {
        Some((nums[0], nums[1]))
    } else {
        None
    }
}

pub fn parse_matrix(raw: &str) -> Option<Matrix2D> {
    let nums = parse_f64_list(raw);
    if nums.len() >= 6 {
        Some(Matrix2D {
            a: nums[0],
            b: nums[1],
            c: nums[2],
            d: nums[3],
            e: nums[4],
            f: nums[5],
        })
    } else {
        None
    }
}

/// Expand OFD `ST_Array` with `g <count> <value>` repetition syntax.
/// Example: `"0 g 3 5 2"` -> `[0.0, 5.0, 5.0, 5.0, 2.0]`.
pub fn parse_delta_array(raw: &str) -> Vec<f64> {
    const MAX_LEN: usize = 100_000;
    let tokens: Vec<&str> = raw
        .split(|c: char| c.is_ascii_whitespace() || c == ',')
        .filter(|s| !s.is_empty())
        .collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < tokens.len() && out.len() < MAX_LEN {
        let tok = tokens[i];
        if tok == "g" || tok == "G" {
            if i + 2 < tokens.len() {
                if let (Ok(count), Ok(val)) = (tokens[i + 1].parse::<usize>(), tokens[i + 2].parse::<f64>()) {
                    if val.is_finite() {
                        let expand = count.min(MAX_LEN.saturating_sub(out.len()));
                        out.extend(std::iter::repeat_n(val, expand));
                    }
                }
                i += 3;
                continue;
            }
            break;
        }
        if let Ok(val) = tok.parse::<f64>() {
            if val.is_finite() {
                out.push(val);
            }
        }
        i += 1;
    }
    out
}

pub fn parse_u32_list(raw: &str) -> Vec<u32> {
    raw.split(|c: char| c.is_ascii_whitespace() || c == ',')
        .filter(|s| !s.is_empty())
        .filter_map(|s| s.parse::<u32>().ok())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_delta_array() {
        assert_eq!(parse_delta_array("0 g 3 5 2"), vec![0.0, 5.0, 5.0, 5.0, 2.0]);
        assert_eq!(parse_delta_array("g 2 3.5, 4"), vec![3.5, 3.5, 4.0]);
    }
}
