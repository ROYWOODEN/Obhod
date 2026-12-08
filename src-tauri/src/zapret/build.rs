use base64::{engine::general_purpose::STANDARD, Engine};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fs, io::Read, path::Path};

pub type Result<T> = std::result::Result<T, String>;
pub const LIMIT: usize = 64 * 1024 * 1024;
pub const BUNDLED_ID: &str = "bundled-flowseal";
pub const BUNDLED: &str = "flowseal-1.10.4";
pub const USERS: [&str; 4] = [
    "list-general-user.txt",
    "list-exclude-user.txt",
    "ipset-exclude-user.txt",
    "ipset-all.txt",
];

#[derive(Serialize, Deserialize, Default)]
pub struct Package {
    pub files: BTreeMap<String, String>,
}
#[derive(Serialize)]
pub struct Strategy {
    pub id: String,
    pub name: String,
    pub file: String,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Info {
    version: String,
    strategies: Vec<Strategy>,
    original: BTreeMap<String, String>,
}

fn safe_name(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && !s.ends_with([' ', '.'])
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b" ._-()".contains(&b))
        && !matches!(
            s.split('.')
                .next()
                .unwrap_or("")
                .to_ascii_uppercase()
                .as_str(),
            "CON"
                | "AUX"
                | "NUL"
                | "PRN"
                | "COM1"
                | "COM2"
                | "COM3"
                | "COM4"
                | "COM5"
                | "COM6"
                | "COM7"
                | "COM8"
                | "COM9"
                | "LPT1"
                | "LPT2"
                | "LPT3"
                | "LPT4"
                | "LPT5"
                | "LPT6"
                | "LPT7"
                | "LPT8"
                | "LPT9"
        )
}
pub fn supported(path: &str) -> bool {
    let (dir, file) = path.split_once('/').unwrap_or(("", path));
    safe_name(file)
        && match dir {
            "" => file.ends_with(".bat"),
            "bin" => {
                matches!(
                    file,
                    "winws.exe"
                        | "winws2.exe"
                        | "windivert.dll"
                        | "windivert64.sys"
                        | "cygwin1.dll"
                ) || file.ends_with(".bin")
            }
            "lists" => file.ends_with(".txt"),
            "utils" => file == "game_filter.enabled",
            _ => false,
        }
}
impl Package {
    pub fn bytes(&self, key: &str) -> Result<Vec<u8>> {
        STANDARD
            .decode(
                self.files
                    .get(key)
                    .ok_or_else(|| format!("Missing {key}"))?,
            )
            .map_err(|e| e.to_string())
    }
    pub fn text(&self, key: &str) -> Result<String> {
        String::from_utf8(self.bytes(key)?).map_err(|e| e.to_string())
    }
    pub fn info(&self) -> Result<Info> {
        if !["bin/winws.exe", "bin/winws2.exe"]
            .iter()
            .any(|k| self.files.contains_key(*k))
        {
            return Err("Missing bin/winws.exe".into());
        }
        let mut strategies = Vec::new();
        let mut original = BTreeMap::new();
        for key in self.files.keys() {
            if key.ends_with(".bat")
                && key != "service.bat"
                && self.text(key).is_ok_and(|s| profile(&s).is_ok())
            {
                strategies.push(Strategy {
                    id: key.clone(),
                    name: key.trim_end_matches(".bat").into(),
                    file: key.clone(),
                });
            }
            if let Some(name) = key.strip_prefix("lists/") {
                original.insert(name.into(), self.text(key)?);
            }
        }
        strategies.sort_by_key(|s| (s.id != "general.bat", s.id.clone()));
        if strategies.is_empty() {
            return Err("No supported winws BAT profiles".into());
        }
        let version = self
            .text("service.bat")
            .unwrap_or_default()
            .lines()
            .find_map(|s| {
                s.trim()
                    .strip_prefix("set \"LOCAL_VERSION=")?
                    .strip_suffix('"')
                    .map(str::to_owned)
            })
            .unwrap_or_default();
        Ok(Info {
            version,
            strategies,
            original,
        })
    }
    pub fn from_folder(root: &Path) -> Result<Self> {
        let mut p = Self::default();
        let mut size = 0;
        for dir in ["", "bin", "lists", "utils"] {
            let path = root.join(dir);
            if !path.is_dir() {
                continue;
            }
            for entry in fs::read_dir(path).map_err(|e| e.to_string())? {
                let entry = entry.map_err(|e| e.to_string())?;
                let name = entry.file_name().to_string_lossy().to_lowercase();
                let key = if dir.is_empty() {
                    name
                } else {
                    format!("{dir}/{name}")
                };
                if !supported(&key) || !entry.file_type().map_err(|e| e.to_string())?.is_file() {
                    continue;
                }
                let file = fs::File::open(entry.path()).map_err(|e| e.to_string())?;
                p.insert(key, file, &mut size)?;
            }
        }
        Ok(p)
    }
    fn insert(&mut self, key: String, r: impl Read, total: &mut usize) -> Result<()> {
        let mut bytes = Vec::new();
        r.take((LIMIT - *total + 1) as u64)
            .read_to_end(&mut bytes)
            .map_err(|e| e.to_string())?;
        *total += bytes.len();
        if *total > LIMIT
            || self.files.len() >= 512
            || self.files.insert(key, STANDARD.encode(bytes)).is_some()
        {
            return Err("Build too large or duplicate filename".into());
        }
        Ok(())
    }
}

pub fn profile(script: &str) -> Result<(&str, Vec<String>)> {
    let mut lines = script.lines().map(str::trim);
    let first = lines
        .find(|s| s.to_ascii_lowercase().starts_with("start "))
        .ok_or("Missing start command")?;
    let lower = first.to_ascii_lowercase();
    let (exe, offset) = ["winws.exe", "winws2.exe"]
        .into_iter()
        .find_map(|exe| {
            let token = format!("\"%bin%{exe}\"");
            lower.find(&token).map(|i| (exe, i + token.len()))
        })
        .ok_or("Unsupported executable")?;
    let mut part = first[offset..].trim();
    let mut joined = String::new();
    loop {
        joined.push_str(part.trim_end_matches('^'));
        if !part.ends_with('^') {
            break;
        }
        joined.push(' ');
        part = lines.next().ok_or("Incomplete strategy")?;
    }
    if !joined.is_ascii() {
        return Err("Unsupported non-ASCII profile arguments".into());
    }
    let mut args = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    for c in joined.chars().chain([' ']) {
        match c {
            '"' => quoted = !quoted,
            ' ' | '\t' if !quoted => {
                if !current.is_empty() {
                    args.push(std::mem::take(&mut current))
                }
            }
            _ => current.push(c),
        }
    }
    if quoted || args.is_empty() {
        return Err("Invalid strategy arguments".into());
    }
    Ok((exe, args))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bundled_profiles() {
        let p = Package::from_folder(
            &Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("resources/zapret")
                .join(BUNDLED),
        )
        .unwrap();
        assert_eq!(p.info().unwrap().strategies.len(), 22);
    }
    #[test]
    fn rejects_unsafe_paths() {
        for bad in [
            "bin/../run.exe",
            "lists/con.txt",
            "bin/cmd.exe",
            "lists/a:b.txt",
            "bin/x/y.bin",
            "utils/run.ps1",
        ] {
            assert!(!supported(bad));
        }
    }
}
