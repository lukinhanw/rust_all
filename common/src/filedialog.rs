//! Shared protocol and filter/extension helpers between the COM file-dialog proxy (`rust-filedialog.dll`)
//! and `rust-explorer --pick`.

use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PickKind {
    OpenFile,
    OpenFolder,
    SaveFile,
}

impl PickKind {
    pub fn as_str(self) -> &'static str {
        match self {
            PickKind::OpenFile => "open_file",
            PickKind::OpenFolder => "open_folder",
            PickKind::SaveFile => "save_file",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim() {
            "open_file" => Some(PickKind::OpenFile),
            "open_folder" => Some(PickKind::OpenFolder),
            "save_file" => Some(PickKind::SaveFile),
            _ => None,
        }
    }
}

#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct FilterSpec {
    pub name: String,
    pub spec: String,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct PickRequest {
    pub kind: PickKind,
    pub multi: bool,
    pub file_must_exist: bool,
    pub path_must_exist: bool,
    pub overwrite_prompt: bool,
    pub show_hidden: bool,
    pub owner_hwnd: isize,
    pub title: String,
    pub ok_label: String,
    pub cancel_label: String,
    pub file_name_label: String,
    pub initial_dir: String,
    pub initial_name: String,
    pub default_ext: String,
    pub filter_index: u32,
    pub filters: Vec<FilterSpec>,
}

impl Default for PickRequest {
    fn default() -> Self {
        Self {
            kind: PickKind::OpenFile,
            multi: false,
            file_must_exist: true,
            path_must_exist: true,
            overwrite_prompt: false,
            show_hidden: false,
            owner_hwnd: 0,
            title: String::new(),
            ok_label: String::new(),
            cancel_label: String::new(),
            file_name_label: String::new(),
            initial_dir: String::new(),
            initial_name: String::new(),
            default_ext: String::new(),
            filter_index: 1,
            filters: Vec::new(),
        }
    }
}

#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct PickResponse {
    pub accepted: bool,
    pub filter_index: u32,
    pub paths: Vec<String>,
}

fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '\r' => out.push_str("\\r"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\0' => out.push_str("\\0"),
            _ => out.push(ch),
        }
    }
    out
}

fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next() {
                Some('\\') => out.push('\\'),
                Some('r') => out.push('\r'),
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some('0') => out.push('\0'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(ch);
        }
    }
    out
}

fn bstr(v: bool) -> &'static str {
    if v { "1" } else { "0" }
}

fn parse_bool(s: &str) -> bool {
    s.trim() == "1"
}

impl PickRequest {
    pub fn encode(&self) -> String {
        let mut out = String::new();
        out.push_str(&format!("kind={}\n", self.kind.as_str()));
        out.push_str(&format!("multi={}\n", bstr(self.multi)));
        out.push_str(&format!("file_must_exist={}\n", bstr(self.file_must_exist)));
        out.push_str(&format!("path_must_exist={}\n", bstr(self.path_must_exist)));
        out.push_str(&format!("overwrite_prompt={}\n", bstr(self.overwrite_prompt)));
        out.push_str(&format!("show_hidden={}\n", bstr(self.show_hidden)));
        out.push_str(&format!("owner_hwnd={}\n", self.owner_hwnd));
        out.push_str(&format!("title={}\n", escape(&self.title)));
        out.push_str(&format!("ok_label={}\n", escape(&self.ok_label)));
        out.push_str(&format!("cancel_label={}\n", escape(&self.cancel_label)));
        out.push_str(&format!("file_name_label={}\n", escape(&self.file_name_label)));
        out.push_str(&format!("initial_dir={}\n", escape(&self.initial_dir)));
        out.push_str(&format!("initial_name={}\n", escape(&self.initial_name)));
        out.push_str(&format!("default_ext={}\n", escape(&self.default_ext)));
        out.push_str(&format!("filter_index={}\n", self.filter_index));
        for f in &self.filters {
            out.push_str(&format!("filter={}\t{}\n", escape(&f.name), escape(&f.spec)));
        }
        out
    }

    pub fn decode(s: &str) -> Option<Self> {
        let mut req = Self::default();
        let mut saw_kind = false;
        for line in s.lines() {
            if line.is_empty() {
                continue;
            }
            let (k, v) = line.split_once('=')?;
            match k {
                "kind" => {
                    req.kind = PickKind::parse(v)?;
                    saw_kind = true;
                }
                "multi" => req.multi = parse_bool(v),
                "file_must_exist" => req.file_must_exist = parse_bool(v),
                "path_must_exist" => req.path_must_exist = parse_bool(v),
                "overwrite_prompt" => req.overwrite_prompt = parse_bool(v),
                "show_hidden" => req.show_hidden = parse_bool(v),
                "owner_hwnd" => req.owner_hwnd = v.trim().parse().unwrap_or(0),
                "title" => req.title = unescape(v),
                "ok_label" => req.ok_label = unescape(v),
                "cancel_label" => req.cancel_label = unescape(v),
                "file_name_label" => req.file_name_label = unescape(v),
                "initial_dir" => req.initial_dir = unescape(v),
                "initial_name" => req.initial_name = unescape(v),
                "default_ext" => req.default_ext = unescape(v),
                "filter_index" => req.filter_index = v.trim().parse().unwrap_or(1).max(1),
                "filter" => {
                    let (name, spec) = v.split_once('\t').unwrap_or((v, "*.*"));
                    req.filters.push(FilterSpec {
                        name: unescape(name),
                        spec: unescape(spec),
                    });
                }
                _ => {}
            }
        }
        saw_kind.then_some(req)
    }
}

impl PickResponse {
    pub fn encode(&self) -> String {
        let mut out = String::new();
        out.push_str(&format!("accepted={}\n", bstr(self.accepted)));
        out.push_str(&format!("filter_index={}\n", self.filter_index));
        for p in &self.paths {
            out.push_str(&format!("path={}\n", escape(p)));
        }
        out
    }

    pub fn decode(s: &str) -> Option<Self> {
        let mut resp = Self::default();
        let mut saw_accepted = false;
        for line in s.lines() {
            if line.is_empty() {
                continue;
            }
            let (k, v) = line.split_once('=')?;
            match k {
                "accepted" => {
                    resp.accepted = parse_bool(v);
                    saw_accepted = true;
                }
                "filter_index" => resp.filter_index = v.trim().parse().unwrap_or(1).max(1),
                "path" => resp.paths.push(unescape(v)),
                _ => {}
            }
        }
        saw_accepted.then_some(resp)
    }
}

/// Instant rollback / opt-out check for the custom file dialog COM proxy.
pub fn disabled() -> bool {
    if std::env::var("RX_NO_HOOK").is_ok_and(|v| v.trim() == "1")
        || std::env::var("WINRUST_NATIVE_FILEDIALOG").is_ok_and(|v| v.trim() == "1")
    {
        return true;
    }
    let Some(pd) = std::env::var_os("ProgramData") else {
        return false;
    };
    let flag = PathBuf::from(pd).join("WinRust").join("native-filedialog.txt");
    std::fs::read_to_string(flag).is_ok_and(|s| s.trim() == "1")
}

fn glob_match_ci(pattern: &[char], text: &[char]) -> bool {
    let (mut pi, mut ti) = (0usize, 0usize);
    let (mut star_pi, mut star_ti) = (None, 0usize);
    while ti < text.len() {
        if pi < pattern.len() && (pattern[pi] == '?' || pattern[pi].eq_ignore_ascii_case(&text[ti]) || pattern[pi].to_lowercase().eq(text[ti].to_lowercase())) {
            pi += 1;
            ti += 1;
        } else if pi < pattern.len() && pattern[pi] == '*' {
            star_pi = Some(pi);
            star_ti = ti;
            pi += 1;
        } else if let Some(sp) = star_pi {
            pi = sp + 1;
            star_ti += 1;
            ti = star_ti;
        } else {
            return false;
        }
    }
    while pi < pattern.len() && pattern[pi] == '*' {
        pi += 1;
    }
    pi == pattern.len()
}

/// Checks if a file name matches a semicolon-separated Windows filter spec (e.g. `"*.rs;*.toml"` or `"*.*"`).
pub fn matches_filter(name: &str, spec: &str) -> bool {
    let trimmed = spec.trim();
    if trimmed.is_empty() {
        return true;
    }
    let text: Vec<char> = name.chars().collect();
    for part in trimmed.split(';') {
        let p = part.trim();
        if p.is_empty() || p == "*" || p == "*.*" {
            return true;
        }
        let pat: Vec<char> = p.chars().collect();
        if glob_match_ci(&pat, &text) {
            return true;
        }
    }
    false
}

fn has_extension(name: &str) -> bool {
    let leaf = name.rsplit(['\\', '/']).next().unwrap_or(name);
    match leaf.rsplit_once('.') {
        Some((stem, ext)) => !stem.is_empty() && !ext.is_empty(),
        None => false,
    }
}

fn first_concrete_ext(spec: &str) -> Option<&str> {
    for part in spec.split(';') {
        let p = part.trim();
        if p.is_empty() || p == "*" || p == "*.*" {
            continue;
        }
        if let Some((_, ext)) = p.rsplit_once('.') {
            if !ext.is_empty() && !ext.contains('*') && !ext.contains('?') {
                return Some(ext);
            }
        }
    }
    None
}

/// Appends the first concrete extension from `filter_spec`, or `default_ext`, if `name` has no extension.
pub fn apply_default_ext(name: &str, filter_spec: Option<&str>, default_ext: Option<&str>) -> String {
    if name.is_empty() || has_extension(name) {
        return name.to_string();
    }
    if let Some(ext) = filter_spec.and_then(first_concrete_ext) {
        return format!("{name}.{ext}");
    }
    if let Some(ext) = default_ext.map(|e| e.trim().trim_start_matches('.')).filter(|e| !e.is_empty()) {
        return format!("{name}.{ext}");
    }
    name.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pick_request_round_trips_special_chars() {
        let req = PickRequest {
            kind: PickKind::SaveFile,
            multi: true,
            file_must_exist: false,
            path_must_exist: true,
            overwrite_prompt: true,
            show_hidden: true,
            owner_hwnd: 0x123456,
            title: "Salvar \"Projeto\" \\ Café\nLinha2".into(),
            ok_label: "Salvar\tAgora".into(),
            cancel_label: "Cancelar".into(),
            file_name_label: "Nome:".into(),
            initial_dir: r"C:\Users\LK\Documentos\Atalho".into(),
            initial_name: "relatório.txt".into(),
            default_ext: "txt".into(),
            filter_index: 2,
            filters: vec![
                FilterSpec { name: "Textos\t(*.txt)".into(), spec: "*.txt;*.md".into() },
                FilterSpec { name: "Todos".into(), spec: "*.*".into() },
            ],
        };
        let encoded = req.encode();
        let decoded = PickRequest::decode(&encoded).unwrap();
        assert_eq!(decoded, req);
    }

    #[test]
    fn pick_response_round_trips_multiple_paths() {
        let resp = PickResponse {
            accepted: true,
            filter_index: 3,
            paths: vec![r"C:\a\b\c.rs".into(), r"D:\pasta com espaço\d.txt".into()],
        };
        let decoded = PickResponse::decode(&resp.encode()).unwrap();
        assert_eq!(decoded, resp);
    }

    #[test]
    fn filter_matching_handles_globs_and_wildcards() {
        assert!(matches_filter("main.rs", "*.rs;*.toml"));
        assert!(matches_filter("Cargo.TOML", "*.rs;*.toml"));
        assert!(!matches_filter("readme.md", "*.rs;*.toml"));
        assert!(matches_filter("anything", "*.*"));
        assert!(matches_filter("anything", ""));
        assert!(matches_filter("a1.txt", "a?.txt"));
        assert!(!matches_filter("a12.txt", "a?.txt"));
    }

    #[test]
    fn default_ext_applies_only_when_missing() {
        assert_eq!(apply_default_ext("notes", Some("*.txt;*.md"), Some("log")), "notes.txt");
        assert_eq!(apply_default_ext("notes", Some("*.*"), Some(".json")), "notes.json");
        assert_eq!(apply_default_ext("notes.md", Some("*.txt"), Some("log")), "notes.md");
        assert_eq!(apply_default_ext(".gitignore", Some("*.txt"), Some("log")), ".gitignore.txt");
    }
}
