use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct UploadChunkState {
    pub index: usize,
    pub offset: u64,
    pub size: usize,
    pub completed: bool,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct UploadManifest {
    pub file: PathBuf,
    pub file_size: u64,
    pub url: String,
    pub chunks: Vec<UploadChunkState>,
    pub created_at: String,
    pub updated_at: String,
}

impl UploadManifest {
    /// Sidecar path, e.g. `secret.zip` -> `secret.zip.onionrush-upload-resume.json`
    pub fn path_for(file: &Path) -> PathBuf {
        let mut name = file.as_os_str().to_owned();
        name.push(".onionrush-upload-resume.json");
        PathBuf::from(name)
    }

    pub fn fresh(
        file: &Path,
        file_size: u64,
        url: &str,
        chunks: &[crate::upload::UploadChunk],
    ) -> UploadManifest {
        let now = chrono::Utc::now().to_rfc3339();
        UploadManifest {
            file: file.to_path_buf(),
            file_size,
            url: url.to_string(),
            chunks: chunks
                .iter()
                .map(|c| UploadChunkState {
                    index: c.index,
                    offset: c.offset,
                    size: c.size,
                    completed: false,
                })
                .collect(),
            created_at: now.clone(),
            updated_at: now,
        }
    }

    pub fn load(file: &Path) -> Option<UploadManifest> {
        let path = Self::path_for(file);
        let data = std::fs::read_to_string(&path).ok()?;
        serde_json::from_str(&data).ok()
    }

    /// Only trust a loaded manifest if it's for the same file, same size, and
    /// same destination URL -- otherwise the persisted offsets/sizes don't mean
    /// anything for this run.
    pub fn matches(&self, file: &Path, file_size: u64, url: &str) -> bool {
        self.file.as_path() == file && self.file_size == file_size && self.url == url
    }

    pub fn save(&mut self, file: &Path) -> Result<()> {
        self.updated_at = chrono::Utc::now().to_rfc3339();
        let path = Self::path_for(file);
        let tmp = path.with_extension("json.tmp");
        let data = serde_json::to_string_pretty(self)?;
        std::fs::write(&tmp, data)?;
        std::fs::rename(&tmp, &path)?; // atomic on same filesystem
        Ok(())
    }

    pub fn delete(file: &Path) {
        let _ = std::fs::remove_file(Self::path_for(file));
    }

    pub fn mark_completed(&mut self, index: usize) {
        if let Some(c) = self.chunks.iter_mut().find(|c| c.index == index) {
            c.completed = true;
        }
    }

    pub fn pending_indices(&self) -> HashSet<usize> {
        self.chunks
            .iter()
            .filter(|c| !c.completed)
            .map(|c| c.index)
            .collect()
    }

    pub fn completed_count(&self) -> usize {
        self.chunks.iter().filter(|c| c.completed).count()
    }
}