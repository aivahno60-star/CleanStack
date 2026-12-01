use std::path::Path;
use std::process::Command;
use std::time::SystemTime;

/// Formats a byte count into human-readable units (B, KB, MB, GB, TB).
pub fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    const TB: f64 = GB * 1024.0;

    let b = bytes as f64;
    if b >= TB {
        format!("{:.2} TB", b / TB)
    } else if b >= GB {
        format!("{:.2} GB", b / GB)
    } else if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= KB {
        format!("{:.0} KB", b / KB)
    } else {
        format!("{} B", bytes)
    }
}

/// Returns age in whole days since `time`.
pub fn age_days(time: SystemTime) -> u64 {
    SystemTime::now()
        .duration_since(time)
        .map(|d| d.as_secs() / 86_400)
        .unwrap_or(0)
}

/// Formats relative time in English or Russian.
pub fn format_relative_age(time: SystemTime, russian: bool) -> String {
    let days = age_days(time);
    if russian {
        if days == 0 {
            "сегодня".to_string()
        } else if days == 1 {
            "вчера".to_string()
        } else if days < 30 {
            format!("{} дн. назад", days)
        } else if days < 365 {
            format!("{} мес. назад", days / 30)
        } else {
            format!("{} г. назад", days / 365)
        }
    } else if days == 0 {
        "today".to_string()
    } else if days == 1 {
        "yesterday".to_string()
    } else if days < 30 {
        format!("{}d ago", days)
    } else if days < 365 {
        format!("{}mo ago", days / 30)
    } else {
        format!("{}y ago", days / 365)
    }
}

/// Opens a folder in the OS file manager (Explorer / Finder / xdg-open).
pub fn open_in_file_manager(path: &Path) {
    #[cfg(target_os = "windows")]
    {
        let _ = Command::new("explorer").arg(path).spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = Command::new("open").arg(path).spawn();
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let _ = Command::new("xdg-open").arg(path).spawn();
    }
}
