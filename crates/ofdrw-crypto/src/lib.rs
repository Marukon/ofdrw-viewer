//! OFD cryptographic utilities: SM3/SHA-1/SHA-256 digest verification,
//! encryption detection, ASN.1 DER parsing, and electronic seal extraction.

pub mod asn1;
pub mod inspect;

pub use asn1::{extract_embedded_image, DerNode, DerTag};
pub use inspect::{
    compute_digest, detect_encryption, verify_signature_xml, CryptoError, EncryptionInfo,
    ReferenceCheck, ReferenceStatus, SignatureReport, StampAnnotInfo,
};
