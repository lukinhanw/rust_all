//! AI session usage monitor (Claude Code, Antigravity, GPT/Codex) for the W12 bar.
//! Polls local credentials + official endpoints via WinHTTP (plus Codex JSONL session fallback)
//! on a background thread every 5 minutes, keeping zero extra crate dependencies.

use super::*;
use std::{
    ffi::c_void,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::Command,
    sync::{Condvar, Mutex, Once, OnceLock},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

const CLAUDE_CLIENT_ID: &str = "9d1c250a-e61b-44d9-88ed-5944d1962f5e";
const CODEX_CLIENT_ID: &str = "app_EMoamEEZ73f0CkXaXp7hrann";

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Metric {
    pub pct: Option<f64>,
    pub resets_at: Option<i64>,
    pub weekly_pct: Option<f64>,
    pub window_label: &'static str,
    pub note: String,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Snapshot {
    pub claude: Metric,
    pub antigravity: Metric,
    pub gpt: Metric,
    pub refreshing: bool,
}

static STATE: OnceLock<Mutex<Snapshot>> = OnceLock::new();
static WAKE: OnceLock<(Mutex<u64>, Condvar)> = OnceLock::new();
static STARTED: Once = Once::new();

fn state() -> &'static Mutex<Snapshot> {
    STATE.get_or_init(|| Mutex::new(Snapshot::default()))
}

fn wake_pair() -> &'static (Mutex<u64>, Condvar) {
    WAKE.get_or_init(|| (Mutex::new(0), Condvar::new()))
}

pub(crate) fn start() {
    STARTED.call_once(|| {
        std::thread::spawn(|| {
            let mut last_seq = 0u64;
            loop {
                poll_all();
                let (m, cv) = wake_pair();
                let mut guard = m.lock().unwrap();
                let (g, _) = cv.wait_timeout_while(guard, Duration::from_secs(300), |s| *s == last_seq).unwrap();
                guard = g;
                last_seq = *guard;
            }
        });
    });
}

pub(crate) fn snapshot() -> Snapshot {
    start();
    state().lock().map(|s| s.clone()).unwrap_or_default()
}

pub(crate) fn refresh_now() {
    start();
    if let Ok(mut s) = state().lock() {
        s.refreshing = true;
    }
    let (m, cv) = wake_pair();
    if let Ok(mut seq) = m.lock() {
        *seq += 1;
        cv.notify_all();
    }
    let bar = BAR.load(Relaxed) as HWND;
    if !bar.is_null() {
        unsafe { InvalidateRect(bar, null(), 0) };
    }
}

pub(crate) fn tooltip_for(idx: usize) -> String {
    let snap = snapshot();
    let now = now_unix();
    let (name, m) = match idx {
        0 => ("Claude", &snap.claude),
        1 => ("Antigravity", &snap.antigravity),
        _ => ("GPT (Codex)", &snap.gpt),
    };
    let status = match m.pct {
        Some(p) => {
            let mut s = format!("{name}: {:.0}%", p.clamp(0.0, 100.0));
            if !m.window_label.is_empty() {
                s.push_str(&format!(" ({})", m.window_label));
            }
            if let Some(r) = m.resets_at {
                s.push_str(&format!(" • {} {}", t!("сброс", "reset", pt: "renova em"), fmt_reset(r, now)));
            }
            if let Some(w) = m.weekly_pct {
                s.push_str(&format!(" • 7d: {:.0}%", w.clamp(0.0, 100.0)));
            }
            s
        }
        None => {
            let reason = if m.note.is_empty() { t!("н/д", "n/a", pt: "indisponível") } else { m.note.as_str() };
            format!("{name}: {reason}")
        }
    };
    let hint = if snap.refreshing {
        t!("Обновление...", "Refreshing...", pt: "Atualizando...")
    } else {
        t!("ЛКМ: обновить", "Click to refresh", pt: "Clique para atualizar")
    };
    format!("{status}\n{hint}")
}

fn poll_all() {
    let prev = state().lock().map(|s| s.clone()).unwrap_or_default();
    let claude = merge_metric(prev.claude, poll_claude());
    let antigravity = merge_metric(prev.antigravity, poll_antigravity());
    let gpt = merge_metric(prev.gpt, poll_gpt());
    if let Ok(mut s) = state().lock() {
        s.claude = claude;
        s.antigravity = antigravity;
        s.gpt = gpt;
        s.refreshing = false;
    }
    let bar = BAR.load(Relaxed) as HWND;
    if !bar.is_null() {
        unsafe { InvalidateRect(bar, null(), 0) };
    }
}

fn merge_metric(prev: Metric, next: Result<Metric, String>) -> Metric {
    match next {
        Ok(m) => m,
        Err(note) => {
            if prev.pct.is_some() {
                Metric { note, ..prev }
            } else {
                Metric { note, ..Metric::default() }
            }
        }
    }
}

fn now_unix() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE").map(PathBuf::from)
}

// ---------- Providers ----------

fn read_claude_creds(path: &Path) -> Result<(String, Option<String>, Option<i64>), String> {
    let raw = std::fs::read_to_string(path).map_err(|_| "sem login".to_string())?;
    let json = Json::parse(&raw).ok_or_else(|| "JSON inválido".to_string())?;
    let oauth = json.get("claudeAiOauth").unwrap_or(&json);
    let token = oauth
        .get("accessToken")
        .and_then(Json::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_default();
    let refresh = oauth
        .get("refreshToken")
        .and_then(Json::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let expires_at = oauth.get("expiresAt").and_then(Json::as_f64).map(normalize_epoch_secs);
    Ok((token, refresh, expires_at))
}

fn fetch_claude_usage(token: &str) -> Result<(u16, String), String> {
    let hdrs = format!("Authorization: Bearer {token}\r\nanthropic-beta: oauth-2025-04-20\r\nUser-Agent: WinRust-Topbar/1.0\r\n");
    http_request("GET", "api.anthropic.com", "/api/oauth/usage", &hdrs, None)
}

fn refresh_claude_token(path: &Path) -> Result<String, String> {
    let raw = std::fs::read_to_string(path).map_err(|_| "sem login".to_string())?;
    let mut json = Json::parse(&raw).ok_or_else(|| "JSON inválido".to_string())?;
    let rt = json
        .get("claudeAiOauth")
        .unwrap_or(&json)
        .get("refreshToken")
        .and_then(Json::as_str)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "sem refresh token".to_string())?
        .to_string();

    let payload = Json::Obj(vec![
        ("grant_type".into(), Json::Str("refresh_token".into())),
        ("refresh_token".into(), Json::Str(rt)),
        ("client_id".into(), Json::Str(CLAUDE_CLIENT_ID.into())),
    ])
    .encode();
    let hdrs = "Content-Type: application/json\r\nUser-Agent: WinRust-Topbar/1.0\r\n";

    let mut resp: Option<Json> = None;
    for host in ["platform.claude.com", "console.anthropic.com"] {
        if let Ok((st, body)) = http_request("POST", host, "/v1/oauth/token", hdrs, Some(&payload)) {
            if (200..300).contains(&st) {
                if let Some(parsed) = Json::parse(&body) {
                    if parsed.get("access_token").and_then(Json::as_str).is_some_and(|s| !s.is_empty()) {
                        resp = Some(parsed);
                        break;
                    }
                }
            }
        }
    }
    let resp = resp.ok_or_else(|| "login expirado".to_string())?;
    let new_access = resp.get("access_token").and_then(Json::as_str).unwrap().to_string();
    let new_refresh = resp.get("refresh_token").and_then(Json::as_str).filter(|s| !s.is_empty()).map(str::to_string);
    let expires_in = resp.get("expires_in").and_then(Json::as_f64).unwrap_or(28_800.0).max(60.0) as i64;
    let new_expires_ms = ((now_unix() + expires_in) * 1000) as f64;

    if let Some(oauth) = json.get_mut("claudeAiOauth") {
        oauth.set("accessToken", Json::Str(new_access.clone()));
        if let Some(rt2) = new_refresh {
            oauth.set("refreshToken", Json::Str(rt2));
        }
        oauth.set("expiresAt", Json::Num(new_expires_ms));
    } else {
        json.set("accessToken", Json::Str(new_access.clone()));
        if let Some(rt2) = new_refresh {
            json.set("refreshToken", Json::Str(rt2));
        }
        json.set("expiresAt", Json::Num(new_expires_ms));
    }
    let _ = write_json_atomic(path, &json);
    Ok(new_access)
}

fn poll_claude() -> Result<Metric, String> {
    let path = home_dir().ok_or_else(|| "sem perfil".to_string())?.join(".claude").join(".credentials.json");
    let (mut token, refresh, expires_at) = read_claude_creds(&path)?;
    if token.is_empty() && refresh.is_none() {
        return Err("sem token".into());
    }
    if (token.is_empty() || expires_at.is_some_and(|e| e <= now_unix() + 60)) && refresh.is_some() {
        if let Ok(fresh) = refresh_claude_token(&path) {
            token = fresh;
        }
    }
    if token.is_empty() {
        return Err("sem token".into());
    }

    let (mut status, mut body) = fetch_claude_usage(&token)?;
    if status == 401 || status == 403 {
        if let Ok((disk_tok, _, _)) = read_claude_creds(&path) {
            if !disk_tok.is_empty() && disk_tok != token {
                token = disk_tok;
                (status, body) = fetch_claude_usage(&token)?;
            }
        }
        if status == 401 || status == 403 {
            if let Ok(fresh) = refresh_claude_token(&path) {
                (status, body) = fetch_claude_usage(&fresh)?;
            }
        }
    }
    if status == 401 || status == 403 {
        return Err("login expirado".into());
    }
    if status == 429 {
        return Err("HTTP 429".into());
    }
    if !(200..300).contains(&status) {
        return Err(format!("HTTP {status}"));
    }
    parse_claude_usage(&body).ok_or_else(|| "resposta inválida".into())
}

fn poll_antigravity_http(token: &str) -> Result<Metric, String> {
    let hdrs = format!("Authorization: Bearer {token}\r\nContent-Type: application/json\r\nUser-Agent: antigravity/cli/1.4.0\r\n");
    let mut last_err = "sem resposta".to_string();
    for host in ["daily-cloudcode-pa.googleapis.com", "cloudcode-pa.googleapis.com"] {
        let Ok((st, load_body)) = http_request("POST", host, "/v1internal:loadCodeAssist", &hdrs, Some(r#"{"metadata":{"ideType":"ANTIGRAVITY"}}"#)) else {
            last_err = "erro de rede".into();
            continue;
        };
        if st == 401 || st == 403 {
            return Err("login necessário".into());
        }
        if !(200..300).contains(&st) {
            last_err = format!("HTTP {st}");
            continue;
        }
        let project = Json::parse(&load_body)
            .and_then(|j| j.get("cloudaicompanionProject").and_then(Json::as_str).map(str::to_string))
            .filter(|s| !s.is_empty());

        if let Some(proj) = project.as_deref() {
            let body = format!(r#"{{"project":"{}"}}"#, proj.replace('"', ""));
            if let Ok((st2, sum_body)) = http_request("POST", host, "/v1internal:retrieveUserQuotaSummary", &hdrs, Some(&body)) {
                if st2 == 401 || st2 == 403 {
                    return Err("login necessário".into());
                }
                if (200..300).contains(&st2) {
                    if let Some(m) = parse_antigravity_summary(&sum_body) {
                        return Ok(m);
                    }
                }
            }
        }

        let model_body = match project {
            Some(p) => format!(r#"{{"project":"{}"}}"#, p.replace('"', "")),
            None => "{}".into(),
        };
        if let Ok((st3, mod_body)) = http_request("POST", host, "/v1internal:fetchAvailableModels", &hdrs, Some(&model_body)) {
            if st3 == 401 || st3 == 403 {
                return Err("login necessário".into());
            }
            if (200..300).contains(&st3) {
                if let Some(m) = parse_antigravity_models(&mod_body) {
                    return Ok(m);
                }
            }
            last_err = format!("HTTP {st3}");
        }
    }
    Err(last_err)
}

fn agy_exe_path() -> PathBuf {
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        let candidate = PathBuf::from(local).join("agy").join("bin").join("agy.exe");
        if candidate.is_file() {
            return candidate;
        }
    }
    // the Antigravity CLI installer also puts it in ~\.gemini\bin, which is not always on PATH
    if let Some(home) = home_dir() {
        let candidate = home.join(".gemini").join("bin").join("agy.exe");
        if candidate.is_file() {
            return candidate;
        }
    }
    PathBuf::from("agy.exe")
}

fn poll_antigravity_cli() -> Option<Metric> {
    let out = Command::new(agy_exe_path())
        .args(["usage", "--json"])
        .creation_flags(NO_WINDOW)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let stdout = String::from_utf8_lossy(&out.stdout);
    parse_agy_cli_usage(&stdout)
}

fn poll_antigravity() -> Result<Metric, String> {
    let mut http_err: Option<String> = None;
    if let Some(raw) = read_generic_cred("gemini:antigravity") {
        if let Some(json) = Json::parse(&raw) {
            let tok_obj = json.get("token");
            let token = tok_obj
                .and_then(|t| t.get("access_token"))
                .and_then(Json::as_str)
                .or_else(|| json.get("access_token").and_then(Json::as_str))
                .filter(|s| !s.is_empty());
            let expiry = tok_obj
                .and_then(|t| t.get("expiry"))
                .and_then(Json::as_str)
                .and_then(parse_iso8601);
            if let Some(tok) = token {
                if expiry.is_none_or(|e| e > now_unix() + 60) {
                    match poll_antigravity_http(tok) {
                        Ok(m) => return Ok(m),
                        Err(e) => http_err = Some(e),
                    }
                } else {
                    http_err = Some("login necessário".into());
                }
            }
        }
    }
    if let Some(m) = poll_antigravity_cli() {
        return Ok(m);
    }
    Err(http_err.unwrap_or_else(|| "sem login".to_string()))
}

fn fetch_codex_usage(tok: &str, acct: &str) -> Result<(u16, String), String> {
    let mut hdrs = format!("Authorization: Bearer {tok}\r\nUser-Agent: codex-cli\r\n");
    if !acct.is_empty() {
        hdrs.push_str(&format!("ChatGPT-Account-Id: {acct}\r\n"));
    }
    http_request("GET", "chatgpt.com", "/backend-api/wham/usage", &hdrs, None)
}

fn read_codex_auth(path: &Path) -> Option<(String, String, String)> {
    let raw = std::fs::read_to_string(path).ok()?;
    let json = Json::parse(&raw)?;
    let tokens = json.get("tokens")?;
    let tok = tokens.get("access_token").and_then(Json::as_str).unwrap_or("").to_string();
    let acct = tokens.get("account_id").and_then(Json::as_str).unwrap_or("").to_string();
    let rt = tokens.get("refresh_token").and_then(Json::as_str).unwrap_or("").to_string();
    Some((tok, acct, rt))
}

fn refresh_codex_token(path: &Path) -> Result<(String, String), String> {
    let raw = std::fs::read_to_string(path).map_err(|_| "sem auth".to_string())?;
    let mut json = Json::parse(&raw).ok_or_else(|| "JSON inválido".to_string())?;
    let rt = json
        .get("tokens")
        .and_then(|t| t.get("refresh_token"))
        .and_then(Json::as_str)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "sem refresh token".to_string())?
        .to_string();
    let acct = json
        .get("tokens")
        .and_then(|t| t.get("account_id"))
        .and_then(Json::as_str)
        .unwrap_or("")
        .to_string();

    let payload = Json::Obj(vec![
        ("client_id".into(), Json::Str(CODEX_CLIENT_ID.into())),
        ("grant_type".into(), Json::Str("refresh_token".into())),
        ("refresh_token".into(), Json::Str(rt)),
        ("scope".into(), Json::Str("openid profile email".into())),
    ])
    .encode();
    let hdrs = "Content-Type: application/json\r\nUser-Agent: codex-cli\r\n";
    let (st, body) = http_request("POST", "auth.openai.com", "/oauth/token", hdrs, Some(&payload))?;
    if !(200..300).contains(&st) {
        return Err(format!("HTTP {st}"));
    }
    let resp = Json::parse(&body).ok_or_else(|| "resposta inválida".to_string())?;
    let new_access = resp
        .get("access_token")
        .and_then(Json::as_str)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "sem access_token".to_string())?
        .to_string();
    let new_refresh = resp.get("refresh_token").and_then(Json::as_str).filter(|s| !s.is_empty()).map(str::to_string);
    let new_id = resp.get("id_token").and_then(Json::as_str).filter(|s| !s.is_empty()).map(str::to_string);

    if let Some(tokens) = json.get_mut("tokens") {
        tokens.set("access_token", Json::Str(new_access.clone()));
        if let Some(rt2) = new_refresh {
            tokens.set("refresh_token", Json::Str(rt2));
        }
        if let Some(id2) = new_id {
            tokens.set("id_token", Json::Str(id2));
        }
    }
    json.set("last_refresh", Json::Str(fmt_iso8601_utc(now_unix())));
    let _ = write_json_atomic(path, &json);
    Ok((new_access, acct))
}

fn poll_gpt() -> Result<Metric, String> {
    if let Some(home) = home_dir() {
        let auth_path = home.join(".codex").join("auth.json");
        if let Some((mut tok, mut acct, rt)) = read_codex_auth(&auth_path) {
            let mut resp = if !tok.is_empty() {
                fetch_codex_usage(&tok, &acct).ok()
            } else {
                None
            };
            let needs_refresh = match &resp {
                Some((st, _)) if (200..300).contains(st) => false,
                Some((401 | 403, _)) => true,
                None if tok.is_empty() && !rt.is_empty() => true,
                _ => false,
            };
            if needs_refresh {
                if let Some((disk_tok, disk_acct, _)) = read_codex_auth(&auth_path) {
                    if !disk_tok.is_empty() && disk_tok != tok {
                        tok = disk_tok;
                        acct = disk_acct;
                        resp = fetch_codex_usage(&tok, &acct).ok();
                    }
                }
                if !resp.as_ref().is_some_and(|(st, _)| (200..300).contains(st)) {
                    if let Ok((fresh_tok, fresh_acct)) = refresh_codex_token(&auth_path) {
                        resp = fetch_codex_usage(&fresh_tok, &fresh_acct).ok();
                    }
                }
            }
            if let Some((st, body)) = resp {
                if (200..300).contains(&st) {
                    if let Some(m) = parse_codex_usage(&body) {
                        return Ok(m);
                    }
                }
            }
        }
        if let Some(m) = poll_codex_sessions(&home.join(".codex").join("sessions")) {
            return Ok(m);
        }
    }
    Err("sem sessão".into())
}

fn poll_codex_sessions(root: &Path) -> Option<Metric> {
    let mut files: Vec<(SystemTime, PathBuf)> = Vec::new();
    collect_jsonl(root, 0, &mut files);
    files.sort_by(|a, b| b.0.cmp(&a.0));
    for (_, path) in files.into_iter().take(3) {
        let Ok(raw) = std::fs::read_to_string(&path) else { continue };
        for line in raw.lines().rev() {
            if line.contains("\"rate_limits\"") {
                if let Some(m) = parse_codex_jsonl_line(line) {
                    return Some(m);
                }
            }
        }
    }
    None
}

fn collect_jsonl(dir: &Path, depth: u8, out: &mut Vec<(SystemTime, PathBuf)>) {
    if depth > 4 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let p = e.path();
        let Ok(ft) = e.file_type() else { continue };
        if ft.is_dir() {
            collect_jsonl(&p, depth + 1, out);
        } else if ft.is_file() && p.extension().is_some_and(|x| x.eq_ignore_ascii_case("jsonl")) {
            if let Ok(md) = e.metadata() {
                if let Ok(mt) = md.modified() {
                    out.push((mt, p));
                }
            }
        }
    }
}

// ---------- Parsers ----------

pub(crate) fn parse_claude_usage(body: &str) -> Option<Metric> {
    let j = Json::parse(body)?;
    let mut pct = j.get("five_hour").and_then(|b| b.get("utilization")).and_then(Json::as_f64);
    let mut resets_at = j.get("five_hour").and_then(|b| b.get("resets_at")).and_then(Json::as_str).and_then(parse_iso8601);
    let mut weekly_pct = j.get("seven_day").and_then(|b| b.get("utilization")).and_then(Json::as_f64);

    if let Some(limits) = j.get("limits").and_then(Json::as_arr) {
        for item in limits {
            let kind = item.get("kind").and_then(Json::as_str).unwrap_or("");
            let p = item.get("percent").and_then(Json::as_f64).or_else(|| item.get("utilization").and_then(Json::as_f64));
            let r = item.get("resets_at").and_then(Json::as_str).and_then(parse_iso8601);
            if kind == "session" && pct.is_none() {
                pct = p;
                if resets_at.is_none() {
                    resets_at = r;
                }
            } else if (kind == "weekly_all" || kind == "weekly") && weekly_pct.is_none() {
                weekly_pct = p;
            }
        }
    }
    let pct = pct.filter(|v| v.is_finite())?.clamp(0.0, 100.0);
    Some(Metric {
        pct: Some(pct),
        resets_at,
        weekly_pct: weekly_pct.filter(|v| v.is_finite()).map(|v| v.clamp(0.0, 100.0)),
        window_label: "5h",
        note: String::new(),
    })
}

pub(crate) fn parse_codex_usage(body: &str) -> Option<Metric> {
    let j = Json::parse(body)?;
    let rl = j.get("rate_limit")?;
    let prim = rl.get("primary_window");
    let sec = rl.get("secondary_window");
    let w = prim.filter(|x| x.get("used_percent").is_some()).or(sec)?;
    let pct = w.get("used_percent").and_then(Json::as_f64)?.clamp(0.0, 100.0);
    let resets_at = w.get("reset_at").and_then(Json::as_f64).map(|x| x as i64);
    let secs = w.get("limit_window_seconds").and_then(Json::as_f64).map(|x| x as i64).unwrap_or(18_000);
    let weekly_pct = sec.and_then(|s| s.get("used_percent")).and_then(Json::as_f64).map(|v| v.clamp(0.0, 100.0));
    let label = if secs >= 86_400 { "7d" } else { "5h" };
    Some(Metric {
        pct: Some(pct),
        resets_at,
        weekly_pct: if label == "7d" { None } else { weekly_pct },
        window_label: label,
        note: String::new(),
    })
}

pub(crate) fn parse_codex_jsonl_line(line: &str) -> Option<Metric> {
    let j = Json::parse(line)?;
    let rl = j.get("payload")?.get("rate_limits")?;
    let prim = rl.get("primary");
    let sec = rl.get("secondary");
    let w = prim.filter(|x| x.get("used_percent").is_some()).or(sec)?;
    let pct = w.get("used_percent").and_then(Json::as_f64)?.clamp(0.0, 100.0);
    let resets_at = w.get("resets_at").and_then(Json::as_f64).map(|x| x as i64);
    let mins = w.get("window_minutes").and_then(Json::as_f64).map(|x| x as i64).unwrap_or(300);
    let weekly_pct = sec.and_then(|s| s.get("used_percent")).and_then(Json::as_f64).map(|v| v.clamp(0.0, 100.0));
    let label = if mins >= 1_440 { "7d" } else { "5h" };
    Some(Metric {
        pct: Some(pct),
        resets_at,
        weekly_pct: if label == "7d" { None } else { weekly_pct },
        window_label: label,
        note: String::new(),
    })
}

pub(crate) fn parse_antigravity_summary(body: &str) -> Option<Metric> {
    let j = Json::parse(body)?;
    let groups = j.get("groups")?.as_arr()?;
    let group = groups
        .iter()
        .find(|g| g.get("displayName").and_then(Json::as_str).is_some_and(|n| n.to_ascii_lowercase().contains("gemini")))
        .or_else(|| groups.first())?;
    let buckets = group.get("buckets")?.as_arr()?;
    let mut sess: Option<(f64, Option<i64>)> = None;
    let mut week: Option<(f64, Option<i64>)> = None;
    for b in buckets {
        let Some(rem) = b.get("remainingFraction").and_then(Json::as_f64) else { continue };
        let used = (1.0 - rem.clamp(0.0, 1.0)) * 100.0;
        let reset = b.get("resetTime").and_then(Json::as_str).and_then(parse_iso8601);
        let win = b.get("window").and_then(Json::as_str).unwrap_or("");
        if win == "5h" || b.get("bucketId").and_then(Json::as_str).is_some_and(|id| id.contains("5h")) {
            sess = Some((used, reset));
        } else if win == "weekly" || b.get("bucketId").and_then(Json::as_str).is_some_and(|id| id.contains("weekly")) {
            week = Some((used, reset));
        } else if sess.is_none() {
            sess = Some((used, reset));
        }
    }
    let (pct, resets_at) = sess.or(week)?;
    Some(Metric {
        pct: Some(pct),
        resets_at,
        weekly_pct: week.map(|w| w.0),
        window_label: if sess.is_some() { "5h" } else { "7d" },
        note: String::new(),
    })
}

pub(crate) fn parse_antigravity_models(body: &str) -> Option<Metric> {
    let j = Json::parse(body)?;
    let models = j.get("models")?.as_obj()?;
    let mut best: Option<(f64, Option<i64>)> = None;
    for (name, info) in models {
        if !name.to_ascii_lowercase().starts_with("gemini") {
            continue;
        }
        let Some(qi) = info.get("quotaInfo") else { continue };
        let Some(rem) = qi.get("remainingFraction").and_then(Json::as_f64) else { continue };
        let used = (1.0 - rem.clamp(0.0, 1.0)) * 100.0;
        let reset = qi.get("resetTime").and_then(Json::as_str).and_then(parse_iso8601);
        if best.is_none_or(|b| used > b.0) {
            best = Some((used, reset));
        }
    }
    let (pct, resets_at) = best?;
    Some(Metric { pct: Some(pct), resets_at, weekly_pct: None, window_label: "5h", note: String::new() })
}

pub(crate) fn parse_agy_cli_usage(body: &str) -> Option<Metric> {
    let j = Json::parse(body)?;
    let groups = j
        .get("command")
        .and_then(|c| c.get("data"))
        .and_then(|d| d.get("groups"))
        .or_else(|| j.get("groups"))?
        .as_arr()?;
    let group = groups
        .iter()
        .find(|g| {
            g.get("name")
                .or_else(|| g.get("displayName"))
                .and_then(Json::as_str)
                .is_some_and(|n| n.to_ascii_lowercase().contains("gemini"))
        })
        .or_else(|| groups.first())?;
    let buckets = group.get("buckets")?.as_arr()?;
    let mut sess: Option<(f64, Option<i64>)> = None;
    let mut week: Option<(f64, Option<i64>)> = None;
    for b in buckets {
        let Some(rem) = b.get("remaining_fraction").or_else(|| b.get("remainingFraction")).and_then(Json::as_f64) else {
            continue;
        };
        let used = (1.0 - rem.clamp(0.0, 1.0)) * 100.0;
        let reset = b.get("reset_time").or_else(|| b.get("resetTime")).and_then(Json::as_str).and_then(parse_iso8601);
        let win = b.get("window").and_then(Json::as_str).unwrap_or("");
        let id = b.get("id").or_else(|| b.get("bucketId")).and_then(Json::as_str).unwrap_or("");
        if win == "5h" || id.contains("5h") {
            sess = Some((used, reset));
        } else if win == "weekly" || id.contains("weekly") {
            week = Some((used, reset));
        } else if sess.is_none() {
            sess = Some((used, reset));
        }
    }
    let (pct, resets_at) = sess.or(week)?;
    Some(Metric {
        pct: Some(pct),
        resets_at,
        weekly_pct: week.map(|w| w.0),
        window_label: if sess.is_some() { "5h" } else { "7d" },
        note: String::new(),
    })
}

// ---------- Time helpers ----------

fn normalize_epoch_secs(v: f64) -> i64 {
    if v > 10_000_000_000.0 { (v / 1000.0) as i64 } else { v as i64 }
}

fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    (y + i64::from(m <= 2), m, d)
}

pub(crate) fn fmt_iso8601_utc(secs: i64) -> String {
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let (y, m, d) = civil_from_days(days);
    let hh = rem / 3600;
    let mm = (rem % 3600) / 60;
    let ss = rem % 60;
    format!("{y:04}-{m:02}-{d:02}T{hh:02}:{mm:02}:{ss:02}Z")
}

pub(crate) fn parse_iso8601(s: &str) -> Option<i64> {
    let s = s.trim();
    if s.len() < 19 || !s.is_ascii() {
        return None;
    }
    let b = s.as_bytes();
    if b[4] != b'-' || b[7] != b'-' || (b[10] != b'T' && b[10] != b't') || b[13] != b':' || b[16] != b':' {
        return None;
    }
    let y: i64 = s[0..4].parse().ok()?;
    let m: i64 = s[5..7].parse().ok()?;
    let d: i64 = s[8..10].parse().ok()?;
    let hh: i64 = s[11..13].parse().ok()?;
    let mm: i64 = s[14..16].parse().ok()?;
    let ss: i64 = s[17..19].parse().ok()?;
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) || hh > 23 || mm > 59 || ss > 59 {
        return None;
    }
    let mut days = days_from_civil(y, m, d) * 86_400 + hh * 3600 + mm * 60 + ss;
    let rest = &s[19..];
    let tz_start = rest.find(['Z', 'z', '+', '-'])?;
    let tz = &rest[tz_start..];
    if !tz.starts_with(['Z', 'z']) && tz.len() >= 6 && tz.as_bytes()[3] == b':' {
        let sign = if tz.starts_with('+') { 1i64 } else { -1i64 };
        let th: i64 = tz[1..3].parse().ok()?;
        let tm: i64 = tz[4..6].parse().ok()?;
        days -= sign * (th * 3600 + tm * 60);
    }
    Some(days)
}

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = y - i64::from(m <= 2);
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

pub(crate) fn fmt_reset(resets_at: i64, now: i64) -> String {
    let diff = (resets_at - now).max(0);
    if diff < 60 {
        return "<1m".into();
    }
    let mins = diff / 60;
    let hours = mins / 60;
    let days = hours / 24;
    if days > 0 {
        format!("{days}d {}h", hours % 24)
    } else if hours > 0 {
        format!("{hours}h {}m", mins % 60)
    } else {
        format!("{mins}m")
    }
}

// ---------- Windows Credential Manager + WinHTTP ----------

fn read_generic_cred(target: &str) -> Option<String> {
    use windows_sys::Win32::Security::Credentials::{CRED_TYPE_GENERIC, CREDENTIALW, CredFree, CredReadW};
    unsafe {
        let mut cred: *mut CREDENTIALW = null_mut();
        if CredReadW(wide(target).as_ptr(), CRED_TYPE_GENERIC, 0, &mut cred) == 0 || cred.is_null() {
            return None;
        }
        let c = &*cred;
        let out = if c.CredentialBlobSize > 0 && !c.CredentialBlob.is_null() {
            let bytes = std::slice::from_raw_parts(c.CredentialBlob, c.CredentialBlobSize as usize);
            if bytes.len() >= 2 && bytes.len() % 2 == 0 && bytes.iter().skip(1).step_by(2).all(|&b| b == 0) {
                let u16s: Vec<u16> = bytes.chunks_exact(2).map(|p| u16::from_le_bytes([p[0], p[1]])).collect();
                String::from_utf16(&u16s).ok()
            } else {
                String::from_utf8(bytes.to_vec()).ok()
            }
        } else {
            None
        };
        CredFree(cred as *mut c_void);
        out
    }
}

fn http_request(method: &str, host: &str, path: &str, headers: &str, body: Option<&str>) -> Result<(u16, String), String> {
    use windows_sys::Win32::Networking::WinHttp::*;
    unsafe {
        let sess = WinHttpOpen(
            wide("WinRust-Topbar/1.0").as_ptr(),
            WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
            null(),
            null(),
            0,
        );
        if sess.is_null() {
            return Err("WinHttpOpen falhou".into());
        }
        WinHttpSetTimeouts(sess, 5000, 5000, 5000, 8000);
        let conn = WinHttpConnect(sess, wide(host).as_ptr(), INTERNET_DEFAULT_HTTPS_PORT, 0);
        if conn.is_null() {
            WinHttpCloseHandle(sess);
            return Err("WinHttpConnect falhou".into());
        }
        let req = WinHttpOpenRequest(
            conn,
            wide(method).as_ptr(),
            wide(path).as_ptr(),
            null(),
            null(),
            null(),
            WINHTTP_FLAG_SECURE,
        );
        if req.is_null() {
            WinHttpCloseHandle(conn);
            WinHttpCloseHandle(sess);
            return Err("WinHttpOpenRequest falhou".into());
        }
        let hw = wide(headers);
        WinHttpAddRequestHeaders(req, hw.as_ptr(), u32::MAX, WINHTTP_ADDREQ_FLAG_ADD | WINHTTP_ADDREQ_FLAG_REPLACE);
        let (bptr, blen) = match body {
            Some(b) => (b.as_ptr() as *const c_void, b.len() as u32),
            None => (null(), 0),
        };
        let ok = WinHttpSendRequest(req, null(), 0, bptr as *mut c_void, blen, blen, 0) != 0 && WinHttpReceiveResponse(req, null_mut()) != 0;
        if !ok {
            WinHttpCloseHandle(req);
            WinHttpCloseHandle(conn);
            WinHttpCloseHandle(sess);
            return Err("erro de rede".into());
        }
        let mut status: u32 = 0;
        let mut slen = std::mem::size_of::<u32>() as u32;
        WinHttpQueryHeaders(req, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, null(), &mut status as *mut u32 as *mut c_void, &mut slen, null_mut());
        let mut out = Vec::new();
        loop {
            let mut avail: u32 = 0;
            if WinHttpQueryDataAvailable(req, &mut avail) == 0 || avail == 0 {
                break;
            }
            let chunk = avail.min(64 * 1024) as usize;
            let mut buf = vec![0u8; chunk];
            let mut read: u32 = 0;
            if WinHttpReadData(req, buf.as_mut_ptr() as *mut c_void, chunk as u32, &mut read) == 0 || read == 0 {
                break;
            }
            out.extend_from_slice(&buf[..read as usize]);
            if out.len() >= 512 * 1024 {
                break;
            }
        }
        WinHttpCloseHandle(req);
        WinHttpCloseHandle(conn);
        WinHttpCloseHandle(sess);
        Ok((status as u16, String::from_utf8_lossy(&out).into_owned()))
    }
}

// ---------- Minimal JSON parser ----------

#[derive(Clone, Debug, PartialEq)]
enum Json {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<Json>),
    Obj(Vec<(String, Json)>),
}

impl Json {
    fn parse(s: &str) -> Option<Self> {
        let mut p = Parser { b: s.as_bytes(), i: 0 };
        p.value()
    }
    fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Json::Obj(m) => m.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }
    fn as_str(&self) -> Option<&str> {
        match self {
            Json::Str(s) => Some(s),
            _ => None,
        }
    }
    fn as_f64(&self) -> Option<f64> {
        match self {
            Json::Num(n) => Some(*n),
            _ => None,
        }
    }
    fn as_arr(&self) -> Option<&[Json]> {
        match self {
            Json::Arr(a) => Some(a),
            _ => None,
        }
    }
    fn as_obj(&self) -> Option<&[(String, Json)]> {
        match self {
            Json::Obj(o) => Some(o),
            _ => None,
        }
    }
    fn get_mut(&mut self, key: &str) -> Option<&mut Json> {
        match self {
            Json::Obj(m) => m.iter_mut().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }
    fn set(&mut self, key: &str, val: Json) {
        if let Json::Obj(m) = self {
            if let Some((_, slot)) = m.iter_mut().find(|(k, _)| k == key) {
                *slot = val;
            } else {
                m.push((key.to_string(), val));
            }
        }
    }
    fn encode(&self) -> String {
        let mut out = String::new();
        self.encode_into(&mut out);
        out
    }
    fn encode_into(&self, out: &mut String) {
        match self {
            Json::Null => out.push_str("null"),
            Json::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
            Json::Num(n) => {
                if !n.is_finite() {
                    out.push_str("null");
                } else if n.fract() == 0.0 && n.abs() < 9_007_199_254_740_992.0 {
                    out.push_str(&format!("{}", *n as i64));
                } else {
                    out.push_str(&format!("{n}"));
                }
            }
            Json::Str(s) => encode_json_str(s, out),
            Json::Arr(a) => {
                out.push('[');
                for (i, v) in a.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    v.encode_into(out);
                }
                out.push(']');
            }
            Json::Obj(o) => {
                out.push('{');
                for (i, (k, v)) in o.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    encode_json_str(k, out);
                    out.push(':');
                    v.encode_into(out);
                }
                out.push('}');
            }
        }
    }
}

fn encode_json_str(s: &str, out: &mut String) {
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\x08' => out.push_str("\\b"),
            '\x0c' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}

fn write_json_atomic(path: &Path, json: &Json) -> Result<(), String> {
    let data = json.encode();
    let tmp = path.with_extension(format!("tmp-{}", std::process::id()));
    std::fs::write(&tmp, data.as_bytes()).map_err(|e| e.to_string())?;
    if std::fs::rename(&tmp, path).is_err() {
        let res = std::fs::write(path, data.as_bytes()).map_err(|e| e.to_string());
        let _ = std::fs::remove_file(&tmp);
        return res;
    }
    Ok(())
}

struct Parser<'a> {
    b: &'a [u8],
    i: usize,
}

impl<'a> Parser<'a> {
    fn ws(&mut self) {
        while self.i < self.b.len() && self.b[self.i].is_ascii_whitespace() {
            self.i += 1;
        }
    }
    fn peek(&mut self) -> Option<u8> {
        self.ws();
        self.b.get(self.i).copied()
    }
    fn value(&mut self) -> Option<Json> {
        match self.peek()? {
            b'{' => self.obj(),
            b'[' => self.arr(),
            b'"' => self.string().map(Json::Str),
            b't' => self.lit(b"true", Json::Bool(true)),
            b'f' => self.lit(b"false", Json::Bool(false)),
            b'n' => self.lit(b"null", Json::Null),
            b'-' | b'0'..=b'9' => self.num(),
            _ => None,
        }
    }
    fn lit(&mut self, pat: &[u8], val: Json) -> Option<Json> {
        if self.b.get(self.i..self.i + pat.len())? == pat {
            self.i += pat.len();
            Some(val)
        } else {
            None
        }
    }
    fn string(&mut self) -> Option<String> {
        if *self.b.get(self.i)? != b'"' {
            return None;
        }
        self.i += 1;
        let mut out = String::new();
        while self.i < self.b.len() {
            let c = self.b[self.i];
            self.i += 1;
            if c == b'"' {
                return Some(out);
            }
            if c == b'\\' {
                let esc = *self.b.get(self.i)?;
                self.i += 1;
                match esc {
                    b'"' => out.push('"'),
                    b'\\' => out.push('\\'),
                    b'/' => out.push('/'),
                    b'b' => out.push('\x08'),
                    b'f' => out.push('\x0c'),
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    b'u' => {
                        let hex = std::str::from_utf8(self.b.get(self.i..self.i + 4)?).ok()?;
                        self.i += 4;
                        let code = u16::from_str_radix(hex, 16).ok()?;
                        if let Some(ch) = char::from_u32(code as u32) {
                            out.push(ch);
                        }
                    }
                    _ => out.push(esc as char),
                }
            } else if c < 0x80 {
                out.push(c as char);
            } else {
                let start = self.i - 1;
                while self.i < self.b.len() && (self.b[self.i] & 0xC0) == 0x80 {
                    self.i += 1;
                }
                out.push_str(std::str::from_utf8(&self.b[start..self.i]).ok()?);
            }
        }
        None
    }
    fn num(&mut self) -> Option<Json> {
        let start = self.i;
        if self.b.get(self.i) == Some(&b'-') {
            self.i += 1;
        }
        while self.i < self.b.len() && matches!(self.b[self.i], b'0'..=b'9' | b'.' | b'e' | b'E' | b'+' | b'-') {
            self.i += 1;
        }
        std::str::from_utf8(&self.b[start..self.i]).ok()?.parse::<f64>().ok().map(Json::Num)
    }
    fn arr(&mut self) -> Option<Json> {
        self.i += 1;
        let mut out = Vec::new();
        if self.peek()? == b']' {
            self.i += 1;
            return Some(Json::Arr(out));
        }
        loop {
            out.push(self.value()?);
            match self.peek()? {
                b',' => self.i += 1,
                b']' => {
                    self.i += 1;
                    return Some(Json::Arr(out));
                }
                _ => return None,
            }
        }
    }
    fn obj(&mut self) -> Option<Json> {
        self.i += 1;
        let mut out = Vec::new();
        if self.peek()? == b'}' {
            self.i += 1;
            return Some(Json::Obj(out));
        }
        loop {
            self.ws();
            let k = self.string()?;
            if self.peek()? != b':' {
                return None;
            }
            self.i += 1;
            let v = self.value()?;
            out.push((k, v));
            match self.peek()? {
                b',' => self.i += 1,
                b'}' => {
                    self.i += 1;
                    return Some(Json::Obj(out));
                }
                _ => return None,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_claude_usage_fixture() {
        let body = r#"{
          "five_hour": { "utilization": 42.0, "resets_at": "2027-01-15T10:15:00Z" },
          "seven_day": { "utilization": 63.0, "resets_at": "2027-01-18T12:00:00Z" },
          "limits": [
            { "kind": "session", "percent": 42, "resets_at": "2027-01-15T10:15:00Z" }
          ]
        }"#;
        let m = parse_claude_usage(body).unwrap();
        assert_eq!(m.pct, Some(42.0));
        assert_eq!(m.weekly_pct, Some(63.0));
        assert_eq!(m.window_label, "5h");
        assert!(m.resets_at.is_some());
    }

    #[test]
    fn parses_codex_usage_and_jsonl_line() {
        let body = r#"{
          "plan_type": "plus",
          "rate_limit": {
            "primary_window": { "used_percent": 12, "limit_window_seconds": 18000, "reset_at": 1800014400 },
            "secondary_window": { "used_percent": 71, "limit_window_seconds": 604800, "reset_at": 1800432000 }
          }
        }"#;
        let m = parse_codex_usage(body).unwrap();
        assert_eq!(m.pct, Some(12.0));
        assert_eq!(m.weekly_pct, Some(71.0));
        assert_eq!(m.resets_at, Some(1800014400));
        assert_eq!(m.window_label, "5h");

        let line = r#"{"timestamp":"2026-12-03T01:40:25.739Z","type":"event_msg","payload":{"type":"token_count","rate_limits":{"limit_id":"codex","primary":{"used_percent":68.0,"window_minutes":10080,"resets_at":1796812350},"secondary":null}}}"#;
        let m2 = parse_codex_jsonl_line(line).unwrap();
        assert_eq!(m2.pct, Some(68.0));
        assert_eq!(m2.resets_at, Some(1796812350));
        assert_eq!(m2.window_label, "7d");
    }

    #[test]
    fn parses_antigravity_summary_fixture() {
        let body = r#"{
          "groups": [
            {
              "displayName": "Gemini Models",
              "buckets": [
                { "bucketId": "gemini-weekly", "window": "weekly", "resetTime": "2027-01-20T08:00:00Z", "remainingFraction": 0.55 },
                { "bucketId": "gemini-5h", "window": "5h", "resetTime": "2027-01-15T12:00:00Z", "remainingFraction": 0.8 }
              ]
            }
          ]
        }"#;
        let m = parse_antigravity_summary(body).unwrap();
        assert!((m.pct.unwrap() - 20.0).abs() < 1e-6);
        assert!((m.weekly_pct.unwrap() - 45.0).abs() < 1e-6);
        assert_eq!(m.window_label, "5h");
        assert!(m.resets_at.is_some());
    }

    #[test]
    fn parses_iso8601_and_formats_countdown() {
        let t = parse_iso8601("1970-01-02T01:02:03Z").unwrap();
        assert_eq!(t, 86_400 + 3600 + 120 + 3);
        assert_eq!(fmt_reset(10_000, 10_000 - 45), "<1m");
        assert_eq!(fmt_reset(10_000, 10_000 - 2700), "45m");
        assert_eq!(fmt_reset(10_000, 10_000 - 8100), "2h 15m");
        assert_eq!(fmt_reset(200_000, 200_000 - (3 * 86_400 + 4 * 3600)), "3d 4h");
    }

    #[test]
    fn parses_agy_cli_usage_json_fixture() {
        let body = r#"{
          "status": "SUCCESS",
          "command": {
            "name": "usage",
            "data": {
              "groups": [
                {
                  "name": "Gemini Models",
                  "buckets": [
                    { "id": "gemini-weekly", "window": "weekly", "remaining_fraction": 0.72, "reset_time": "2026-12-14T13:04:57Z" },
                    { "id": "gemini-5h", "window": "5h", "remaining_fraction": 0.96, "reset_time": "2026-12-11T04:01:46Z" }
                  ]
                }
              ]
            }
          }
        }"#;
        let m = parse_agy_cli_usage(body).unwrap();
        assert!((m.pct.unwrap() - 4.0).abs() < 1e-6);
        assert!((m.weekly_pct.unwrap() - 28.0).abs() < 1e-6);
        assert_eq!(m.window_label, "5h");
        assert!(m.resets_at.is_some());
    }

    #[test]
    fn json_set_and_encode_preserves_fields_and_integers() {
        let mut j = Json::parse(r#"{"claudeAiOauth":{"accessToken":"old","expiresAt":1796972511919},"organizationUuid":"org-1"}"#).unwrap();
        j.get_mut("claudeAiOauth").unwrap().set("accessToken", Json::Str("new\n\"tok\"".into()));
        j.get_mut("claudeAiOauth").unwrap().set("expiresAt", Json::Num(1796979999000.0));
        let encoded = j.encode();
        let reparsed = Json::parse(&encoded).unwrap();
        assert_eq!(reparsed.get("organizationUuid").and_then(Json::as_str), Some("org-1"));
        assert_eq!(reparsed.get("claudeAiOauth").and_then(|o| o.get("accessToken")).and_then(Json::as_str), Some("new\n\"tok\""));
        assert_eq!(reparsed.get("claudeAiOauth").and_then(|o| o.get("expiresAt")).and_then(Json::as_f64), Some(1796979999000.0));
        assert!(encoded.contains("1796979999000"));
    }

    #[test]
    fn formats_iso8601_utc_and_round_trips() {
        let s = fmt_iso8601_utc(1_796_943_865);
        assert_eq!(parse_iso8601(&s), Some(1_796_943_865));
        assert_eq!(fmt_iso8601_utc(86_400 + 3600 + 120 + 3), "1970-01-02T01:02:03Z");
    }
}
