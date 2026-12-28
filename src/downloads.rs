// src/downloads.rs
use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq)]
pub enum DownloadStatus {
    InProgress,
    Completed,
    Failed,
}

pub struct DownloadItem {
    pub id: usize,
    pub filename: String,
    pub path: PathBuf,
    pub progress: f64,
    pub status: DownloadStatus,
}

pub struct Downloads {
    pub items: Vec<DownloadItem>,
    pub next_id: usize,
}

impl Downloads {
    pub fn new() -> Self {
        Self {
            items: Vec::new(),
            next_id: 1,
        }
    }

    pub fn add(&mut self, filename: String, path: PathBuf) -> usize {
        let id = self.next_id;
        self.next_id += 1;
        self.items.push(DownloadItem {
            id,
            filename,
            path,
            progress: 0.0,
            status: DownloadStatus::InProgress,
        });
        id
    }

    pub fn update_progress(&mut self, id: usize, progress: f64) {
        if let Some(item) = self.items.iter_mut().find(|i| i.id == id) {
            item.progress = progress;
        }
    }

    pub fn mark_finished(&mut self, id: usize) {
        if let Some(item) = self.items.iter_mut().find(|i| i.id == id) {
            item.progress = 1.0;
            item.status = DownloadStatus::Completed;
        }
    }

    pub fn mark_failed(&mut self, id: usize) {
        if let Some(item) = self.items.iter_mut().find(|i| i.id == id) {
            item.status = DownloadStatus::Failed;
        }
    }

    pub fn get(&self, id: usize) -> Option<&DownloadItem> {
        self.items.iter().find(|item| item.id == id)
    }

    pub fn remove(&mut self, id: usize) {
        self.items.retain(|item| item.id != id);
    }

    pub fn clear_finished(&mut self) {
        self.items
            .retain(|item| item.status == DownloadStatus::InProgress);
    }
}

/// Папка data/downloads внутри папки проекта (создаётся при необходимости).
pub fn downloads_dir() -> PathBuf {
    let dir = crate::user_data_dir().join("downloads");
    let _ = std::fs::create_dir_all(&dir);
    dir
}
