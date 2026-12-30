use std::env;
use std::ffi::OsStr;
use std::fs;
use std::io::IsTerminal;
use std::path::PathBuf;

use crate::util::{ascii_lower, env_is_absolute, env_path};

#[allow(dead_code)]
pub struct Colors {
    pub file: String,
    pub folder: String,
    pub gray: &'static str,
    pub bold_white: &'static str,
    pub bold_yellow: &'static str,
    pub reset: &'static str,
    pub enabled: bool,
}

impl Colors {
    pub fn plain() -> Self {
        Self {
            file: String::new(),
            folder: String::new(),
            gray: "",
            bold_white: "",
            bold_yellow: "",
            reset: "",
            enabled: false,
        }
    }

    pub fn for_stdout(show_json: bool) -> Self {
        let terminal = std::io::stdout().is_terminal();
        let term = env::var_os("TERM");
        let no_color = env::var_os("NO_COLOR");
        #[cfg(windows)]
        if terminal && !show_json {
            let term_ok = term.as_deref() != Some(OsStr::new("dumb"));
            let no_color_ok = no_color.as_deref().map(|v| v.is_empty()).unwrap_or(true);
            if term_ok && no_color_ok {
                enable_virtual_terminal_processing();
            }
        }
        Self::resolve(show_json, terminal, term.as_deref(), no_color.as_deref(), &EnvConfig)
    }

    pub fn resolve(
        show_json: bool,
        is_terminal: bool,
        term: Option<&OsStr>,
        no_color: Option<&OsStr>,
        config_env: &dyn ConfigEnv,
    ) -> Self {
        let term_ok = term.map(|t| t != "dumb").unwrap_or(true);
        let no_color_ok = no_color.map(|v| v.is_empty()).unwrap_or(true);
        if show_json || !is_terminal || !term_ok || !no_color_ok {
            return Self::plain();
        }
        let mut colors = Self {
            file: "\x1b[32m".to_string(),
            folder: "\x1b[1;32m".to_string(),
            gray: "\x1b[90m",
            bold_white: "\x1b[1;37m",
            bold_yellow: "\x1b[1;33m",
            reset: "\x1b[0m",
            enabled: true,
        };
        if let Some(path) = config_path(config_env) {
            colors.load_file(&path);
        }
        colors
    }

    fn load_file(&mut self, path: &PathBuf) {
        let content = match fs::read(path) {
            Ok(c) => c,
            Err(_) => return,
        };
        let text = String::from_utf8_lossy(&content);
        for raw_line in text.split('\n') {
            let mut line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
            if let Some(rest) = line.strip_prefix('\u{feff}') {
                line = rest;
            }
            let line = line.trim_start_matches(|c: char| c.is_whitespace());
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if !line.contains('=') {
                continue;
            }
            let key_raw = line.split('=').next().unwrap_or("");
            let value_raw = &line[key_raw.len() + 1..];
            let value_no_comment = value_raw.split('#').next().unwrap_or("");
            let key = ascii_lower(key_raw.trim_end_matches(|c: char| c.is_whitespace()));
            let value = value_no_comment.trim_matches(|c: char| c.is_whitespace());
            let style = match parse_style(value) {
                Some(s) => s,
                None => continue,
            };
            match key.as_str() {
                "file" => self.file = style,
                "folder" => self.folder = style,
                _ => {}
            }
        }
    }
}

pub trait ConfigEnv {
    fn var(&self, key: &str) -> Option<std::ffi::OsString>;
}

struct EnvConfig;

impl ConfigEnv for EnvConfig {
    fn var(&self, key: &str) -> Option<std::ffi::OsString> {
        env::var_os(key)
    }
}

fn config_path(config_env: &dyn ConfigEnv) -> Option<PathBuf> {
    if let Some(xdg) = config_env.var("XDG_CONFIG_HOME") {
        if env_is_absolute(&xdg) {
            let mut p = env_path(&xdg);
            p.push("powerpath-bash");
            p.push("colors.conf");
            return Some(p);
        }
    }
    if let Some(home) = config_env.var("HOME") {
        if env_is_absolute(&home) {
            let mut p = env_path(&home);
            p.push(".config");
            p.push("powerpath-bash");
            p.push("colors.conf");
            return Some(p);
        }
    }
    None
}

#[cfg(windows)]
fn enable_virtual_terminal_processing() {
    use std::ffi::c_void;
    #[link(name = "kernel32")]
    extern "system" {
        fn GetStdHandle(n_std_handle: u32) -> *mut c_void;
        fn GetConsoleMode(h_console_handle: *mut c_void, mode: *mut u32) -> i32;
        fn SetConsoleMode(h_console_handle: *mut c_void, mode: u32) -> i32;
    }
    const STD_OUTPUT_HANDLE: u32 = 0xFFFF_FFF5; // -11 as DWORD
    const ENABLE_VIRTUAL_TERMINAL_PROCESSING: u32 = 0x0004;
    unsafe {
        let handle = GetStdHandle(STD_OUTPUT_HANDLE);
        if handle.is_null() || handle as isize == -1 {
            return;
        }
        let mut mode = 0u32;
        if GetConsoleMode(handle, &mut mode) != 0 {
            let _ = SetConsoleMode(handle, mode | ENABLE_VIRTUAL_TERMINAL_PROCESSING);
        }
    }
}

fn parse_style(value: &str) -> Option<String> {
    let lowered = ascii_lower(value);
    let with_spaces = lowered.replace(',', " ");
    let mut codes = Vec::new();
    for word in with_spaces.split_whitespace() {
        let code: Option<String> = match word {
            "bold" => Some("1".to_string()),
            "dim" => Some("2".to_string()),
            "italic" => Some("3".to_string()),
            "underline" => Some("4".to_string()),
            "black" => Some("30".to_string()),
            "red" => Some("31".to_string()),
            "green" => Some("32".to_string()),
            "yellow" => Some("33".to_string()),
            "blue" => Some("34".to_string()),
            "magenta" => Some("35".to_string()),
            "cyan" => Some("36".to_string()),
            "white" => Some("37".to_string()),
            "bright-black" | "gray" | "grey" => Some("90".to_string()),
            "bright-red" => Some("91".to_string()),
            "bright-green" => Some("92".to_string()),
            "bright-yellow" => Some("93".to_string()),
            "bright-blue" => Some("94".to_string()),
            "bright-magenta" => Some("95".to_string()),
            "bright-cyan" => Some("96".to_string()),
            "bright-white" => Some("97".to_string()),
            "none" | "default" => continue,
            other => {
                if !other.is_empty()
                    && other
                        .bytes()
                        .all(|b| b.is_ascii_digit() || b == b';')
                    && !other.starts_with(';')
                    && !other.ends_with(';')
                    && !other.contains(";;")
                {
                    Some(other.to_string())
                } else {
                    return None;
                }
            }
        };
        if let Some(c) = code {
            codes.push(c);
        }
    }
    if codes.is_empty() {
        Some(String::new())
    } else {
        Some(format!("\x1b[{}m", codes.join(";")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    struct MapEnv(HashMap<String, std::ffi::OsString>);
    impl ConfigEnv for MapEnv {
        fn var(&self, key: &str) -> Option<std::ffi::OsString> {
            self.0.get(key).cloned()
        }
    }

    #[test]
    fn style_parser_matches_bash() {
        assert_eq!(parse_style("gray"), Some("\x1b[90m".to_string()));
        assert_eq!(parse_style("bold green"), Some("\x1b[1;32m".to_string()));
        assert_eq!(parse_style("bright-cyan"), Some("\x1b[96m".to_string()));
        assert_eq!(parse_style("38;5;196"), Some("\x1b[38;5;196m".to_string()));
        assert_eq!(parse_style("none"), Some(String::new()));
        assert_eq!(parse_style("notacolor"), None);
        assert_eq!(parse_style("bold, blue"), Some("\x1b[1;34m".to_string()));
    }

    #[test]
    fn no_color_and_term_gating() {
        let env = MapEnv(HashMap::new());
        let plain = |c: Colors| !c.enabled;
        assert!(!plain(Colors::resolve(false, true, Some(OsStr::new("xterm")), None, &env)));
        assert!(plain(Colors::resolve(true, true, Some(OsStr::new("xterm")), None, &env)));
        assert!(plain(Colors::resolve(false, false, Some(OsStr::new("xterm")), None, &env)));
        assert!(plain(Colors::resolve(false, true, Some(OsStr::new("dumb")), None, &env)));
        assert!(plain(Colors::resolve(false, true, Some(OsStr::new("xterm")), Some(OsStr::new("1")), &env)));
        assert!(!plain(Colors::resolve(false, true, Some(OsStr::new("xterm")), Some(OsStr::new("")), &env)));
    }

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "dsa-colors-{}-{}-{}",
            tag,
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn config_file_parsing_and_precedence() {
        let dir = temp_dir("xdg");
        let config = dir.join("powerpath-bash/colors.conf");
        fs::create_dir_all(config.parent().unwrap()).unwrap();
        fs::write(
            &config,
            b"\xef\xbb\xbf# comment\r\nfile = bright-cyan # files\r\nFOLDER=bold, blue\r\nbookmark=none\r\nfile=notacolor\r\n",
        )
        .unwrap();
        let mut map = HashMap::new();
        map.insert("XDG_CONFIG_HOME".to_string(), dir.as_os_str().to_os_string());
        let env = MapEnv(map);
        let colors = Colors::resolve(false, true, Some(OsStr::new("xterm")), None, &env);
        assert!(colors.enabled);
        assert_eq!(colors.bold_yellow, "\x1b[1;33m");
        assert_eq!(colors.file, "\x1b[96m");
        assert_eq!(colors.folder, "\x1b[1;34m");
        let _ = fs::remove_dir_all(&dir);

        let dir = temp_dir("home");
        let config = dir.join(".config/powerpath-bash/colors.conf");
        fs::create_dir_all(config.parent().unwrap()).unwrap();
        fs::write(&config, b"file=red\nfolder=\n").unwrap();
        let mut map = HashMap::new();
        map.insert("HOME".to_string(), dir.as_os_str().to_os_string());
        let env = MapEnv(map);
        let colors = Colors::resolve(false, true, Some(OsStr::new("xterm")), None, &env);
        assert_eq!(colors.file, "\x1b[31m");
        assert_eq!(colors.folder, "");
        let _ = fs::remove_dir_all(&dir);
    }
}
