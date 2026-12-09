//! AI session usage monitor (Claude Code, Antigravity, GPT/Codex) for the W12 bar.
//! Polls local credentials + official endpoints via WinHTTP (plus Codex JSONL session fallback)
//! on a background thread every 5 minutes, keeping zero extra crate dependencies.

use super::*;
use std::{
    ffi::c_void,
    path::{Path, PathBuf},
    sync::{Condvar, Mutex, Once, OnceLock},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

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

fn poll_claude() -> Result<Metric, String> {
    let path = home_dir().ok_or_else(|| "sem perfil".to_string())?.join(".claude").join(".credentials.json");
    let raw = std::fs::read_to_string(path).map_err(|_| "sem login".to_string())?;
    let json = Json::parse(&raw).ok_or_else(|| "JSON inválido".to_string())?;
    let token = json
        .get("claudeAiOauth")
        .and_then(|o| o.get("accessToken"))
        .and_then(Json::as_str)
        .or_else(|| json.get("accessToken").and_then(Json::as_str))
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "sem token".to_string())?;

    let hdrs = format!("Authorization: Bearer {token}\r\nanthropic-beta: oauth-2025-04-20\r\nUser-Agent: WinRust-Topbar/1.0\r\n");
    let (status, body) = http_request("GET", "api.anthropic.com", "/api/oauth/usage", &hdrs, None)?;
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

fn poll_antigravity() -> Result<Metric, String> {
    let raw = read_generic_cred("gemini:antigravity").ok_or_else(|| "sem login".to_string())?;
    let json = Json::parse(&raw).ok_or_else(|| "credencial inválida".to_string())?;
    let token = json
        .get("token")
        .and_then(|t| t.get("access_token"))
        .and_then(Json::as_str)
        .or_else(|| json.get("access_token").and_then(Json::as_str))
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "login necessário".to_string())?;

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

fn poll_gpt() -> Result<Metric, String> {
    if let Some(home) = home_dir() {
        let auth_path = home.join(".codex").join("auth.json");
        if let Ok(raw) = std::fs::read_to_string(auth_path) {
            if let Some(json) = Json::parse(&raw) {
                let tok = json.get("tokens").and_then(|t| t.get("access_token")).and_then(Json::as_str).unwrap_or("");
                if !tok.is_empty() {
                    let acct = json.get("tokens").and_then(|t| t.get("account_id")).and_then(Json::as_str).unwrap_or("");
                    let mut hdrs = format!("Authorization: Bearer {tok}\r\nUser-Agent: codex-cli\r\n");
                    if !acct.is_empty() {
                        hdrs.push_str(&format!("ChatGPT-Account-Id: {acct}\r\n"));
                    }
                    if let Ok((st, body)) = http_request("GET", "chatgpt.com", "/backend-api/wham/usage", &hdrs, None) {
                        if (200..300).contains(&st) {
                            if let Some(m) = parse_codex_usage(&body) {
                                return Ok(m);
                            }
                        }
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

// ---------- Time helpers ----------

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
}
