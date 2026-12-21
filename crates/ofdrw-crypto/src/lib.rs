//! OFD cryptographic utilities: SM3/SHA-1/SHA-256 digest verification,
//! SM4-CBC decryption, Encryptions.xml parsing, ASN.1 DER & X.509 metadata parsing,
//! and electronic seal extraction.

pub mod asn1;
pub mod cert;
pub mod decrypt;
pub mod inspect;

pub use asn1::{extract_embedded_image, DerNode, DerTag};
pub use cert::{extract_cert_summary, try_parse_x509_cert, CertSummary};
pub use decrypt::{parse_encryptions_xml, sm4_cbc_decrypt_pkcs7, EncryptionLayerInfo};
pub use inspect::{
    compute_digest, detect_encryption, verify_signature_xml, CryptoError, EncryptionInfo,
    ReferenceCheck, ReferenceStatus, SignatureReport, StampAnnotInfo,
};
