use super::{atomic, data, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs,
    net::IpAddr,
    time::{Duration, UNIX_EPOCH},
};
use tauri::AppHandle;

const SOURCE: &str = "https://raw.githubusercontent.com/Flowseal/zapret-discord-youtube/refs/heads/main/.service/ipset-service.txt";
const MAX: usize = 4 * 1024 * 1024;
pub const NONE: &str = "203.0.113.113/32";
pub const FILE: &str = "ipset-all.txt";

#[derive(Clone, Default, Serialize, Deserialize, PartialEq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum IpMode {
    #[default]
    None,
    Loaded,
    Personal,
    Any,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Filters {
    pub game: String,
    pub tcp: String,
    pub udp: String,
    pub ipset: IpMode,
}
impl Default for Filters {
    fn default() -> Self {
        Self {
            game: "disabled".into(),
            tcp: "1024-65535".into(),
            udp: "1024-65535".into(),
            ipset: IpMode::None,
        }
    }
}
pub fn valid_ports(value: &str) -> bool {
    fn port(s: &str) -> Option<u16> {
        if s.starts_with('0') || !s.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        s.parse().ok()
    }
    value.len() <= 512
        && value.split(',').all(|item| {
            let (a, b) = item.split_once('-').unwrap_or((item, item));
            matches!((port(a),port(b)), (Some(x),Some(y)) if x <= y)
        })
}
impl Filters {
    pub fn validate(&self) -> Result<()> {
        if !matches!(self.game.as_str(), "disabled" | "tcp" | "udp" | "all")
            || !valid_ports(&self.tcp)
            || !valid_ports(&self.udp)
        {
            return Err("Invalid game filter settings".into());
        }
        Ok(())
    }
    pub fn effective(&self, personal: &str, base: &str) -> Result<String> {
        match self.ipset {
            IpMode::None => Ok(format!("{NONE}\r\n")),
            IpMode::Any => Ok(String::new()),
            IpMode::Personal if count(personal)? == 0 => Err("Empty personal IPSet".into()),
            IpMode::Personal => Ok(personal.into()),
            IpMode::Loaded => {
                count(personal)?;
                if base.is_empty() {
                    return Err("Missing IPSet database".into());
                }
                Ok(format!("{base}\n{personal}"))
            }
        }
    }
}

pub(super) fn count(text: &str) -> Result<usize> {
    let mut n = 0;
    for line in text.lines() {
        let entry = line.split('#').next().unwrap_or("").trim();
        if entry.is_empty() {
            continue;
        }
        let (ip, prefix) = entry
            .split_once('/')
            .map_or((entry, None), |(a, b)| (a, Some(b)));
        let addr = ip.parse::<IpAddr>().map_err(|_| "Invalid IPSet address")?;
        if let Some(bits) = prefix {
            if !bits.bytes().all(|b| b.is_ascii_digit())
                || bits
                    .parse::<u8>()
                    .map_or(true, |b| b > if addr.is_ipv4() { 32 } else { 128 })
            {
                return Err("Invalid IPSet prefix".into());
            }
        }
        n += 1;
    }
    Ok(n)
}

#[derive(Serialize, Default)]
pub struct Database {
    pub entries: usize,
    updated: u64,
    pub hash: String,
    #[serde(skip)]
    pub text: String,
}
impl Database {
    fn parse(text: String, updated: u64) -> Result<Self> {
        let entries = count(&text)?;
        if entries == 0 || text.len() > MAX || text.trim() == NONE {
            return Err("Invalid IPSet database".into());
        }
        Ok(Self {
            entries,
            updated,
            hash: format!("{:x}", Sha256::digest(text.as_bytes())),
            text,
        })
    }
}
pub fn database(app: &AppHandle) -> Result<Database> {
    let path = data(app)?.join("ipset-flowseal.txt");
    if !path.exists() {
        return Ok(Database::default());
    }
    let meta = fs::metadata(&path).map_err(|e| e.to_string())?;
    if meta.len() > MAX as u64 {
        return Err("IPSet too large".into());
    }
    let updated = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .unwrap_or_default()
        .as_secs();
    Database::parse(
        fs::read_to_string(path).map_err(|e| e.to_string())?,
        updated,
    )
}
async fn download() -> Result<Database> {
    let _ = rustls::crypto::ring::default_provider().install_default();
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|e| e.to_string())?;
    let mut response = client.get(SOURCE).send().await.map_err(|e| e.to_string())?;
    if response.status() != reqwest::StatusCode::OK {
        return Err(response.status().to_string());
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|e| e.to_string())? {
        if bytes.len() + chunk.len() > MAX {
            return Err("IPSet too large".into());
        }
        bytes.extend_from_slice(&chunk);
    }
    Database::parse(String::from_utf8(bytes).map_err(|e| e.to_string())?, 0)
}
#[tauri::command]
pub async fn engine_ipset(app: AppHandle, update: bool) -> Result<Database> {
    let downloaded = if update {
        Some(download().await?)
    } else {
        None
    };
    crate::blocking(move || {
        if let Some(db) = downloaded {
            atomic(&data(&app)?.join("ipset-flowseal.txt"), db.text.as_bytes())?;
        }
        database(&app)
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires access to the Flowseal repository"]
    fn download_flowseal() {
        let db = tauri::async_runtime::block_on(download()).unwrap();
        println!("Validated {} IPSet entries", db.entries);
    }
    #[test]
    fn validates_ports_and_networks() {
        assert!(valid_ports("1,42-65535"));
        for invalid in ["0", "123-12", "1-2-3", "65536", "1,", "-1", "+1"] {
            assert!(!valid_ports(invalid))
        }
        assert_eq!(count("192.0.2.1\n# comment\n2001:db8::/32").unwrap(), 2);
        for invalid in ["", "<html>", "192.0.2.1/33", "::1/129", NONE] {
            assert!(Database::parse(invalid.into(), 0).is_err())
        }
    }
    #[test]
    fn modes_keep_personal_entries_separate() {
        let mut f = Filters::default();
        let personal = "192.0.2.1";
        assert_eq!(f.effective(personal, "").unwrap().trim(), NONE);
        f.ipset = IpMode::Any;
        assert_eq!(f.effective(personal, "").unwrap(), "");
        f.ipset = IpMode::Personal;
        assert!(f.effective("# empty", "").is_err());
        assert_eq!(f.effective(personal, "").unwrap(), personal);
        f.ipset = IpMode::Loaded;
        assert!(f.effective(personal, "").is_err());
        assert_eq!(f.effective(personal, "::1").unwrap(), "::1\n192.0.2.1");
    }
}
