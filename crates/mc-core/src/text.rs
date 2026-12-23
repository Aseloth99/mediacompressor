//! Sizes and times as text, for the command line and the log (the window formats its own, `src/lib/format.ts`).

/// 1.x's sizes: 1024-based with one digit ("4.2 MB").
pub fn size(bytes: u64) -> String {
    let mut v = bytes as f64;
    for unit in ["B", "KB", "MB", "GB", "TB"] {
        if v < 1024.0 {
            return if unit == "B" { format!("{bytes} B") } else { format!("{v:.1} {unit}") };
        }
        v /= 1024.0;
    }
    format!("{v:.1} PB")
}

pub fn duration(seconds: f64, tr: bool) -> String {
    let total = seconds.max(0.0).round() as u64;
    let (h, m, s) = (total / 3600, total % 3600 / 60, total % 60);
    let (hu, mu, su) = if tr { ("sa", "dk", "sn") } else { ("h", "min", "s") };
    if h > 0 {
        format!("{h} {hu} {m} {mu}")
    } else if m > 0 {
        format!("{m} {mu} {s} {su}")
    } else {
        format!("{s} {su}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_and_times() {
        assert_eq!(size(512), "512 B");
        assert_eq!(size(4_400_000), "4.2 MB");
        assert_eq!(duration(75.4, true), "1 dk 15 sn");
        assert_eq!(duration(3700.0, false), "1 h 1 min");
    }
}
