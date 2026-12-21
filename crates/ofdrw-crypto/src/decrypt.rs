//! Full OFD password decryption pipeline (GB/T 32918.3 SM3 KDF + SM4-CBC +
//! `Encryptions.xml` / `decryptseed.dat` / `entriesmap.dat`) matching the original TS crypto package.

use std::collections::HashMap;

use base64::Engine;
use cbc::cipher::{block_padding::Pkcs7, BlockDecryptMut, KeyIvInit};
use quick_xml::events::Event;
use quick_xml::Reader;
use serde::{Deserialize, Serialize};
use sha1::Digest as _;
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

#[derive(Debug, Clone)]
pub struct SeedUserInfo {
    pub user_name: String,
    pub is_certificate: bool,
    pub iv: [u8; 16],
    pub encrypted_wk: Vec<u8>,
}

#[derive(Debug, Clone)]
pub struct EntryMapping {
    pub plain_path: String,
    pub enc_path: String,
}

#[derive(Debug, Clone)]
pub struct DecryptResult {
    pub files: HashMap<String, Vec<u8>>,
    pub decrypted_count: usize,
    pub matched_user: String,
}

/// Derive a key using GB/T 32918.3-2016 §5.4.3 SM3-based KDF.
pub fn kdf_sm3(z: &[u8], klen: usize) -> Result<Vec<u8>, CryptoError> {
    if klen == 0 || klen > 4096 {
        return Err(CryptoError::Xml("KDF 密钥长度超出范围 (1..4096)".to_string()));
    }
    let mut counter: u32 = 1;
    for _attempt in 0..2 {
        let mut out = Vec::with_capacity(klen + 32);
        while out.len() < klen {
            let mut h = sm3::Sm3::new();
            h.update(z);
            h.update(counter.to_be_bytes());
            out.extend_from_slice(&h.finalize());
            counter = counter
                .checked_add(1)
                .ok_or_else(|| CryptoError::Xml("KDF 计数器溢出".to_string()))?;
        }
        out.truncate(klen);
        if out.iter().any(|&b| b != 0) {
            return Ok(out);
        }
    }
    Err(CryptoError::Xml("KDF 派生结果为空密钥".to_string()))
}

/// Derive the 16-byte KEK for OFD password encryption (`KDF(SM3, utf8(password), 16)`).
pub fn derive_password_key(password: &str) -> Result<[u8; 16], CryptoError> {
    if password.is_empty() {
        return Err(CryptoError::Xml("口令不能为空".to_string()));
    }
    let raw = kdf_sm3(password.as_bytes(), 16)?;
    let key: [u8; 16] = raw
        .try_into()
        .map_err(|_| CryptoError::Xml("派生密钥长度异常".to_string()))?;
    Ok(key)
}

/// Decrypt an SM4-CBC ciphertext with PKCS#7 padding removal.
pub fn sm4_cbc_decrypt_pkcs7(
    key: &[u8; 16],
    iv: &[u8; 16],
    ciphertext: &[u8],
) -> Result<Vec<u8>, CryptoError> {
    if ciphertext.is_empty() || ciphertext.len() % 16 != 0 {
        return Err(CryptoError::Xml("SM4-CBC 密文长度必须为 16 的倍数".to_string()));
    }
    let mut buf = ciphertext.to_vec();
    let plain = Sm4CbcDec::new(key.into(), iv.into())
        .decrypt_padded_mut::<Pkcs7>(&mut buf)
        .map_err(|_| CryptoError::Xml("SM4-CBC 解密或 PKCS#7 去填充失败（口令或密钥错误）".to_string()))?;
    Ok(plain.to_vec())
}

fn local_name(raw: &[u8]) -> String {
    let s = String::from_utf8_lossy(raw);
    match s.rsplit_once(':') {
        Some((_, name)) => name.to_string(),
        None => s.into_owned(),
    }
}

fn norm_path(p: &str) -> String {
    p.trim()
        .replace('\\', "/")
        .trim_start_matches('/')
        .to_string()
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
                        decrypt_seed_loc: "decryptseed.dat".to_string(),
                        entries_map_loc: "entriesmap.dat".to_string(),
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
                    if !txt.is_empty() {
                        if let Some(top) = stack.last() {
                            match top.as_str() {
                                "EncryptDate" => info.encrypt_date = txt,
                                "EncryptScope" => info.encrypt_scope = txt,
                                "DecryptSeedLoc" => info.decrypt_seed_loc = norm_path(&txt),
                                "EntriesMapLoc" => info.entries_map_loc = norm_path(&txt),
                                _ => {}
                            }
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

/// Parse `decryptseed.dat` XML into user credential entries.
pub fn parse_decrypt_seed_xml(xml_bytes: &[u8]) -> Result<Vec<SeedUserInfo>, CryptoError> {
    let mut reader = Reader::from_reader(xml_bytes);
    reader.config_mut().trim_text(true);
    let mut users = Vec::new();
    let mut cur_name: Option<String> = None;
    let mut cur_iv = String::new();
    let mut cur_wk = String::new();
    let mut cur_is_cert = false;
    let mut stack = Vec::new();
    let mut buf = Vec::new();

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => {
                let name = local_name(e.name().as_ref());
                if name == "UserInfo" {
                    cur_name = e
                        .attributes()
                        .flatten()
                        .find(|a| local_name(a.key.as_ref()) == "UserName")
                        .map(|a| a.unescape_value().unwrap_or_default().into_owned());
                    cur_iv.clear();
                    cur_wk.clear();
                    cur_is_cert = false;
                } else if name == "UserCert" {
                    cur_is_cert = true;
                }
                stack.push(name);
            }
            Ok(Event::Text(e)) => {
                if cur_name.is_some() {
                    let txt = e.unescape().unwrap_or_default().trim().to_string();
                    if let Some(top) = stack.last() {
                        match top.as_str() {
                            "IVValue" => cur_iv.push_str(&txt),
                            "EncryptedWK" => cur_wk.push_str(&txt),
                            _ => {}
                        }
                    }
                }
            }
            Ok(Event::End(e)) => {
                let name = local_name(e.name().as_ref());
                if name == "UserInfo" {
                    if let Some(user_name) = cur_name.take() {
                        let iv_raw = base64::engine::general_purpose::STANDARD
                            .decode(cur_iv.replace(['\r', '\n', ' ', '\t'], ""))
                            .map_err(|_| CryptoError::Xml(format!("用户 {user_name} IVValue 不是合法 Base64")))?;
                        let iv: [u8; 16] = iv_raw
                            .try_into()
                            .map_err(|_| CryptoError::Xml(format!("用户 {user_name} IV 长度不是 16 字节")))?;
                        let encrypted_wk = base64::engine::general_purpose::STANDARD
                            .decode(cur_wk.replace(['\r', '\n', ' ', '\t'], ""))
                            .map_err(|_| CryptoError::Xml(format!("用户 {user_name} EncryptedWK 不是合法 Base64")))?;
                        users.push(SeedUserInfo {
                            user_name,
                            is_certificate: cur_is_cert,
                            iv,
                            encrypted_wk,
                        });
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
    Ok(users)
}

/// Parse `entriesmap.dat` (attempts SM4-CBC decryption first, then plaintext UTF-8 XML fallback).
pub fn parse_entries_map(
    bytes: &[u8],
    fek: &[u8; 16],
    iv: &[u8; 16],
) -> Result<Vec<EntryMapping>, CryptoError> {
    if let Ok(decrypted) = sm4_cbc_decrypt_pkcs7(fek, iv, bytes) {
        if let Ok(mappings) = read_entries_map_xml(&decrypted) {
            return Ok(mappings);
        }
    }
    read_entries_map_xml(bytes)
}

fn read_entries_map_xml(xml_bytes: &[u8]) -> Result<Vec<EntryMapping>, CryptoError> {
    let mut reader = Reader::from_reader(xml_bytes);
    reader.config_mut().trim_text(true);
    let mut out = Vec::new();
    let mut buf = Vec::new();

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) | Ok(Event::Empty(e)) => {
                let name = local_name(e.name().as_ref());
                if name == "Entry" || name == "File" {
                    let mut plain_path = String::new();
                    let mut enc_path = String::new();
                    for attr in e.attributes().flatten() {
                        match local_name(attr.key.as_ref()).as_str() {
                            "Path" => plain_path = norm_path(&attr.unescape_value().unwrap_or_default()),
                            "EPath" => enc_path = norm_path(&attr.unescape_value().unwrap_or_default()),
                            _ => {}
                        }
                    }
                    if !plain_path.is_empty() && !enc_path.is_empty() {
                        out.push(EntryMapping {
                            plain_path,
                            enc_path,
                        });
                    }
                }
            }
            Ok(Event::Eof) => break,
            Err(err) => return Err(CryptoError::Xml(err.to_string())),
            _ => {}
        }
        buf.clear();
    }
    if out.is_empty() {
        return Err(CryptoError::Xml("entriesmap.dat 未包含有效映射".to_string()));
    }
    Ok(out)
}

/// Decrypt an encrypted OFD archive's file map using a password (tries matching `user_name`
/// or the first compatible password user in each layer).
pub fn decrypt_ofd_entries(
    raw_entries: &HashMap<String, Vec<u8>>,
    password: &str,
    preferred_user: Option<&str>,
) -> Result<DecryptResult, CryptoError> {
    let kek = derive_password_key(password)?;

    let enc_xml = raw_entries
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("Encryptions.xml"))
        .map(|(_, v)| v.as_slice())
        .ok_or_else(|| CryptoError::Xml("缺少 Encryptions.xml".to_string()))?;

    let layers = parse_encryptions_xml(enc_xml)?;
    if layers.is_empty() {
        return Err(CryptoError::Xml("Encryptions.xml 未包含任何加密层".to_string()));
    }

    let mut files = raw_entries.clone();
    let mut total_decrypted = 0usize;
    let mut last_user = String::new();

    for layer in &layers {
        let seed_bytes = files
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(&layer.decrypt_seed_loc))
            .map(|(_, v)| v.clone())
            .ok_or_else(|| CryptoError::Xml(format!("缺少解密种子文件: {}", layer.decrypt_seed_loc)))?;

        let users = parse_decrypt_seed_xml(&seed_bytes)?;
        let candidates: Vec<&SeedUserInfo> = users
            .iter()
            .filter(|u| !u.is_certificate)
            .filter(|u| preferred_user.map(|n| n.is_empty() || u.user_name == n).unwrap_or(true))
            .collect();

        if candidates.is_empty() {
            return Err(CryptoError::Xml("当前加密层未找到匹配的口令用户".to_string()));
        }

        let mut recovered: Option<(&SeedUserInfo, [u8; 16])> = None;
        for u in candidates {
            if let Ok(fek_vec) = sm4_cbc_decrypt_pkcs7(&kek, &u.iv, &u.encrypted_wk) {
                if let Ok(fek) = <[u8; 16]>::try_from(fek_vec) {
                    recovered = Some((u, fek));
                    break;
                }
            }
        }
        let (user, fek) = recovered
            .ok_or_else(|| CryptoError::Xml("口令错误，无法解密文件密钥 (FEK)".to_string()))?;
        last_user = user.user_name.clone();

        let map_bytes = files
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(&layer.entries_map_loc))
            .map(|(_, v)| v.clone())
            .ok_or_else(|| CryptoError::Xml(format!("缺少条目映射文件: {}", layer.entries_map_loc)))?;

        let mappings = parse_entries_map(&map_bytes, &fek, &user.iv)?;
        for m in mappings {
            let key_opt = files
                .keys()
                .find(|k| k.eq_ignore_ascii_case(&m.enc_path))
                .cloned();
            if let Some(ek) = key_opt {
                if let Some(cipher) = files.remove(&ek) {
                    let plain = sm4_cbc_decrypt_pkcs7(&fek, &user.iv, &cipher)?;
                    files.insert(m.plain_path, plain);
                    total_decrypted += 1;
                }
            }
        }

        // Hide encryption metadata entries in plaintext output
        files.retain(|k, _| {
            !k.eq_ignore_ascii_case(&layer.decrypt_seed_loc)
                && !k.eq_ignore_ascii_case(&layer.entries_map_loc)
        });
    }

    files.retain(|k, _| !k.eq_ignore_ascii_case("Encryptions.xml"));

    Ok(DecryptResult {
        files,
        decrypted_count: total_decrypted,
        matched_user: last_user,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_kdf_sm3_deterministic() {
        let k1 = derive_password_key("123456").unwrap();
        let k2 = derive_password_key("123456").unwrap();
        assert_eq!(k1, k2);
        assert_eq!(k1.len(), 16);
        assert!(k1.iter().any(|&b| b != 0));
    }

    #[test]
    fn test_kdf_rejects_empty_password() {
        assert!(derive_password_key("").is_err());
    }
}
