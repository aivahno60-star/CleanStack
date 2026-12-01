# CleanStack

[![Rust](https://img.shields.io/badge/built%20with-Rust-dea584?logo=rust)](https://www.rust-lang.org/)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)

**Ultra-fast, safety-first desktop GUI cleaner for developer build artifacts.**  
Reclaim gigabytes of forgotten `node_modules`, `target`, `.venv`, `bin`/`obj`, `build`, and cache folders in **under a second** — packaged as a single **3.87 MB** native executable with zero runtime dependencies.

![CleanStack Demo](docs/demo.jpg)

---

## Performance Highlights

- **9,368 folders on `C:\`** scanned in **0.53s**
- **4,269 folders on `D:\`** scanned in **0.14s**
- **3.87 MB** standalone Windows `.exe` (vs 150–250 MB Electron apps)
- Instant cold start, 0 background services, 0 runtime dependencies

---

## Why CleanStack?

- **Blazing fast:** Parallel multi-core directory scanning and size calculation powered by Rust + `rayon`.
- **Single native binary:** No Electron, no Node.js, no Python runtime — launches instantaneously.
- **Safety-first by design:** Never touches random user folders, system directories, or symlinks.
- **Clean desktop GUI:** Live-updating table, ecosystem badges, size/age sorting, instant search, dark/light themes, and EN/RU interface toggle.

---

## Safety Guarantees

CleanStack is engineered so it **cannot accidentally delete personal or system files**:

1. **Mandatory Project Marker Verification:** A folder is only matched if its parent project contains a verified marker file (for example, `node_modules` is only matched next to `package.json`; `target` only next to `Cargo.toml` or `pom.xml`; `.venv` only if it contains `pyvenv.cfg`).
2. **System, IDE & Toolchain Protection:** Protected OS folders (`Windows`, `Program Files`, `System32`, `/usr`, `/etc`, `$Recycle.Bin`), IDE extension/cache dot-folders (`.vscode`, `.cursor`, `.cache`, `.cargo`, `.rustup`, `.git`, etc.), installed Python distributions (`miniconda3`, `anaconda3`), and all symlinks / Windows NTFS junctions are always skipped and hard-blocked.
3. **Recycle Bin by Default:** Cleaned folders are moved to the OS Recycle Bin / Trash so anything can be restored in one click. Permanent deletion requires explicit opt-in and confirmation.
4. **Pre-Delete Safety Gate:** Every selected folder is re-verified against all safety rules immediately before deletion.
5. **Inspect Before Deleting:** Open any folder directly in Explorer / Finder from its table row.

---

## Supported Ecosystems

| Ecosystem | Artifact Folders | Required Marker |
| :--- | :--- | :--- |
| **Node.js / JS** | `node_modules`, `.next`, `.nuxt`, `.svelte-kit`, `.turbo`, `.parcel-cache` | `package.json` |
| **Rust** | `target` | `Cargo.toml` |
| **Python** | `.venv`, `venv`, `__pycache__`, `.pytest_cache`, `.mypy_cache`, `.ruff_cache` | `pyvenv.cfg` / `pyproject.toml` / `*.py` |
| **.NET (C#/F#)** | `bin`, `obj` | `*.csproj` / `*.fsproj` / `*.vbproj` |
| **Java / Gradle / Maven** | `build`, `.gradle`, `target` | `build.gradle(.kts)` / `pom.xml` |
| **PHP** | `vendor` | `composer.json` |
| **Flutter / Dart** | `.dart_tool`, `build` | `pubspec.yaml` |
| **Zig** | `zig-cache`, `.zig-cache`, `zig-out` | `build.zig` |

---

## Build From Source

Requires [Rust](https://rustup.rs/) (stable toolchain).

```bash
git clone https://github.com/aivahno60-star/CleanStack.git
cd CleanStack
cargo build --release
```

The standalone executable will be generated at:
- **Windows:** `target/release/cleanstack.exe`
- **macOS / Linux:** `target/release/cleanstack`

Run the safety & scanner test suite:

```bash
cargo test
```

---

## License

MIT — see [LICENSE](LICENSE).
