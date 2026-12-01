use std::fs;
use std::path::{Component, Path};

/// Supported developer artifact ecosystems and folder types.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Ecosystem {
    NodeJs,
    Rust,
    Python,
    DotNet,
    Java,
    Php,
    Flutter,
    Zig,
}

impl Ecosystem {
    pub const ALL: &'static [Ecosystem] = &[
        Ecosystem::NodeJs,
        Ecosystem::Rust,
        Ecosystem::Python,
        Ecosystem::DotNet,
        Ecosystem::Java,
        Ecosystem::Php,
        Ecosystem::Flutter,
        Ecosystem::Zig,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Ecosystem::NodeJs => "Node.js",
            Ecosystem::Rust => "Rust",
            Ecosystem::Python => "Python",
            Ecosystem::DotNet => ".NET",
            Ecosystem::Java => "Java",
            Ecosystem::Php => "PHP",
            Ecosystem::Flutter => "Flutter",
            Ecosystem::Zig => "Zig",
        }
    }

    pub fn badge_rgb(self) -> (u8, u8, u8) {
        match self {
            Ecosystem::NodeJs => (65, 168, 95),
            Ecosystem::Rust => (222, 115, 62),
            Ecosystem::Python => (66, 133, 214),
            Ecosystem::DotNet => (145, 92, 224),
            Ecosystem::Java => (214, 79, 79),
            Ecosystem::Php => (119, 123, 180),
            Ecosystem::Flutter => (48, 176, 224),
            Ecosystem::Zig => (230, 175, 55),
        }
    }
}

/// Exact artifact category paired with a mandatory project marker check.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ArtifactKind {
    NodeModules,
    NextCache,
    NuxtCache,
    SvelteKit,
    JsBuildCache,
    RustTarget,
    PythonVenv,
    PythonCache,
    DotNetBuild,
    JavaGradle,
    JavaMaven,
    PhpVendor,
    FlutterBuild,
    ZigCache,
}

impl ArtifactKind {
    pub fn ecosystem(self) -> Ecosystem {
        match self {
            ArtifactKind::NodeModules
            | ArtifactKind::NextCache
            | ArtifactKind::NuxtCache
            | ArtifactKind::SvelteKit
            | ArtifactKind::JsBuildCache => Ecosystem::NodeJs,
            ArtifactKind::RustTarget => Ecosystem::Rust,
            ArtifactKind::PythonVenv | ArtifactKind::PythonCache => Ecosystem::Python,
            ArtifactKind::DotNetBuild => Ecosystem::DotNet,
            ArtifactKind::JavaGradle | ArtifactKind::JavaMaven => Ecosystem::Java,
            ArtifactKind::PhpVendor => Ecosystem::Php,
            ArtifactKind::FlutterBuild => Ecosystem::Flutter,
            ArtifactKind::ZigCache => Ecosystem::Zig,
        }
    }

    pub fn marker_description(self) -> &'static str {
        match self {
            ArtifactKind::NodeModules
            | ArtifactKind::NextCache
            | ArtifactKind::NuxtCache
            | ArtifactKind::SvelteKit
            | ArtifactKind::JsBuildCache => "package.json",
            ArtifactKind::RustTarget => "Cargo.toml",
            ArtifactKind::PythonVenv => "pyvenv.cfg",
            ArtifactKind::PythonCache => "pyproject.toml / *.py",
            ArtifactKind::DotNetBuild => "*.csproj / *.fsproj",
            ArtifactKind::JavaGradle => "build.gradle",
            ArtifactKind::JavaMaven => "pom.xml",
            ArtifactKind::PhpVendor => "composer.json",
            ArtifactKind::FlutterBuild => "pubspec.yaml",
            ArtifactKind::ZigCache => "build.zig",
        }
    }
}

/// Directory names we never descend into during scanning.
/// Note: Any dot-prefixed directory (e.g. `.vscode`, `.cache`, `.cargo`, `.rustup`, `.git`)
/// is also skipped automatically during traversal after artifact detection.
const SKIP_SCAN_DIRS: &[&str] = &[
    "$recycle.bin",
    "system volume information",
    "windows",
    "program files",
    "program files (x86)",
    "programdata",
    "recovery",
    "perflogs",
    "msocache",
    "config.msi",
    "appdata",
    "proc",
    "sys",
    "dev",
    // Installed Python/package manager/toolchain distributions
    "miniconda3",
    "anaconda3",
    "miniforge3",
    "mambaforge",
    "scoop",
    "chocolatey",
    "nvm",
    "fnm",
    "volta",
    "go",
    // Installed game store libraries (huge file counts, embedded runtimes)
    "steamapps",
    "windowsapps",
    "xboxgames",
    "epic games",
    "riot games",
    "ubisoft game launcher",
    "battle.net",
];

/// Hard-protected path segments that must NEVER be matched or deleted under any circumstances.
/// Includes OS directories, IDE extensions, and installed toolchains/runtimes.
const HARD_PROTECTED_SEGMENTS: &[&str] = &[
    "windows",
    "program files",
    "program files (x86)",
    "programdata",
    "$recycle.bin",
    "system volume information",
    "recovery",
    "system32",
    "syswow64",
    "winsxs",
    // IDE extensions & user caches/toolchains
    ".vscode",
    ".vscode-insiders",
    ".cursor",
    ".windsurf",
    ".antigravity",
    ".gemini",
    ".codex",
    ".claude",
    ".cache",
    ".cargo",
    ".rustup",
    ".npm",
    ".pnpm-store",
    ".yarn",
    ".nvm",
    ".fnm",
    ".volta",
    ".pyenv",
    ".conda",
    ".local",
    ".config",
    ".m2",
    ".nuget",
    ".dotnet",
    ".android",
    ".docker",
    ".ssh",
    "miniconda3",
    "anaconda3",
    "miniforge3",
    "mambaforge",
    "scoop",
    "chocolatey",
    "steamapps",
    "windowsapps",
    "xboxgames",
    "epic games",
    "riot games",
    "ubisoft game launcher",
    "battle.net",
];

/// Fast in-memory check: returns `true` only if `dir_name` matches a known artifact folder name.
/// Avoids all filesystem syscalls for 99.9% of non-artifact directories.
pub fn is_candidate_artifact_name(dir_name: &str) -> bool {
    matches!(
        dir_name,
        "node_modules"
            | ".next"
            | ".nuxt"
            | ".svelte-kit"
            | ".turbo"
            | ".parcel-cache"
            | "target"
            | ".venv"
            | "venv"
            | "__pycache__"
            | ".pytest_cache"
            | ".mypy_cache"
            | ".ruff_cache"
            | "bin"
            | "obj"
            | ".gradle"
            | "build"
            | ".dart_tool"
            | "vendor"
            | "zig-cache"
            | ".zig-cache"
            | "zig-out"
    )
}

/// Returns `true` if `path` contains the currently running CleanStack executable.
pub fn contains_current_exe(path: &Path) -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    exe.starts_with(path)
}

/// Returns `true` if `path` is a symlink or (on Windows) an NTFS junction / reparse point.
pub fn is_symlink_or_reparse(path: &Path) -> bool {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return true; // Fail closed: if we cannot inspect metadata, do not touch it.
    };

    if meta.file_type().is_symlink() {
        return true;
    }

    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
        if (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0 {
            return true;
        }
    }

    false
}

/// Returns `true` if `dir_name` should be skipped while traversing child directories.
///
/// Skipping dot-prefixed directories (`.vscode`, `.cache`, `.cargo`, `.git`, etc.) prevents
/// descending into IDE extensions, user caches, and version control metadata while keeping
/// scanning blazing fast. (Matched dot-artifacts like `.venv` and `.next` are already
/// detected *before* this check.)
pub fn should_skip_dir_name(dir_name: &str) -> bool {
    if dir_name.starts_with('.') {
        return true;
    }
    let lower = dir_name.to_ascii_lowercase();
    SKIP_SCAN_DIRS.contains(&lower.as_str())
}

/// Returns `true` if `path` is a filesystem root or inside a hard-protected OS/IDE/toolchain directory.
pub fn is_hard_protected_path(path: &Path) -> bool {
    if path.parent().is_none() {
        return true;
    }

    // Allow standard macOS/Unix temporary directories (e.g. /var/folders, /var/tmp)
    #[cfg(unix)]
    if path.starts_with("/var/folders")
        || path.starts_with("/var/tmp")
        || path.starts_with("/private/var/folders")
        || path.starts_with("/private/var/tmp")
    {
        return false;
    }

    let mut normal_count = 0usize;
    for comp in path.components() {
        if let Component::Normal(seg) = comp {
            normal_count += 1;
            let lower = seg.to_string_lossy().to_ascii_lowercase();
            if HARD_PROTECTED_SEGMENTS.contains(&lower.as_str()) {
                return true;
            }
            // Protect Unix OS directories at root depth
            if normal_count == 1
                && matches!(
                    lower.as_str(),
                    "bin"
                        | "sbin"
                        | "usr"
                        | "etc"
                        | "var"
                        | "lib"
                        | "lib64"
                        | "boot"
                        | "system"
                        | "library"
                )
            {
                return true;
            }
        }
    }

    normal_count == 0
}

fn has_file_with_extension(dir: &Path, extensions: &[&str]) -> bool {
    let Ok(entries) = fs::read_dir(dir) else {
        return false;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
            let ext_lower = ext.to_ascii_lowercase();
            if extensions.iter().any(|wanted| *wanted == ext_lower) && path.is_file() {
                return true;
            }
        }
    }
    false
}

/// Detects whether `dir_path` is a confirmed, safe-to-clean developer build artifact.
///
/// Guarantees:
/// - Never matches symlinks or Windows NTFS junctions.
/// - Never matches hard-protected OS, IDE extension, or toolchain/distribution paths.
/// - Always requires a concrete project marker file (e.g. `package.json`, `Cargo.toml`, `pyvenv.cfg`).
pub fn detect_artifact(dir_path: &Path) -> Option<ArtifactKind> {
    let dir_name = dir_path.file_name()?.to_str()?;
    // Zero-syscall fast reject for 99.9% of directories
    if !is_candidate_artifact_name(dir_name) {
        return None;
    }

    if is_hard_protected_path(dir_path)
        || contains_current_exe(dir_path)
        || is_symlink_or_reparse(dir_path)
        || dir_path.join(".git").exists()
    {
        return None;
    }

    let Ok(meta) = fs::symlink_metadata(dir_path) else {
        return None;
    };
    if !meta.is_dir() {
        return None;
    }

    let parent = dir_path.parent()?;

    match dir_name {
        "node_modules" if parent.join("package.json").is_file() => Some(ArtifactKind::NodeModules),
        ".next" if parent.join("package.json").is_file() => Some(ArtifactKind::NextCache),
        ".nuxt" if parent.join("package.json").is_file() => Some(ArtifactKind::NuxtCache),
        ".svelte-kit" if parent.join("package.json").is_file() => Some(ArtifactKind::SvelteKit),
        ".turbo" | ".parcel-cache" if parent.join("package.json").is_file() => {
            Some(ArtifactKind::JsBuildCache)
        }
        "target" => {
            if parent.join("Cargo.toml").is_file() {
                Some(ArtifactKind::RustTarget)
            } else if parent.join("pom.xml").is_file() {
                Some(ArtifactKind::JavaMaven)
            } else {
                None
            }
        }
        ".venv" | "venv" if dir_path.join("pyvenv.cfg").is_file() => Some(ArtifactKind::PythonVenv),
        "__pycache__" | ".pytest_cache" | ".mypy_cache" | ".ruff_cache" => {
            if parent.join("pyproject.toml").is_file()
                || parent.join("setup.py").is_file()
                || parent.join("requirements.txt").is_file()
                || has_file_with_extension(parent, &["py"])
            {
                Some(ArtifactKind::PythonCache)
            } else {
                None
            }
        }
        "bin" | "obj" if has_file_with_extension(parent, &["csproj", "fsproj", "vbproj"]) => {
            Some(ArtifactKind::DotNetBuild)
        }
        ".gradle"
            if parent.join("build.gradle").is_file()
                || parent.join("build.gradle.kts").is_file()
                || parent.join("settings.gradle").is_file()
                || parent.join("settings.gradle.kts").is_file() =>
        {
            Some(ArtifactKind::JavaGradle)
        }
        "build" => {
            if parent.join("build.gradle").is_file()
                || parent.join("build.gradle.kts").is_file()
                || parent.join("settings.gradle").is_file()
                || parent.join("settings.gradle.kts").is_file()
            {
                Some(ArtifactKind::JavaGradle)
            } else if parent.join("pubspec.yaml").is_file() {
                Some(ArtifactKind::FlutterBuild)
            } else {
                None
            }
        }
        ".dart_tool" if parent.join("pubspec.yaml").is_file() => Some(ArtifactKind::FlutterBuild),
        "vendor" if parent.join("composer.json").is_file() => Some(ArtifactKind::PhpVendor),
        "zig-cache" | ".zig-cache" | "zig-out" if parent.join("build.zig").is_file() => {
            Some(ArtifactKind::ZigCache)
        }
        _ => None,
    }
}

/// Final safety gate executed immediately before deleting any directory.
///
/// Re-verifies every safety invariant so unrelated user files can never be deleted.
pub fn validate_before_delete(path: &Path, expected_kind: ArtifactKind) -> Result<(), String> {
    if !path.exists() {
        return Err("Folder no longer exists".to_string());
    }
    if is_hard_protected_path(path) {
        return Err("Blocked: path is inside a protected system or toolchain directory".to_string());
    }
    if contains_current_exe(path) {
        return Err("Blocked: folder contains the currently running CleanStack executable".to_string());
    }
    if is_symlink_or_reparse(path) {
        return Err("Blocked: refusing to delete symlink or junction".to_string());
    }
    if path.join(".git").exists() {
        return Err("Blocked: folder contains a .git repository".to_string());
    }
    match detect_artifact(path) {
        Some(actual) if actual == expected_kind => Ok(()),
        Some(other) => Err(format!(
            "Blocked: artifact kind changed (expected {:?}, found {:?})",
            expected_kind, other
        )),
        None => Err("Blocked: folder failed project marker safety verification".to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn ignores_folders_without_project_markers() {
        let tmp = TempDir::new().unwrap();
        let fake_node = tmp.path().join("node_modules");
        let fake_target = tmp.path().join("target");
        let fake_bin = tmp.path().join("bin");
        let fake_venv = tmp.path().join(".venv");

        fs::create_dir(&fake_node).unwrap();
        fs::create_dir(&fake_target).unwrap();
        fs::create_dir(&fake_bin).unwrap();
        fs::create_dir(&fake_venv).unwrap();

        assert_eq!(detect_artifact(&fake_node), None);
        assert_eq!(detect_artifact(&fake_target), None);
        assert_eq!(detect_artifact(&fake_bin), None);
        assert_eq!(detect_artifact(&fake_venv), None);
        assert!(validate_before_delete(&fake_node, ArtifactKind::NodeModules).is_err());
    }

    #[test]
    fn detects_valid_projects_with_markers() {
        let tmp = TempDir::new().unwrap();

        // Node.js project
        let node_proj = tmp.path().join("my-web-app");
        fs::create_dir_all(node_proj.join("node_modules")).unwrap();
        fs::write(node_proj.join("package.json"), "{}").unwrap();
        assert_eq!(
            detect_artifact(&node_proj.join("node_modules")),
            Some(ArtifactKind::NodeModules)
        );
        assert!(
            validate_before_delete(&node_proj.join("node_modules"), ArtifactKind::NodeModules)
                .is_ok()
        );

        // Rust project
        let rust_proj = tmp.path().join("my-rust-app");
        fs::create_dir_all(rust_proj.join("target")).unwrap();
        fs::write(rust_proj.join("Cargo.toml"), "[package]").unwrap();
        assert_eq!(
            detect_artifact(&rust_proj.join("target")),
            Some(ArtifactKind::RustTarget)
        );

        // Python venv
        let py_proj = tmp.path().join("my-py-app");
        fs::create_dir_all(py_proj.join(".venv")).unwrap();
        fs::write(py_proj.join(".venv").join("pyvenv.cfg"), "home = /usr/bin").unwrap();
        assert_eq!(
            detect_artifact(&py_proj.join(".venv")),
            Some(ArtifactKind::PythonVenv)
        );

        // .NET project
        let cs_proj = tmp.path().join("my-cs-app");
        fs::create_dir_all(cs_proj.join("obj")).unwrap();
        fs::write(cs_proj.join("App.csproj"), "<Project />").unwrap();
        assert_eq!(
            detect_artifact(&cs_proj.join("obj")),
            Some(ArtifactKind::DotNetBuild)
        );
    }

    #[test]
    fn blocks_hard_protected_os_and_toolchain_paths() {
        #[cfg(windows)]
        {
            assert!(is_hard_protected_path(Path::new(r"C:\Windows\System32")));
            assert!(is_hard_protected_path(Path::new(r"C:\Program Files\App")));
            assert!(is_hard_protected_path(Path::new(r"C:\")));
            assert!(is_hard_protected_path(Path::new(
                r"C:\Users\user\.vscode\extensions\ms-python\node_modules"
            )));
            assert!(is_hard_protected_path(Path::new(
                r"C:\Users\user\.cache\codex-runtimes\node_modules"
            )));
            assert!(is_hard_protected_path(Path::new(
                r"C:\Users\user\miniconda3\Lib\__pycache__"
            )));
        }

        #[cfg(unix)]
        {
            assert!(is_hard_protected_path(Path::new("/")));
            assert!(is_hard_protected_path(Path::new("/usr/local/bin")));
            assert!(is_hard_protected_path(Path::new("/etc/nginx")));
            assert!(is_hard_protected_path(Path::new(
                "/home/user/.vscode/extensions/ms-python/node_modules"
            )));
            assert!(is_hard_protected_path(Path::new(
                "/home/user/.cache/codex-runtimes/node_modules"
            )));
            assert!(is_hard_protected_path(Path::new(
                "/home/user/miniconda3/Lib/__pycache__"
            )));
        }
    }

    #[test]
    fn skips_dot_directories_during_traversal() {
        assert!(should_skip_dir_name(".vscode"));
        assert!(should_skip_dir_name(".cache"));
        assert!(should_skip_dir_name(".git"));
        assert!(should_skip_dir_name("miniconda3"));
        assert!(should_skip_dir_name("steamapps"));
        assert!(!should_skip_dir_name("my-project"));
    }

    #[test]
    fn refuses_artifact_folder_containing_git_repo() {
        let tmp = TempDir::new().unwrap();
        let proj = tmp.path().join("my-php-app");
        let vendor = proj.join("vendor");
        fs::create_dir_all(vendor.join(".git")).unwrap();
        fs::write(proj.join("composer.json"), "{}").unwrap();

        assert_eq!(detect_artifact(&vendor), None);
        assert!(validate_before_delete(&vendor, ArtifactKind::PhpVendor).is_err());
    }
}
