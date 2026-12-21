//! SM4-CBC decryption helper (via RustCrypto `sm4` + `cbc` crates) and `Encryptions.xml` parser.

use cbc::cipher::{block_padding::Pkcs7, BlockDecryptMut, KeyIvInit};
use quick_xml::events::Event;
use quick_xml::Reader;
use serde::{Deserialize, Serialize};
use sm4::Sm4;

use crate::inspect::CryptoError;

type Sm4CbcDec = cbc::Decryptor<Sm4>;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EncryptionLayerInfo {
    pub id: String,
    pub encrypt_date: String,
    pub encrypt_scope: String,
    pub decrypt_seed_loc: String,
    pub entries_map_loc: String,
}

/// Decrypt an SM4-CBC ciphertext with PKCS#7 padding removal.
pub fn sm4_cbc_decrypt_pkcs7(key: &[u8; 16], iv: &[u8; 16], ciphertext: &[u8]) -> Result<Vec<u8>, CryptoError> {
    if ciphertext.is_empty() || ciphertext.len() % 16 != 0 {
        return Err(CryptoError::Xml("SM4-CBC 密文长度必须为 16 的倍数".to_string()));
    }
    let mut buf = ciphertext.to_vec();
    let plain = Sm4CbcDec::new(key.into(), iv.into())
        .decrypt_padded_mut::<Pkcs7>(&mut buf)
        .map_err(|_| CryptoError::Xml("SM4-CBC 解密或 PKCS#7 去填充失败（密钥或 IV 错误）".to_string()))?;
    Ok(plain.to_vec())
}

fn local_name(raw: &[u8]) -> String {
    let s = String::from_utf8_lossy(raw);
    match s.rsplit_once(':') {
        Some((_, name)) => name.to_string(),
        None => s.into_owned(),
    }
}

/// Parse OFD `Encryptions.xml` into a list of encryption layers.
pub fn parse_encryptions_xml(xml_bytes: &[u8]) -> Result<Vec<EncryptionLayerInfo>, CryptoError> {
    let mut reader = Reader::from_reader(xml_bytes);
    reader.config_mut().trim_text(true);
    let mut layers = Vec::new();
    let mut cur: Option<EncryptionLayerInfo> = None;
    let mut stack = Vec::new();
    let mut buf = Vec::new();

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => {
                let name = local_name(e.name().as_ref());
                if name == "EncryptInfo" {
                    let mut info = EncryptionLayerInfo {
                        id: String::new(),
                        encrypt_date: String::new(),
                        encrypt_scope: String::new(),
                        decrypt_seed_loc: String::new(),
                        entries_map_loc: String::new(),
                    };
                    for attr in e.attributes().flatten() {
                        if local_name(attr.key.as_ref()) == "ID" {
                            info.id = attr.unescape_value().unwrap_or_default().into_owned();
                        }
                    }
                    cur = Some(info);
                }
                stack.push(name);
            }
            Ok(Event::Text(e)) => {
                if let Some(ref mut info) = cur {
                    let txt = e.unescape().unwrap_or_default().trim().to_string();
                    if let Some(top) = stack.last() {
                        match top.as_str() {
                            "EncryptDate" => info.encrypt_date = txt,
                            "EncryptScope" => info.encrypt_scope = txt,
                            "DecryptSeedLoc" => info.decrypt_seed_loc = txt,
                            "EntriesMapLoc" => info.entries_map_loc = txt,
                            _ => {}
                        }
                    }
                }
            }
            Ok(Event::End(e)) => {
                let name = local_name(e.name().as_ref());
                if name == "EncryptInfo" {
                    if let Some(info) = cur.take() {
                        layers.push(info);
                    }
                }
                stack.pop();
            }
            Ok(Event::Eof) => break,
            Err(err) => return Err(CryptoError::Xml(err.to_string())),
            _ => {}
        }
        buf.clear();
    }
    Ok(layers)
}
