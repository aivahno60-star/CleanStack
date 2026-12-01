use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use rayon::prelude::*;

use crate::rules::{
    detect_artifact, is_candidate_artifact_name, is_hard_protected_path, is_symlink_or_reparse,
    should_skip_dir_name, ArtifactKind,
};

#[derive(Debug, Clone)]
pub struct ArtifactEntry {
    pub id: usize,
    pub project_name: String,
    pub artifact_name: String,
    pub path: PathBuf,
    pub kind: ArtifactKind,
    pub size_bytes: u64,
    pub file_count: u64,
    pub last_modified: SystemTime,
    pub selected: bool,
}

#[derive(Debug)]
pub enum ScanEvent {
    Found(ArtifactEntry),
    Progress { dirs_scanned: usize },
    Done {
        elapsed: Duration,
        dirs_scanned: usize,
        cancelled: bool,
    },
    Error(String),
}

/// Spawns a parallel background scan starting from `root`.
pub fn start_scan(
    root: PathBuf,
    tx: Sender<ScanEvent>,
    cancel: Arc<AtomicBool>,
    repaint: impl Fn() + Send + Sync + 'static,
) {
    let repaint: Arc<dyn Fn() + Send + Sync> = Arc::new(repaint);
    std::thread::spawn(move || {
        if !root.exists() || !root.is_dir() {
            let _ = tx.send(ScanEvent::Error(format!(
                "Directory does not exist: {}",
                root.display()
            )));
            repaint();
            return;
        }

        let start = Instant::now();
        let dirs_scanned = Arc::new(AtomicUsize::new(0));
        let next_id = Arc::new(AtomicUsize::new(1));

        scan_dir_recursive(&root, &tx, &cancel, &dirs_scanned, &next_id, &repaint);

        let _ = tx.send(ScanEvent::Done {
            elapsed: start.elapsed(),
            dirs_scanned: dirs_scanned.load(Ordering::Relaxed),
            cancelled: cancel.load(Ordering::Relaxed),
        });
        repaint();
    });
}

fn scan_dir_recursive(
    dir: &Path,
    tx: &Sender<ScanEvent>,
    cancel: &Arc<AtomicBool>,
    dirs_scanned: &Arc<AtomicUsize>,
    next_id: &Arc<AtomicUsize>,
    repaint: &Arc<dyn Fn() + Send + Sync>,
) {
    if cancel.load(Ordering::Relaxed) {
        return;
    }

    let count = dirs_scanned.fetch_add(1, Ordering::Relaxed) + 1;
    if count % 250 == 0 {
        let _ = tx.send(ScanEvent::Progress {
            dirs_scanned: count,
        });
        repaint();
    }

    let Ok(read_dir) = fs::read_dir(dir) else {
        return;
    };

    let mut subdirs: Vec<PathBuf> = Vec::new();
    let mut found_artifacts: Vec<(PathBuf, ArtifactKind)> = Vec::new();

    for entry in read_dir.flatten() {
        if cancel.load(Ordering::Relaxed) {
            return;
        }

        // Fast path: check `file_type()` FIRST (uses FindNextFileW data on Windows, 0 extra syscalls).
        // Skip all regular files immediately before touching metadata or path allocation!
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if !file_type.is_dir() || file_type.is_symlink() {
            continue;
        }

        let file_name = entry.file_name();
        let name_str = file_name.to_str();

        // If this directory's name is a known artifact candidate, verify it cleanly.
        if let Some(name) = name_str {
            if is_candidate_artifact_name(name) {
                let path = entry.path();
                if let Some(kind) = detect_artifact(&path) {
                    found_artifacts.push((path, kind));
                    // Do NOT descend into a matched artifact directory (avoids nested duplicates).
                    continue;
                }
            }
            // Fast in-memory skip for dot-dirs, OS dirs, toolchains, and game store libraries.
            if should_skip_dir_name(name) {
                continue;
            }
        }

        let path = entry.path();
        if is_hard_protected_path(&path) || is_symlink_or_reparse(&path) {
            continue;
        }

        subdirs.push(path);
    }

    // Measure matched artifacts in parallel and stream them immediately to the UI.
    found_artifacts.into_par_iter().for_each(|(path, kind)| {
        if cancel.load(Ordering::Relaxed) {
            return;
        }

        let (size_bytes, file_count) = compute_dir_size(&path, cancel);
        if cancel.load(Ordering::Relaxed) {
            return;
        }

        let project_root = path
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| path.clone());
        let project_name = project_root
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| project_root.display().to_string());
        let artifact_name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let last_modified = project_last_modified(&project_root, &path);

        let id = next_id.fetch_add(1, Ordering::Relaxed);
        let _ = tx.send(ScanEvent::Found(ArtifactEntry {
            id,
            project_name,
            artifact_name,
            path,
            kind,
            size_bytes,
            file_count,
            last_modified,
            selected: false,
        }));
        repaint();
    });

    // Recurse into child directories in parallel using Rayon.
    subdirs.into_par_iter().for_each(|subdir| {
        scan_dir_recursive(&subdir, tx, cancel, dirs_scanned, next_id, repaint);
    });
}

/// Computes total size in bytes and number of files in `dir` without following symlinks.
pub fn compute_dir_size(dir: &Path, cancel: &AtomicBool) -> (u64, u64) {
    if cancel.load(Ordering::Relaxed) || is_symlink_or_reparse(dir) {
        return (0, 0);
    }

    let Ok(read_dir) = fs::read_dir(dir) else {
        return (0, 0);
    };

    let entries: Vec<_> = read_dir.flatten().collect();
    entries
        .into_par_iter()
        .map(|entry| {
            if cancel.load(Ordering::Relaxed) {
                return (0u64, 0u64);
            }
            let path = entry.path();
            let Ok(meta) = fs::symlink_metadata(&path) else {
                return (0, 0);
            };
            if meta.file_type().is_symlink() {
                return (0, 0);
            }
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
                if (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0 {
                    return (0, 0);
                }
            }

            if meta.is_dir() {
                compute_dir_size(&path, cancel)
            } else {
                (meta.len(), 1)
            }
        })
        .reduce(|| (0, 0), |(s1, c1), (s2, c2)| (s1 + s2, c1 + c2))
}

/// Estimates when the user last modified the project by checking top-level files in `project_root`.
fn project_last_modified(project_root: &Path, artifact_path: &Path) -> SystemTime {
    let mut latest = fs::symlink_metadata(artifact_path)
        .and_then(|m| m.modified())
        .unwrap_or(SystemTime::UNIX_EPOCH);

    if let Ok(entries) = fs::read_dir(project_root) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p == artifact_path {
                continue;
            }
            if let Ok(meta) = entry.metadata() {
                if let Ok(modified) = meta.modified() {
                    if modified > latest {
                        latest = modified;
                    }
                }
            }
        }
    }

    latest
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use tempfile::TempDir;

    #[test]
    fn scans_only_confirmed_artifacts_and_calculates_size() {
        let tmp = TempDir::new().unwrap();

        // Confirmed Node project
        let web = tmp.path().join("demo-web");
        fs::create_dir_all(web.join("node_modules").join("pkg")).unwrap();
        fs::write(web.join("package.json"), r#"{"name":"demo"}"#).unwrap();
        fs::write(web.join("node_modules").join("pkg").join("index.js"), vec![b'a'; 1024]).unwrap();

        // Unconfirmed random folder named "target" (should be ignored)
        let random_target = tmp.path().join("photos").join("target");
        fs::create_dir_all(&random_target).unwrap();
        fs::write(random_target.join("vacation.jpg"), vec![b'x'; 2048]).unwrap();

        // VS Code extension node_modules (must NEVER be scanned or suggested!)
        let vscode_ext = tmp
            .path()
            .join(".vscode")
            .join("extensions")
            .join("some-ext");
        fs::create_dir_all(vscode_ext.join("node_modules")).unwrap();
        fs::write(vscode_ext.join("package.json"), "{}").unwrap();

        // Miniconda __pycache__ (must NEVER be scanned or suggested!)
        let conda = tmp.path().join("miniconda3").join("Lib");
        fs::create_dir_all(conda.join("__pycache__")).unwrap();
        fs::write(conda.join("os.py"), "# stdlib").unwrap();

        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        start_scan(tmp.path().to_path_buf(), tx, cancel, || {});

        let mut found = Vec::new();
        for ev in rx {
            match ev {
                ScanEvent::Found(entry) => found.push(entry),
                ScanEvent::Done { .. } => break,
                _ => {}
            }
        }

        assert_eq!(found.len(), 1);
        assert_eq!(found[0].project_name, "demo-web");
        assert_eq!(found[0].size_bytes, 1024);
        assert_eq!(found[0].file_count, 1);
    }
}
