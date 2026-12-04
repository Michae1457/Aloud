//! File and folder import service.

use crate::{db::Database, is_supported_format, metadata::MetadataExtractor};
use aloud_types::{ImportError, ImportErrorType, ImportJob, ImportState, LibraryError};
use chrono::Utc;
use std::path::Path;
use std::sync::Arc;
use tokio::sync::{broadcast, Mutex};
use tracing::{debug, error, info, warn};
use uuid::Uuid;
use walkdir::WalkDir;

/// Import service for files and folders.
pub struct ImportService {
    db: Arc<Database>,
    current_job: Arc<Mutex<Option<ImportJob>>>,
    progress_tx: broadcast::Sender<ImportJob>,
}

impl ImportService {
    /// Create a new import service.
    pub fn new(db: Arc<Database>) -> Self {
        let (progress_tx, _) = broadcast::channel(100);
        Self {
            db,
            current_job: Arc::new(Mutex::new(None)),
            progress_tx,
        }
    }

    /// Subscribe to import progress updates.
    pub fn subscribe(&self) -> broadcast::Receiver<ImportJob> {
        self.progress_tx.subscribe()
    }

    /// Get current import job status.
    pub async fn current_job(&self) -> Option<ImportJob> {
        self.current_job.lock().await.clone()
    }

    /// Import a single file.
    pub async fn import_file(&self, path: &Path) -> Result<ImportJob, LibraryError> {
        if self.db.has_active_import().await? {
            return Err(LibraryError::ImportInProgress);
        }

        let job_id = Uuid::new_v4();
        let mut job = ImportJob {
            id: job_id,
            state: ImportState::Importing,
            total_files: 1,
            processed_files: 0,
            imported_files: 0,
            skipped_files: 0,
            failed_files: 0,
            started_at: Utc::now(),
            completed_at: None,
            errors: vec![],
        };

        self.db.insert_import_job(&job, &path.display().to_string()).await?;
        *self.current_job.lock().await = Some(job.clone());
        let _ = self.progress_tx.send(job.clone());

        self.process_file(path, &mut job).await;

        job.state = if job.failed_files > 0 && job.imported_files == 0 {
            ImportState::Failed
        } else {
            ImportState::Completed
        };
        job.completed_at = Some(Utc::now());

        self.db.update_import_job(&job).await?;
        *self.current_job.lock().await = None;
        let _ = self.progress_tx.send(job.clone());

        Ok(job)
    }

    /// Import all audio files from a folder.
    pub async fn import_folder(&self, path: &Path, recursive: bool) -> Result<ImportJob, LibraryError> {
        if self.db.has_active_import().await? {
            return Err(LibraryError::ImportInProgress);
        }

        if !path.exists() {
            return Err(LibraryError::PathNotFound(path.display().to_string()));
        }

        if !path.is_dir() {
            return Err(LibraryError::InvalidPath(format!(
                "Not a directory: {}",
                path.display()
            )));
        }

        let job_id = Uuid::new_v4();
        let mut job = ImportJob {
            id: job_id,
            state: ImportState::Scanning,
            total_files: 0,
            processed_files: 0,
            imported_files: 0,
            skipped_files: 0,
            failed_files: 0,
            started_at: Utc::now(),
            completed_at: None,
            errors: vec![],
        };

        self.db.insert_import_job(&job, &path.display().to_string()).await?;
        *self.current_job.lock().await = Some(job.clone());
        let _ = self.progress_tx.send(job.clone());

        let files = self.scan_folder(path, recursive);
        job.total_files = files.len() as u32;
        job.state = ImportState::Importing;
        self.db.update_import_job(&job).await?;
        let _ = self.progress_tx.send(job.clone());

        info!(
            "Starting import of {} files from {}",
            files.len(),
            path.display()
        );

        for file_path in files {
            self.process_file(&file_path, &mut job).await;

            if job.processed_files % 10 == 0 {
                self.db.update_import_job(&job).await?;
                let _ = self.progress_tx.send(job.clone());
            }
        }

        job.state = if job.failed_files > 0 && job.imported_files == 0 {
            ImportState::Failed
        } else {
            ImportState::Completed
        };
        job.completed_at = Some(Utc::now());

        self.db.update_import_job(&job).await?;
        *self.current_job.lock().await = None;
        let _ = self.progress_tx.send(job.clone());

        info!(
            "Import complete: {} imported, {} skipped, {} failed",
            job.imported_files, job.skipped_files, job.failed_files
        );

        Ok(job)
    }

    /// Scan a folder for audio files.
    fn scan_folder(&self, path: &Path, recursive: bool) -> Vec<std::path::PathBuf> {
        let walker = if recursive {
            WalkDir::new(path)
        } else {
            WalkDir::new(path).max_depth(1)
        };

        walker
            .into_iter()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_type().is_file())
            .filter(|e| is_supported_format(e.path()))
            .map(|e| e.path().to_path_buf())
            .collect()
    }

    /// Process a single file for import.
    async fn process_file(&self, path: &Path, job: &mut ImportJob) {
        job.processed_files += 1;

        let filename = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("unknown")
            .to_string();

        match MetadataExtractor::extract(path) {
            Ok((asset, file_path)) => {
                match self.db.asset_exists_by_hash(&asset.content_hash).await {
                    Ok(true) => {
                        debug!("Skipping duplicate: {}", filename);
                        job.skipped_files += 1;
                    }
                    Ok(false) => {
                        match self.db.insert_asset(&asset, &file_path).await {
                            Ok(()) => {
                                debug!("Imported: {}", filename);
                                job.imported_files += 1;
                            }
                            Err(e) => {
                                warn!("Failed to insert {}: {}", filename, e);
                                job.failed_files += 1;
                                job.errors.push(ImportError {
                                    filename,
                                    error_type: ImportErrorType::Unknown,
                                    message: e.to_string(),
                                });
                            }
                        }
                    }
                    Err(e) => {
                        warn!("Failed to check duplicate {}: {}", filename, e);
                        job.failed_files += 1;
                        job.errors.push(ImportError {
                            filename,
                            error_type: ImportErrorType::Unknown,
                            message: e.to_string(),
                        });
                    }
                }
            }
            Err(LibraryError::UnsupportedFormat(fmt)) => {
                debug!("Skipping unsupported format: {} ({})", filename, fmt);
                job.skipped_files += 1;
                job.errors.push(ImportError {
                    filename,
                    error_type: ImportErrorType::UnsupportedFormat,
                    message: format!("Unsupported format: {}", fmt),
                });
            }
            Err(e) => {
                warn!("Failed to extract metadata from {}: {}", filename, e);
                job.failed_files += 1;
                job.errors.push(ImportError {
                    filename,
                    error_type: ImportErrorType::MetadataError,
                    message: e.to_string(),
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;
    use std::fs::File;
    use std::io::Write;

    #[tokio::test]
    async fn test_import_nonexistent_path() {
        let db = Arc::new(Database::in_memory().await.unwrap());
        let service = ImportService::new(db);

        let result = service.import_folder(Path::new("/nonexistent/path"), true).await;
        assert!(matches!(result, Err(LibraryError::PathNotFound(_))));
    }

    #[tokio::test]
    async fn test_import_empty_folder() {
        let db = Arc::new(Database::in_memory().await.unwrap());
        let service = ImportService::new(db);

        let dir = tempdir().unwrap();
        let result = service.import_folder(dir.path(), true).await.unwrap();

        assert_eq!(result.state, ImportState::Completed);
        assert_eq!(result.total_files, 0);
        assert_eq!(result.imported_files, 0);
    }

    #[tokio::test]
    async fn test_scan_folder_non_recursive() {
        let service = ImportService::new(Arc::new(Database::in_memory().await.unwrap()));

        let dir = tempdir().unwrap();
        let subdir = dir.path().join("subdir");
        std::fs::create_dir(&subdir).unwrap();

        File::create(dir.path().join("test.mp3")).unwrap();
        File::create(dir.path().join("test.txt")).unwrap();
        File::create(subdir.join("nested.mp3")).unwrap();

        let files = service.scan_folder(dir.path(), false);
        assert_eq!(files.len(), 1);

        let files = service.scan_folder(dir.path(), true);
        assert_eq!(files.len(), 2);
    }
}
