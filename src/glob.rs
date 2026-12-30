use regex::{Regex, RegexBuilder};

/// Match a shell-style glob case-insensitively, like Bash
/// `[[ $name == $pattern ]]` with nocasematch.
#[derive(Clone)]
pub struct GlobMatcher {
    re: Regex,
}

impl GlobMatcher {
    pub fn new(pattern: &str) -> Self {
        Self::new_with_case(pattern, true)
    }

    pub fn new_case_sensitive(pattern: &str) -> Self {
        Self::new_with_case(pattern, false)
    }

    fn new_with_case(pattern: &str, case_insensitive: bool) -> Self {
        let translated = glob_to_regex(pattern);
        let build = |pat: String| {
            let mut b = RegexBuilder::new(&pat);
            b.case_insensitive(case_insensitive);
            b.dot_matches_new_line(true);
            b.build()
        };
        let re = build(format!("^{}$", translated)).unwrap_or_else(|_| {
            let literal = regex::escape(pattern);
            build(format!("^{}$", literal)).expect("literal regex")
        });
        Self { re }
    }

    pub fn is_match(&self, name: &str) -> bool {
        self.re.is_match(name)
    }
}

fn glob_to_regex(pattern: &str) -> String {
    let chars: Vec<char> = pattern.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        match chars[i] {
            '*' => {
                out.push_str(".*");
                i += 1;
            }
            '?' => {
                out.push('.');
                i += 1;
            }
            '\\' => {
                if i + 1 < chars.len() {
                    out.push_str(&regex::escape(&chars[i + 1].to_string()));
                    i += 2;
                } else {
                    out.push_str("\\\\");
                    i += 1;
                }
            }
            '[' => {
                if let Some(end) = find_class_end(&chars, i + 1) {
                    out.push('[');
                    let mut j = i + 1;
                    if j < end && (chars[j] == '!' || chars[j] == '^') {
                        out.push('^');
                        j += 1;
                    }
                    if j < end && chars[j] == ']' {
                        out.push_str("\\]");
                        j += 1;
                    }
                    while j < end {
                        if chars[j] == '[' && j + 1 < end && chars[j + 1] == ':' {
                            if let Some(rel) = find_posix_class(&chars[j..end]) {
                                for c in &chars[j..j + rel] {
                                    out.push(*c);
                                }
                                j += rel;
                                continue;
                            }
                        }
                        if chars[j] == '\\' && j + 1 < end {
                            out.push('\\');
                            out.push(chars[j + 1]);
                            j += 2;
                        } else {
                            if chars[j] == '\\' || chars[j] == ']' {
                                out.push('\\');
                            }
                            out.push(chars[j]);
                            j += 1;
                        }
                    }
                    out.push(']');
                    i = end + 1;
                } else {
                    out.push_str("\\[");
                    i += 1;
                }
            }
            c => {
                out.push_str(&regex::escape(&c.to_string()));
                i += 1;
            }
        }
    }
    out
}

fn find_class_end(chars: &[char], start: usize) -> Option<usize> {
    let mut j = start;
    if j < chars.len() && (chars[j] == '!' || chars[j] == '^') {
        j += 1;
    }
    if j < chars.len() && chars[j] == ']' {
        j += 1;
    }
    while j < chars.len() {
        if chars[j] == '[' && j + 1 < chars.len() && chars[j + 1] == ':' {
            if let Some(rel) = find_posix_class(&chars[j..]) {
                j += rel;
                continue;
            }
        }
        if chars[j] == ']' {
            return Some(j);
        }
        j += 1;
    }
    None
}

fn find_posix_class(chars: &[char]) -> Option<usize> {
    if chars.len() < 4 || chars[0] != '[' || chars[1] != ':' {
        return None;
    }
    let mut j = 2;
    while j + 1 < chars.len() {
        if chars[j] == ':' && chars[j + 1] == ']' {
            return Some(j + 2);
        }
        j += 1;
    }
    None
}
