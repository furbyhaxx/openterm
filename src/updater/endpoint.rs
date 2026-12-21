//! Resolves which release listing the updater talks to (mirrors OpenAudible's strategy).
//!
//! Release builds always query public GitHub Releases (`furbyhaxx/openterm`). Debug builds never
//! contact GitHub; they require `OPENTERM_UPDATE_API_URL` or `update-endpoint.txt` in the app
//! config directory pointing to loopback or the Android emulator host (`10.0.2.2`).

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdateEndpoint {
    pub url: String,
    pub allowed_download_origin: Option<String>,
}

impl UpdateEndpoint {
    pub fn public() -> Self {
        Self {
            url: format!(
                "https://api.github.com/repos/{}/releases/latest",
                super::DEFAULT_GITHUB_REPO
            ),
            allowed_download_origin: None,
        }
    }

    pub fn check_download_url(&self, download_url: &str) -> Result<(), String> {
        let parsed =
            url::Url::parse(download_url).map_err(|e| format!("Invalid download URL: {e}"))?;
        if let Some(expected_origin) = &self.allowed_download_origin {
            let actual = format!(
                "{}://{}{}",
                parsed.scheme(),
                parsed.host_str().unwrap_or_default(),
                parsed.port().map(|p| format!(":{p}")).unwrap_or_default()
            );
            if actual != *expected_origin {
                return Err(format!(
                    "Download origin {actual} does not match test endpoint {expected_origin}"
                ));
            }
            return Ok(());
        }
        if parsed.scheme() != "https" {
            return Err("Release downloads must use HTTPS.".into());
        }
        let host = parsed.host_str().unwrap_or_default();
        if host == "github.com"
            || host == "api.github.com"
            || host.ends_with(".githubusercontent.com")
        {
            Ok(())
        } else {
            Err(format!("Unexpected download host: {host}"))
        }
    }
}

#[cfg(any(debug_assertions, test))]
fn origin_of(url: &str) -> Option<String> {
    let parsed = url::Url::parse(url).ok()?;
    let host = parsed.host_str()?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return None;
    }
    Some(format!(
        "{}://{}{}",
        parsed.scheme(),
        host,
        parsed.port().map(|p| format!(":{p}")).unwrap_or_default()
    ))
}

#[cfg(any(debug_assertions, test))]
fn allowed_test_host(url: &url::Url) -> bool {
    matches!(url.host_str(), Some("127.0.0.1" | "localhost" | "::1" | "[::1]" | "10.0.2.2"))
}

#[cfg(any(debug_assertions, test))]
fn injected(raw: &str) -> Result<UpdateEndpoint, String> {
    let trimmed = raw.trim();
    let parsed =
        url::Url::parse(trimmed).map_err(|e| format!("Invalid test update endpoint URL: {e}"))?;
    if !allowed_test_host(&parsed) {
        return Err("Debug update endpoint must point to loopback or 10.0.2.2.".into());
    }
    let origin =
        origin_of(trimmed).ok_or_else(|| "Unsupported test update endpoint scheme.".to_string())?;
    Ok(UpdateEndpoint {
        url: trimmed.to_owned(),
        allowed_download_origin: Some(origin),
    })
}

#[cfg(debug_assertions)]
pub fn resolve() -> Result<UpdateEndpoint, String> {
    if let Ok(env_url) = std::env::var("OPENTERM_UPDATE_API_URL") {
        if !env_url.trim().is_empty() {
            return injected(&env_url);
        }
    }
    if let Some(dirs) = hobel::dirs::AppDirs::new(crate::platform::STORAGE_APP_ID) {
        let p = dirs.config().join("update-endpoint.txt");
        if let Ok(contents) = std::fs::read_to_string(p) {
            if !contents.trim().is_empty() {
                return injected(&contents);
            }
        }
    }
    Err("Debug builds never query public GitHub Releases (set OPENTERM_UPDATE_API_URL for local testing).".into())
}

#[cfg(not(debug_assertions))]
pub fn resolve() -> Result<UpdateEndpoint, String> {
    Ok(UpdateEndpoint::public())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_non_loopback_in_debug_injection() {
        assert!(injected("https://example.com/latest").is_err());
        assert!(injected("http://127.0.0.1:8080/latest").is_ok());
        assert!(injected("http://10.0.2.2:8080/latest").is_ok());
    }
}
