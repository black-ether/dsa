use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

pub const CONFIG_NAMES: &[&str] = &["dsa.map", ".dsa-map"];
pub const DEFAULT_MAP_0: &[&str] = &[
    "-bin",
    "--lines",
    "-d",
    "-c",
    "-af",
    "-sum",
    "-xd",
    "archive,fixtures",
];

#[derive(Debug)]
pub struct MapConfig {
    presets: BTreeMap<String, Vec<String>>,
}

impl MapConfig {
    pub fn defaults() -> Self {
        let mut presets = BTreeMap::new();
        presets.insert(
            "0".to_string(),
            DEFAULT_MAP_0.iter().map(|s| s.to_string()).collect(),
        );
        Self { presets }
    }

    pub fn from_text(text: &str) -> Result<Self, String> {
        let mut config = Self::defaults();
        config.apply_text(text)?;
        Ok(config)
    }

    fn apply_text(&mut self, text: &str) -> Result<(), String> {
        for (idx, raw_line) in text.lines().enumerate() {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let rest = line
                .strip_prefix("map")
                .filter(|r| r.starts_with(char::is_whitespace))
                .ok_or_else(|| {
                    format!("line {}: expected 'map <name>: <args>'", idx + 1)
                })?
                .trim_start();
            let sep = rest
                .find(|c| c == ':' || c == '=')
                .ok_or_else(|| format!("line {}: missing ':' after map name", idx + 1))?;
            let name = rest[..sep].trim();
            if name.is_empty() {
                return Err(format!("line {}: map name is empty", idx + 1));
            }
            let value = rest[sep + 1..].trim();
            let tokens = parse_value(value)
                .map_err(|err| format!("line {}: {}", idx + 1, err))?;
            if tokens.is_empty() {
                return Err(format!("line {}: map '{}' has no arguments", idx + 1, name));
            }
            self.presets.insert(name.to_string(), tokens);
        }
        Ok(())
    }

    pub fn preset(&self, name: &str) -> Option<&[String]> {
        self.presets.get(name).map(|v| v.as_slice())
    }

    pub fn available(&self) -> String {
        self.presets
            .keys()
            .map(|k| k.as_str())
            .collect::<Vec<_>>()
            .join(",")
    }
}

pub fn load_near(start: &Path) -> Result<Option<MapConfig>, String> {
    let Some(path) = find_config(start) else {
        return Ok(None);
    };
    load_file(&path).map(Some)
}

fn load_file(path: &Path) -> Result<MapConfig, String> {
    let text = fs::read_to_string(path)
        .map_err(|err| format!("{}: {}", path.display(), err))?;
    MapConfig::from_text(&text).map_err(|err| format!("{}: {}", path.display(), err))
}

pub fn load_global() -> Result<Option<MapConfig>, String> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(explicit) = std::env::var_os("DSA_MAP_CONFIG") {
        if !explicit.is_empty() {
            let path = PathBuf::from(explicit);
            if path.is_file() {
                return load_file(&path).map(Some);
            }
            return Err(format!("{}: not found", path.display()));
        }
    }
    if let Some(repo) = std::env::var_os("DSA_REPO") {
        if !repo.is_empty() {
            candidates.push(PathBuf::from(repo));
        }
    }
    candidates.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")));
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.to_path_buf());
        }
    }
    for dir in candidates {
        for name in CONFIG_NAMES {
            let candidate = dir.join(name);
            if candidate.is_file() {
                return load_file(&candidate).map(Some);
            }
        }
    }
    Ok(None)
}

pub fn find_config(start: &Path) -> Option<PathBuf> {
    let mut dir = if start.is_file() {
        start.parent()?.to_path_buf()
    } else {
        start.to_path_buf()
    };
    loop {
        for name in CONFIG_NAMES {
            let candidate = dir.join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
        if !dir.pop() {
            return None;
        }
    }
}

fn parse_value(raw: &str) -> Result<Vec<String>, String> {
    let tokens = split_words(raw)?;
    if tokens.len() == 1 && tokens[0].chars().any(char::is_whitespace) {
        let trimmed = raw.trim();
        let unquoted = if trimmed.len() >= 2
            && ((trimmed.starts_with('"') && trimmed.ends_with('"'))
                || (trimmed.starts_with('\'') && trimmed.ends_with('\'')))
        {
            Some(&trimmed[1..trimmed.len() - 1])
        } else {
            None
        };
        if let Some(inner) = unquoted {
            let inner_tokens = split_words(inner)?;
            if inner_tokens.len() > 1 {
                return Ok(inner_tokens);
            }
        }
    }
    Ok(tokens)
}

fn split_words(raw: &str) -> Result<Vec<String>, String> {
    let mut words = Vec::new();
    let mut current = String::new();
    let mut in_word = false;
    let mut quote: Option<char> = None;
    let mut chars = raw.chars();
    while let Some(c) = chars.next() {
        if let Some(q) = quote {
            if c == q {
                quote = None;
            } else if c == '\\' && q == '"' {
                if let Some(next) = chars.next() {
                    current.push(next);
                } else {
                    return Err("unterminated escape in map value".to_string());
                }
            } else {
                current.push(c);
            }
            in_word = true;
        } else {
            match c {
                '"' | '\'' => {
                    quote = Some(c);
                    in_word = true;
                }
                '\\' => {
                    if let Some(next) = chars.next() {
                        current.push(next);
                        in_word = true;
                    } else {
                        return Err("unterminated escape in map value".to_string());
                    }
                }
                c if c.is_whitespace() => {
                    if in_word {
                        words.push(std::mem::take(&mut current));
                        in_word = false;
                    }
                }
                _ => {
                    current.push(c);
                    in_word = true;
                }
            }
        }
    }
    if quote.is_some() {
        return Err("unterminated quote in map value".to_string());
    }
    if in_word {
        words.push(current);
    }
    Ok(words)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_map_lines_and_quotes() {
        let cfg = MapConfig::from_text(
            "# comment\n\
             map 0: -bin --lines -d -c -af -sum -xd \"archive,fixtures\"\n\
             map 1 = -bin --lines -c -af -sum -xd \"archive,fixtures\" --source\n",
        )
        .unwrap();
        assert_eq!(
            cfg.preset("0").unwrap(),
            &[
                "-bin",
                "--lines",
                "-d",
                "-c",
                "-af",
                "-sum",
                "-xd",
                "archive,fixtures"
            ]
        );
        assert_eq!(
            cfg.preset("1").unwrap(),
            &[
                "-bin",
                "--lines",
                "-c",
                "-af",
                "-sum",
                "-xd",
                "archive,fixtures",
                "--source"
            ]
        );
    }

    #[test]
    fn parses_whole_value_quoted_like_prompt() {
        let cfg = MapConfig::from_text(
            "map 0: \"-bin --lines -d -c -af -sum -xd \"archive,fixtures\"\"\n",
        )
        .unwrap();
        assert_eq!(cfg.preset("0").unwrap().last().unwrap(), "archive,fixtures");
        assert_eq!(cfg.preset("0").unwrap().len(), 8);
    }

    #[test]
    fn reports_bad_lines_with_line_numbers() {
        assert!(MapConfig::from_text("nope\n").unwrap_err().contains("line 1"));
        assert!(MapConfig::from_text("map 0 -af\n")
            .unwrap_err()
            .contains("missing ':'"));
        assert!(MapConfig::from_text("map 0: \"oops\n")
            .unwrap_err()
            .contains("unterminated quote"));
    }
}
