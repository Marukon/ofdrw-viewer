//! SM2 signature verification helper using RustCrypto `sm2` (GM/T 0003-2012).

use sm2::dsa::{signature::Verifier, Signature, VerifyingKey};
use sm2::PublicKey;

use crate::inspect::CryptoError;

/// Verify an SM2 signature over `message` using a SEC1 public key (65-byte uncompressed `0x04||X||Y`
/// or 33-byte compressed) and a DER-encoded or 64-byte raw `r||s` signature.
pub fn verify_sm2_signature(
    sec1_pubkey: &[u8],
    message: &[u8],
    sig_bytes: &[u8],
    dist_id: &str,
) -> Result<bool, CryptoError> {
    let pubkey = PublicKey::from_sec1_bytes(sec1_pubkey)
        .map_err(|e| CryptoError::Xml(format!("SM2 公钥格式无效: {e}")))?;
    let vk = VerifyingKey::new(dist_id, pubkey)
        .map_err(|e| CryptoError::Xml(format!("构造 SM2 VerifyingKey 失败: {e}")))?;

    let sig = if sig_bytes.len() == 64 {
        Signature::from_slice(sig_bytes)
            .map_err(|e| CryptoError::Xml(format!("SM2 裸签名解析失败: {e}")))?
    } else {
        Signature::from_der(sig_bytes)
            .map_err(|e| CryptoError::Xml(format!("SM2 DER 签名解析失败: {e}")))?
    };

    Ok(vk.verify(message, &sig).is_ok())
}
