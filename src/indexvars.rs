use std::fs;
use std::io;
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shell {
    Bash,
    PowerShell,
}

fn bash_single_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

fn powershell_single_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "''"))
}

/// Render the wrapper protocol file: full new set of `$aN` assignments
/// plus the count. The wrapper owns unsetting stale tail variables.
pub fn render(shell: Shell, paths: &[String]) -> String {
    let mut out = String::new();
    match shell {
        Shell::Bash => {
            out.push_str(&format!("_asd_index_var_count={}\n", paths.len()));
            for (idx, path) in paths.iter().enumerate() {
                out.push_str(&format!("a{}={}\n", idx + 1, bash_single_quote(path)));
            }
        }
        Shell::PowerShell => {
            out.push_str(&format!(
                "$global:_asd_index_var_count = {}\n",
                paths.len()
            ));
            for (idx, path) in paths.iter().enumerate() {
                out.push_str(&format!(
                    "$global:a{} = {}\n",
                    idx + 1,
                    powershell_single_quote(path)
                ));
            }
        }
    }
    out
}

pub fn write_file(path: &Path, shell: Shell, paths: &[String]) -> io::Result<()> {
    fs::write(path, render(shell, paths))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bash_assignments_quote_and_count() {
        let paths = vec![
            "/tmp/a b".to_string(),
            "/tmp/it's\nhere".to_string(),
        ];
        let text = render(Shell::Bash, &paths);
        assert_eq!(
            text,
            "_asd_index_var_count=2\na1='/tmp/a b'\na2='/tmp/it'\\''s\nhere'\n"
        );
    }

    #[test]
    fn powershell_assignments_quote_and_count() {
        let paths = vec!["C:/a b".to_string(), "C:/it's".to_string()];
        let text = render(Shell::PowerShell, &paths);
        assert_eq!(
            text,
            "$global:_asd_index_var_count = 2\n$global:a1 = 'C:/a b'\n$global:a2 = 'C:/it''s'\n"
        );
    }

    #[test]
    fn empty_listing_still_emits_zero_count() {
        assert_eq!(render(Shell::Bash, &[]), "_asd_index_var_count=0\n");
        assert_eq!(
            render(Shell::PowerShell, &[]),
            "$global:_asd_index_var_count = 0\n"
        );
    }
}
