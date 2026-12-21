//! Pure Rust OFD (GB/T 33190-2016) parsing, font resolution, text extraction, and 2D rendering engine.

pub mod container;
pub mod document;
pub mod error;
pub mod font;
pub mod model;
pub mod parser;
pub mod path;
pub mod path_parse;
pub mod pdf;
pub mod render;
pub mod xml_utils;

pub use document::{OfdDocument, RenderedPage};
pub use error::{OfdError, OfdWarning, Result};
pub use font::register_fallback_font_bytes;
pub use pdf::export_document_to_pdf;
pub use model::{
    AttachmentItem, BookmarkItem, Box2D, DocInfo, LayerKind, LayerVisibility, Matrix2D,
    OutlineItem, SearchHit, SignatureRef, TextSpan,
};
pub use ofdrw_crypto::{EncryptionInfo, ReferenceStatus, SignatureReport};
