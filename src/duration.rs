//! Durations typed by people: `300`, `300s`, `5m`, `1h`, `2d`.

/// Seconds in `s`. A bare number means seconds.
pub fn parse_secs(s: &str) -> Result<u64, String> {
    let s = s.trim();
    let split = s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len());
    let (num, unit) = s.split_at(split);
    let n: u64 = num.parse().map_err(|_| format!("not a duration: {s:?} (try 300, 5m, 1h, 2d)"))?;
    let mult = match unit {
        "" | "s" => 1,
        "m" => 60,
        "h" => 3600,
        "d" => 86_400,
        _ => return Err(format!("unknown unit {unit:?} in {s:?} (use s, m, h or d)")),
    };
    const MAX_SECS: u64 = 10 * 366 * 86_400; // ten years is plenty, and keeps time math in range
    n.checked_mul(mult).filter(|v| *v <= MAX_SECS).ok_or_else(|| format!("duration too large: {s:?} (max 10 years)"))
}
