// src/cloudflare.rs

/// Cloudflare API access for creating the site's A record, read from the
/// environment (CLOUDFLARE_API_TOKEN, CLOUDFLARE_DEFAULT_IP).
#[derive(Debug, Clone)]
pub struct Cloudflare {
    pub api_token: String,
    pub default_ip: String,
}

impl Cloudflare {
    /// Read from CLOUDFLARE_API_TOKEN and CLOUDFLARE_DEFAULT_IP.
    /// Both must be non-empty; missing values disable the DNS step.
    pub fn from_env() -> Result<Self, String> {
        let api_token = std::env::var("CLOUDFLARE_API_TOKEN")
            .map_err(|_| "CLOUDFLARE_API_TOKEN is not set".to_string())?;
        let default_ip = std::env::var("CLOUDFLARE_DEFAULT_IP")
            .map_err(|_| "CLOUDFLARE_DEFAULT_IP is not set".to_string())?;
        if api_token.trim().is_empty() {
            return Err("CLOUDFLARE_API_TOKEN is empty".into());
        }
        if default_ip.trim().is_empty() {
            return Err("CLOUDFLARE_DEFAULT_IP is empty".into());
        }
        Ok(Cloudflare {
            api_token,
            default_ip,
        })
    }

    /// Mask the token so it never appears in dry-run or failure output.
    pub fn mask<'a>(&self, text: &'a str) -> std::borrow::Cow<'a, str> {
        std::borrow::Cow::Owned(text.replace(&self.api_token, "***"))
    }
}
