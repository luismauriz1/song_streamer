// SPDX-License-Identifier: GPL-3.0-or-later
//! Message templates such as "Eltern von {Nummer} bitte zum Kinderraum".

/// Names of the placeholders in order, each once.
pub fn placeholders(template: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        rest = &rest[open + 1..];
        let Some(close) = rest.find('}') else { break };
        let name = rest[..close].trim().to_string();
        if !name.is_empty() && !out.contains(&name) {
            out.push(name);
        }
        rest = &rest[close + 1..];
    }
    out
}

pub fn fill(template: &str, values: &[(String, String)]) -> String {
    let mut out = String::new();
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        let Some(close) = rest[open..].find('}') else {
            break;
        };
        out.push_str(&rest[..open]);
        let name = rest[open + 1..open + close].trim();
        if let Some((_, v)) = values.iter().find(|(n, _)| n == name) {
            out.push_str(v.trim());
        }
        rest = &rest[open + close + 1..];
    }
    out.push_str(rest);
    out
}

/// Seconds from `now` (seconds of the day) until "HH:MM"; 0 when the time has passed.
pub fn seconds_until(time: &str, now: i64) -> Option<i64> {
    let (h, m) = time.trim().split_once([':', '.'])?;
    let (h, m): (i64, i64) = (h.trim().parse().ok()?, m.trim().parse().ok()?);
    if !(0..24).contains(&h) || !(0..60).contains(&m) {
        return None;
    }
    let diff = h * 3600 + m * 60 - now;
    // Shortly after midnight for an event before midnight etc.: never negative.
    Some(diff.max(0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn templates() {
        let t = "Eltern von {Nummer} bitte in {Raum}, {Nummer}!";
        assert_eq!(placeholders(t), ["Nummer", "Raum"]);
        let v = [
            ("Nummer".into(), " 42 ".into()),
            ("Raum".into(), "Raum 3".into()),
        ];
        assert_eq!(fill(t, &v), "Eltern von 42 bitte in Raum 3, 42!");
        assert_eq!(fill("ohne {Ende", &v), "ohne {Ende");
    }

    #[test]
    fn until() {
        assert_eq!(seconds_until("10:00", 9 * 3600), Some(3600));
        assert_eq!(seconds_until("10:00", 11 * 3600), Some(0));
        assert_eq!(seconds_until("25:00", 0), None);
    }
}
