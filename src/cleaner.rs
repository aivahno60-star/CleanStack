use std::fs;
use std::path::PathBuf;
use std::sync::mpsc::Sender;
use std::sync::Arc;

use crate::rules::{validate_before_delete, ArtifactKind};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeleteMode {
    /// Default safe mode: moves folder to the OS Recycle Bin / Trash.
    Trash,
    /// Permanent deletion using `remove_dir_all`.
    Permanent,
}

#[derive(Debug, Clone)]
pub struct CleanTarget {
    pub id: usize,
    pub path: PathBuf,
    pub kind: ArtifactKind,
    pub size_bytes: u64,
}

#[derive(Debug)]
pub enum CleanEvent {
    Progress {
        completed: usize,
        total: usize,
        current_path: PathBuf,
    },
    ItemDeleted {
        id: usize,
        freed_bytes: u64,
    },
    ItemFailed {
        path: PathBuf,
        error: String,
    },
    Done {
        deleted_count: usize,
        failed_count: usize,
        total_freed_bytes: u64,
    },
}

/// Runs deletion on a background thread with mandatory pre-delete safety verification.
pub fn start_clean(
    targets: Vec<CleanTarget>,
    mode: DeleteMode,
    tx: Sender<CleanEvent>,
    repaint: impl Fn() + Send + Sync + 'static,
) {
    let repaint = Arc::new(repaint);
    std::thread::spawn(move || {
        let total = targets.len();
        let mut deleted_count = 0usize;
        let mut failed_count = 0usize;
        let mut total_freed_bytes = 0u64;

        for (idx, target) in targets.into_iter().enumerate() {
            let _ = tx.send(CleanEvent::Progress {
                completed: idx,
                total,
                current_path: target.path.clone(),
            });
            repaint();

            // Final safety gate: re-verify markers, symlinks, and protected paths.
            if let Err(reason) = validate_before_delete(&target.path, target.kind) {
                failed_count += 1;
                let _ = tx.send(CleanEvent::ItemFailed {
                    path: target.path,
                    error: reason,
                });
                repaint();
                continue;
            }

            let res = match mode {
                DeleteMode::Trash => trash::delete(&target.path).map_err(|e| e.to_string()),
                DeleteMode::Permanent => fs::remove_dir_all(&target.path).map_err(|e| e.to_string()),
            };

            match res {
                Ok(()) => {
                    deleted_count += 1;
                    total_freed_bytes += target.size_bytes;
                    let _ = tx.send(CleanEvent::ItemDeleted {
                        id: target.id,
                        freed_bytes: target.size_bytes,
                    });
                }
                Err(err) => {
                    failed_count += 1;
                    let _ = tx.send(CleanEvent::ItemFailed {
                        path: target.path,
                        error: err,
                    });
                }
            }
            repaint();
        }

        let _ = tx.send(CleanEvent::Done {
            deleted_count,
            failed_count,
            total_freed_bytes,
        });
        repaint();
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use tempfile::TempDir;

    #[test]
    fn cleaner_refuses_to_delete_unverified_user_folder() {
        let tmp = TempDir::new().unwrap();
        // A user's personal folder named "target" with NO Cargo.toml / pom.xml
        let important_dir = tmp.path().join("target");
        fs::create_dir_all(&important_dir).unwrap();
        let important_file = important_dir.join("passport.pdf");
        fs::write(&important_file, b"important-data").unwrap();

        let (tx, rx) = mpsc::channel();
        start_clean(
            vec![CleanTarget {
                id: 1,
                path: important_dir.clone(),
                kind: ArtifactKind::RustTarget,
                size_bytes: 14,
            }],
            DeleteMode::Permanent,
            tx,
            || {},
        );

        let mut deleted = 0;
        let mut failed = 0;
        for ev in rx {
            if let CleanEvent::Done {
                deleted_count,
                failed_count,
                ..
            } = ev
            {
                deleted = deleted_count;
                failed = failed_count;
                break;
            }
        }

        assert_eq!(deleted, 0);
        assert_eq!(failed, 1);
        assert!(important_dir.exists(), "User directory must remain intact!");
        assert!(important_file.exists(), "User file must remain intact!");
    }

    #[test]
    fn cleaner_deletes_only_confirmed_artifact_and_keeps_project_source() {
        let tmp = TempDir::new().unwrap();
        let project = tmp.path().join("demo-node");
        let nm = project.join("node_modules");
        let src = project.join("src");
        fs::create_dir_all(&nm).unwrap();
        fs::create_dir_all(&src).unwrap();
        fs::write(project.join("package.json"), "{}").unwrap();
        fs::write(src.join("index.js"), "console.log('keep me');").unwrap();
        fs::write(nm.join("dep.js"), "junk").unwrap();

        let (tx, rx) = mpsc::channel();
        start_clean(
            vec![CleanTarget {
                id: 1,
                path: nm.clone(),
                kind: ArtifactKind::NodeModules,
                size_bytes: 4,
            }],
            DeleteMode::Permanent,
            tx,
            || {},
        );

        for ev in rx {
            if let CleanEvent::Done {
                deleted_count,
                failed_count,
                ..
            } = ev
            {
                assert_eq!(deleted_count, 1);
                assert_eq!(failed_count, 0);
                break;
            }
        }

        assert!(!nm.exists(), "Confirmed node_modules should be cleaned");
        assert!(project.join("package.json").exists(), "package.json must stay");
        assert!(src.join("index.js").exists(), "Project source code must stay");
    }
}
