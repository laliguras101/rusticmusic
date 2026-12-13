//! Small formatting helpers shared by the UI.

use std::time::Duration;

/// Formats a duration as `m:ss`, or `h:mm:ss` once it is an hour or longer.
pub fn duration(d: Duration) -> String {
    let total = d.as_secs();
    let (h, m, s) = (total / 3600, (total % 3600) / 60, total % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

/// Shortens `text` to at most `width`, ending it with an ellipsis when cut.
pub fn ellipsize(text: &str, width: usize) -> String {
    let mut out = String::new();
    let mut used = 0;
    for ch in text.chars() {
        if used + 1 > width {
            // We need room for the ellipsis, so drop the last character if
            // the text does not fit exactly.
            out.pop();
            out.push('…');
            return out;
        }
        out.push(ch);
        used += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_durations() {
        assert_eq!(duration(Duration::from_secs(0)), "0:00");
        assert_eq!(duration(Duration::from_secs(59)), "0:59");
        assert_eq!(duration(Duration::from_secs(61)), "1:01");
        assert_eq!(duration(Duration::from_secs(3661)), "1:01:01");
    }

    #[test]
    fn ellipsizes_only_when_needed() {
        assert_eq!(ellipsize("abc", 3), "abc");
        assert_eq!(ellipsize("abcd", 3), "ab…");
        assert_eq!(ellipsize("日本語です", 3), "日本…");
    }
}
