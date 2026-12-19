use serde::Deserialize;
use std::time::Duration;

pub const REPO: &str = "rebellious2012/AgenaHub";
pub const RELEASES_URL: &str = "https://github.com/rebellious2012/AgenaHub/releases/latest";

#[derive(Debug, Clone)]
pub struct ReleaseInfo {
    pub version: String,
    pub url: String,
}

#[derive(Debug, Deserialize)]
struct GithubRelease {
    tag_name: String,
    html_url: Option<String>,
}

/// Проверяет последний релиз на GitHub. Возвращает Some, если есть версия новее текущей.
pub fn check_latest(current_version: &str) -> Result<Option<ReleaseInfo>, String> {
    let url = format!("https://api.github.com/repos/{REPO}/releases/latest");
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(10)))
        .build()
        .into();

    let mut response = match agent
        .get(&url)
        .header("Accept", "application/vnd.github+json")
        .header("User-Agent", "AgenaHub")
        .call()
    {
        Ok(r) => r,
        Err(ureq::Error::StatusCode(404)) => return Ok(None), // релизов ещё нет
        Err(err) => return Err(format!("не удалось проверить обновления: {err}")),
    };

    let release: GithubRelease = response
        .body_mut()
        .read_json()
        .map_err(|err| format!("не удалось прочитать ответ GitHub: {err}"))?;

    let latest = normalize_version(&release.tag_name);
    let current = normalize_version(current_version);
    if is_newer(&latest, &current) {
        Ok(Some(ReleaseInfo {
            version: latest,
            url: release.html_url.unwrap_or_else(|| RELEASES_URL.to_owned()),
        }))
    } else {
        Ok(None)
    }
}

fn normalize_version(v: &str) -> String {
    v.trim()
        .trim_start_matches('v')
        .trim_start_matches('V')
        .trim()
        .to_owned()
}

fn parse_parts(v: &str) -> Vec<u64> {
    v.split(|c: char| !c.is_ascii_digit())
        .filter(|s| !s.is_empty())
        .filter_map(|s| s.parse::<u64>().ok())
        .collect()
}

fn is_newer(latest: &str, current: &str) -> bool {
    let l = parse_parts(latest);
    let c = parse_parts(current);
    if l.is_empty() || c.is_empty() {
        return latest != current;
    }
    let n = l.len().max(c.len());
    for i in 0..n {
        let lv = *l.get(i).unwrap_or(&0);
        let cv = *c.get(i).unwrap_or(&0);
        if lv > cv {
            return true;
        }
        if lv < cv {
            return false;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_strips_v() {
        assert_eq!(normalize_version("v1.2.3"), "1.2.3");
        assert_eq!(normalize_version("1.2.3"), "1.2.3");
    }

    #[test]
    fn compares_versions() {
        assert!(is_newer("1.2.4", "1.2.3"));
        assert!(is_newer("1.3.0", "1.2.9"));
        assert!(is_newer("2.0.0", "1.9.9"));
        assert!(!is_newer("1.2.3", "1.2.3"));
        assert!(!is_newer("1.2.2", "1.2.3"));
    }
}
