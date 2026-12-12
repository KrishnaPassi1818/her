use std::collections::HashMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use crate::{AppEntry, AppId, AppSource};

pub fn app_search_dirs() -> Vec<(PathBuf, AppSource)> {
    let mut dirs = Vec::new();
    let mut push_unique = |p: PathBuf, src: AppSource| {
        if !dirs.iter().any(|(existing, _)| existing == &p) {
            dirs.push((p, src));
        }
    };

    if let Ok(xdg_dirs) = env::var("XDG_DATA_DIRS") {
        for part in xdg_dirs.split(':').filter(|s| !s.is_empty()) {
            push_unique(PathBuf::from(part).join("applications"), AppSource::System);
        }
    }
    push_unique(PathBuf::from("/usr/share/applications"), AppSource::System);
    push_unique(
        PathBuf::from("/usr/local/share/applications"),
        AppSource::System,
    );
    push_unique(
        PathBuf::from("/var/lib/flatpak/exports/share/applications"),
        AppSource::System,
    );

    if let Ok(xdg_home) = env::var("XDG_DATA_HOME") {
        if !xdg_home.is_empty() {
            push_unique(
                PathBuf::from(xdg_home).join("applications"),
                AppSource::User,
            );
        }
    }
    if let Ok(home) = env::var("HOME") {
        let h = PathBuf::from(home);
        push_unique(h.join(".local/share/applications"), AppSource::User);
        push_unique(
            h.join(".local/share/flatpak/exports/share/applications"),
            AppSource::User,
        );
    }

    dirs
}

pub fn discover_apps_in_dirs(dirs: &[(PathBuf, AppSource)]) -> Vec<AppEntry> {
    let mut by_id: HashMap<String, AppEntry> = HashMap::new();
    for (dir, source) in dirs {
        let Ok(entries) = fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|s| s.to_str()) == Some("desktop") {
                if let Some(app) = parse_desktop_file(&path, *source) {
                    by_id.insert(app.id.0.clone(), app);
                }
            }
        }
    }
    let mut apps: Vec<AppEntry> = by_id.into_values().collect();
    apps.sort_by_key(|a| a.name.to_lowercase());
    apps
}

pub fn parse_desktop_file(path: &Path, source: AppSource) -> Option<AppEntry> {
    let content = fs::read_to_string(path).ok()?;
    let mut in_desktop_entry = false;
    let mut name: Option<String> = None;
    let mut localized_name: Option<String> = None;
    let mut generic_name: Option<String> = None;
    let mut exec: Option<String> = None;
    let mut categories: Vec<String> = Vec::new();
    let mut keywords: Vec<String> = Vec::new();
    let mut no_display = false;
    let mut hidden = false;
    let mut terminal = false;

    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            in_desktop_entry = line == "[Desktop Entry]";
            continue;
        }
        if !in_desktop_entry {
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            let key = k.trim();
            let val = v.trim();
            match key {
                "Name" if name.is_none() => name = Some(val.to_string()),
                k if k.starts_with("Name[") && k.ends_with(']') && localized_name.is_none() => {
                    localized_name = Some(val.to_string());
                }
                "GenericName" if generic_name.is_none() => generic_name = Some(val.to_string()),
                "Exec" if exec.is_none() => exec = Some(val.to_string()),
                "Categories" => {
                    categories = val
                        .split(';')
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(String::from)
                        .collect();
                }
                "Keywords" => {
                    keywords = val
                        .split(';')
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(String::from)
                        .collect();
                }
                "NoDisplay" => no_display = val.eq_ignore_ascii_case("true"),
                "Hidden" => hidden = val.eq_ignore_ascii_case("true"),
                "Terminal" => terminal = val.eq_ignore_ascii_case("true"),
                _ => {}
            }
        }
    }

    if no_display || hidden {
        return None;
    }

    let name = name.or(localized_name)?;
    let raw_exec = exec?;
    if raw_exec.trim().is_empty() {
        return None;
    }

    let id = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(&name)
        .to_string();

    Some(AppEntry {
        id: AppId(id),
        name,
        exec: raw_exec,
        categories,
        source,
        generic_name,
        keywords,
        terminal,
    })
}

/// Splits an XDG `Exec` string into argv tokens respecting quotes, without invoking a shell.
pub fn split_exec_argv(exec: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut current = String::new();
    let mut in_quotes: Option<char> = None;
    let mut chars = exec.chars().peekable();

    while let Some(ch) = chars.next() {
        match (in_quotes, ch) {
            (Some(q), c) if c == q => in_quotes = None,
            (Some('"'), '\\') => {
                if let Some(next_ch) = chars.next() {
                    current.push(next_ch);
                }
            }
            (Some(_), c) => current.push(c),
            (None, '"' | '\'') => in_quotes = Some(ch),
            (None, '\\') => {
                if let Some(next_ch) = chars.next() {
                    current.push(next_ch);
                }
            }
            (None, c) if c.is_whitespace() => {
                if !current.is_empty() {
                    parts.push(std::mem::take(&mut current));
                }
            }
            (None, c) => current.push(c),
        }
    }
    if !current.is_empty() {
        parts.push(current);
    }
    parts
}

/// Expands XDG Desktop Entry `Exec` field codes (`%f`, `%F`, `%u`, `%U`, `%i`, `%c`, `%k`, `%%`).
pub fn expand_exec_argv(raw_exec: &str, app_name: &str, extra_args: &[String]) -> Vec<String> {
    let tokens = split_exec_argv(raw_exec);
    let mut out = Vec::new();
    let mut consumed_extra = false;

    for tok in tokens {
        match tok.as_str() {
            "%f" | "%u" => {
                if let Some(first) = extra_args.first() {
                    out.push(first.clone());
                    consumed_extra = true;
                }
            }
            "%F" | "%U" => {
                for a in extra_args {
                    out.push(a.clone());
                }
                consumed_extra = true;
            }
            "%c" => out.push(app_name.to_string()),
            "%i" | "%k" | "%d" | "%D" | "%n" | "%N" | "%v" | "%m" => {}
            other => {
                let unescaped = other.replace("%%", "%");
                if unescaped.contains("%f") || unescaped.contains("%u") {
                    if let Some(first) = extra_args.first() {
                        out.push(unescaped.replace("%f", first).replace("%u", first));
                        consumed_extra = true;
                    }
                } else {
                    out.push(unescaped);
                }
            }
        }
    }

    if !consumed_extra {
        for a in extra_args {
            out.push(a.clone());
        }
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn parses_desktop_entries_filters_hidden_and_expands_field_codes() {
        let dir =
            std::env::temp_dir().join(format!("aanya-desktop-entries-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).ok();

        fs::write(
            dir.join("visible-editor.desktop"),
            "[Desktop Entry]\nName=Fixture Editor\nName[fr]=Editeur\nGenericName=Text Editor\nKeywords=text;code;edit;\nExec=/usr/bin/fx-edit --new %F\nCategories=Utility;TextEditor;\nTerminal=false\n",
        )
        .ok();
        fs::write(
            dir.join("term-tool.desktop"),
            "[Desktop Entry]\nName=Htop Monitor\nExec=htop %u\nTerminal=true\nCategories=System;\n",
        )
        .ok();
        fs::write(
            dir.join("hidden-app.desktop"),
            "[Desktop Entry]\nName=Hidden App\nExec=true\nNoDisplay=true\n",
        )
        .ok();
        fs::write(
            dir.join("localized-only.desktop"),
            "[Desktop Entry]\nName[en_US]=Localized Only\nExec=echo %U\n",
        )
        .ok();

        let apps = discover_apps_in_dirs(&[(dir.clone(), AppSource::User)]);
        assert_eq!(apps.len(), 3);
        assert!(apps.iter().all(|a| a.id.0 != "hidden-app"));

        let ed = apps.iter().find(|a| a.id.0 == "visible-editor").unwrap();
        assert_eq!(ed.generic_name.as_deref(), Some("Text Editor"));
        assert!(!ed.terminal);
        let argv = expand_exec_argv(&ed.exec, &ed.name, &["notes.md".to_string()]);
        assert_eq!(argv, vec!["/usr/bin/fx-edit", "--new", "notes.md"]);

        let term = apps.iter().find(|a| a.id.0 == "term-tool").unwrap();
        assert!(term.terminal);

        let loc = apps.iter().find(|a| a.id.0 == "localized-only").unwrap();
        assert_eq!(loc.name, "Localized Only");

        let _ = fs::remove_dir_all(&dir);
    }
}
