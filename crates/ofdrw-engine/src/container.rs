//! ZIP archive container for reading OFD packages from memory or disk.

use std::collections::HashMap;
use std::io::{Cursor, Read};
use std::path::Path;
use std::sync::Mutex;

use zip::ZipArchive;

use crate::error::{OfdError, Result};
use crate::path::normalize_package_path;

/// Thread-safe OFD ZIP package container.
pub struct ZipContainer {
    archive: Mutex<ZipArchive<Cursor<Vec<u8>>>>,
    /// Normalized path -> actual zip entry name.
    exact_map: HashMap<String, String>,
    /// Lowercased normalized path -> actual zip entry name (fallback for non-conformant producers).
    lower_map: HashMap<String, String>,
    entry_list: Vec<String>,
}

impl ZipContainer {
    pub fn from_file(path: impl AsRef<Path>) -> Result<Self> {
        let bytes = std::fs::read(path)?;
        Self::from_bytes(bytes)
    }

    pub fn from_bytes(bytes: Vec<u8>) -> Result<Self> {
        let cursor = Cursor::new(bytes);
        let mut archive = ZipArchive::new(cursor).map_err(|e| OfdError::Zip(e.to_string()))?;

        let mut exact_map = HashMap::new();
        let mut lower_map = HashMap::new();
        let mut entry_list = Vec::with_capacity(archive.len());

        for i in 0..archive.len() {
            let file = archive
                .by_index(i)
                .map_err(|e| OfdError::Zip(e.to_string()))?;
            if file.is_dir() {
                continue;
            }
            let raw_name = file.name().to_string();
            if let Ok(norm) = normalize_package_path(&raw_name) {
                if !norm.is_empty() {
                    exact_map.insert(norm.clone(), raw_name.clone());
                    lower_map.entry(norm.to_ascii_lowercase()).or_insert_with(|| raw_name.clone());
                    entry_list.push(norm);
                }
            }
        }

        Ok(Self {
            archive: Mutex::new(archive),
            exact_map,
            lower_map,
            entry_list,
        })
    }

    pub fn entries(&self) -> &[String] {
        &self.entry_list
    }

    pub fn exists(&self, path: &str) -> bool {
        self.resolve_entry_name(path).is_some()
    }

    pub fn read_bytes(&self, path: &str) -> Result<Vec<u8>> {
        let Some(entry_name) = self.resolve_entry_name(path) else {
            return Err(OfdError::NotFound(path.to_string()));
        };
        let mut archive = self
            .archive
            .lock()
            .map_err(|_| OfdError::Zip("Archive mutex poisoned".to_string()))?;
        let mut file = archive
            .by_name(&entry_name)
            .map_err(|e| OfdError::Zip(e.to_string()))?;
        let mut buf = Vec::with_capacity(file.size() as usize);
        file.read_to_end(&mut buf)?;
        Ok(buf)
    }

    pub fn read_bytes_opt(&self, path: &str) -> Option<Vec<u8>> {
        self.read_bytes(path).ok()
    }

    fn resolve_entry_name(&self, path: &str) -> Option<String> {
        let norm = normalize_package_path(path).ok()?;
        if let Some(exact) = self.exact_map.get(&norm) {
            return Some(exact.clone());
        }
        self.lower_map.get(&norm.to_ascii_lowercase()).cloned()
    }
}
