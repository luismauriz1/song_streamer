// SPDX-License-Identifier: GPL-3.0-or-later
//! Addresses of web pages and YouTube videos.

/// Complete what the user typed; only http and https are accepted.
pub fn normalize(input: &str) -> Option<String> {
    let text = input.trim();
    if text.is_empty() || text.contains(char::is_whitespace) {
        return None;
    }
    let lower = text.to_lowercase();
    let url = if lower.starts_with("http://") || lower.starts_with("https://") {
        text.to_string()
    } else if text.contains("://") || !text.contains(['.', ':']) {
        return None;
    } else {
        format!("https://{text}")
    };
    let host = host(&url)?;
    if host.is_empty() || (!host.contains('.') && host != "localhost") {
        return None;
    }
    Some(match video_id(&url) {
        Some(id) => format!("https://www.youtube.com/watch?v={id}{}", start_time(&url)),
        None => url,
    })
}

/// Host name without port, in lower case.
pub fn host(url: &str) -> Option<String> {
    let rest = url.split_once("://")?.1;
    let authority = rest.split(['/', '?', '#']).next()?;
    let host = authority.rsplit('@').next()?;
    Some(host.split(':').next()?.to_lowercase())
}

pub fn is_youtube(url: &str) -> bool {
    video_id(url).is_some()
}

/// Query for the page with the embedded player: video id and start in seconds.
pub fn youtube_query(url: &str) -> Option<String> {
    let id = video_id(url)?;
    let start = parameter(url, "t").map_or(0, seconds);
    Some(format!("v={id}&t={start}"))
}

/// "90", "90s" and "1h2m3s" are all in use.
fn seconds(text: &str) -> u32 {
    let (mut total, mut number) = (0u32, 0u32);
    for c in text.chars() {
        let unit = match c {
            '0'..='9' => {
                number = number
                    .saturating_mul(10)
                    .saturating_add(c as u32 - '0' as u32);
                continue;
            }
            'h' => 3600,
            'm' => 60,
            _ => 1,
        };
        total = total.saturating_add(number.saturating_mul(unit));
        number = 0;
    }
    total.saturating_add(number)
}

/// Video id of the usual kinds of YouTube links.
fn video_id(url: &str) -> Option<String> {
    let host = host(url)?;
    let path = url
        .split_once("://")?
        .1
        .split_once('/')
        .map_or("", |(_, p)| p);
    let id = if host == "youtu.be" {
        path
    } else if matches!(
        host.trim_start_matches("www.").trim_start_matches("m."),
        "youtube.com" | "youtube-nocookie.com"
    ) {
        ["shorts/", "live/", "embed/"]
            .iter()
            .find_map(|p| path.strip_prefix(p))
            .or_else(|| parameter(url, "v"))?
    } else {
        return None;
    };
    let id: String = id
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
        .collect();
    (id.len() == 11).then_some(id)
}

fn start_time(url: &str) -> String {
    parameter(url, "t")
        .or_else(|| parameter(url, "start"))
        .filter(|t| !t.is_empty() && t.chars().all(|c| c.is_ascii_alphanumeric()))
        .map(|t| format!("&t={t}"))
        .unwrap_or_default()
}

fn parameter<'a>(url: &'a str, name: &str) -> Option<&'a str> {
    let query = url.split_once('?')?.1.split('#').next()?;
    query
        .split('&')
        .find_map(|p| p.strip_prefix(name)?.strip_prefix('='))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses() {
        let n = |s| normalize(s);
        assert_eq!(n(" ekd.de/x?a=1 ").as_deref(), Some("https://ekd.de/x?a=1"));
        assert_eq!(
            n("http://localhost:80/a").as_deref(),
            Some("http://localhost:80/a")
        );
        assert_eq!(n("HTTPS://A.de").as_deref(), Some("HTTPS://A.de"));
        for bad in [
            "",
            "hallo",
            "zwei worte.de",
            "file:///etc/passwd",
            "javascript:alert(1)",
            "https://",
        ] {
            assert_eq!(n(bad), None, "{bad}");
        }
        let v = Some("https://www.youtube.com/watch?v=abcdefghi-_".to_string());
        for u in [
            "youtu.be/abcdefghi-_?si=xyz",
            "https://www.youtube.com/watch?list=1&v=abcdefghi-_",
            "https://m.youtube.com/shorts/abcdefghi-_",
        ] {
            assert_eq!(n(u), v);
        }
        assert_eq!(
            n("https://youtu.be/abcdefghi-_?t=42"),
            v.map(|v| v + "&t=42")
        );
        assert!(!is_youtube(
            "https://youtube.com.example.org/watch?v=abcdefghi-_"
        ));
        assert!(!is_youtube("https://www.youtube.com/"));
        for (t, want) in [("", 0), ("?t=90", 90), ("?t=90s", 90), ("?t=1h2m3s", 3723)] {
            let url = normalize(&format!("https://youtu.be/abcdefghi-_{t}")).unwrap();
            assert_eq!(youtube_query(&url), Some(format!("v=abcdefghi-_&t={want}")));
        }
    }
}
