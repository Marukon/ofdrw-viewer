//! OFD cryptographic utilities: SM3/SHA-1/SHA-256 digest verification,
//! SM2 signature verification, SM4-CBC decryption pipeline, Encryptions.xml parsing,
//! ASN.1 DER & X.509 metadata parsing, and electronic seal extraction.

pub mod asn1;
pub mod cert;
pub mod decrypt;
pub mod inspect;
pub mod sm2_verify;

pub use asn1::{extract_embedded_image, DerNode, DerTag};
pub use cert::{extract_cert_summary, try_parse_x509_cert, CertSummary};
pub use decrypt::{
    decrypt_ofd_entries, derive_password_key, kdf_sm3, parse_decrypt_seed_xml,
    parse_encryptions_xml, parse_entries_map, sm4_cbc_decrypt_pkcs7, DecryptResult,
    EncryptionLayerInfo, EntryMapping, SeedUserInfo,
};
pub use inspect::{
    compute_digest, detect_encryption, verify_signature_xml, CryptoError, EncryptionInfo,
    ReferenceCheck, ReferenceStatus, SignatureReport, StampAnnotInfo,
};
pub use sm2_verify::verify_sm2_signature;
