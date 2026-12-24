//! Dedicated App-Window Browser Sign-On via Local Chromium DevTools Protocol (CDP).
//!
//! Solves two fundamental Windows desktop authentication failures with zero new crates:
//! 1. **Chrome/Edge `v20` App-Bound Encryption (ABE):** External SQLite cookie readers cannot
//!    decrypt `v20` cookies (`arl` on Deezer, auth cookies on Qobuz). Launching an isolated
//!    `--app=<login_url>` window with `--user-data-dir` + `--remote-debugging-port` lets
//!    ReChord read live decrypted cookies & intercept auth headers/PKCE tokens directly over
//!    local WebSocket (`tungstenite`) — mirroring Android's embedded `WebView` flow.
//! 2. **TIDAL Error 11102 (`redirect_uri` mismatch):** Opening `https://listen.tidal.com/`
//!    directly lets TIDAL's official web client run its own registered OAuth 2.0 PKCE flow
//!    (`login.tidal.com` -> `auth.tidal.com/v1/oauth2/token`) while ReChord captures the
//!    verified Bearer `access_token` + `refresh_token` cleanly and closes the popup.

use std::collections::HashSet;
use std::net::TcpListener;
use std::path::PathBuf;
use std::process::{Child, Command};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};
use tungstenite::client::{connect_with_config, ClientRequestBuilder};
use tungstenite::protocol::{Message, WebSocketConfig};
use tungstenite::stream::MaybeTlsStream;

use crate::integrations::deezer::{self, DeezerSession};
use crate::integrations::qobuz::{self, QobuzSession};
use crate::integrations::streaming::{self, TidalNativeSession};

/// Finds an installed Chromium-family browser (Edge is preinstalled on Windows 10/11).
pub fn find_chromium_browser() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        let mut candidates = vec![
            PathBuf::from(r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe"),
            PathBuf::from(r"C:\Program Files\Microsoft\Edge\Application\msedge.exe"),
            PathBuf::from(r"C:\Program Files\Google\Chrome\Application\chrome.exe"),
            PathBuf::from(r"C:\Program Files (x86)\Google\Chrome\Application\chrome.exe"),
            PathBuf::from(r"C:\Program Files\BraveSoftware\Brave-Browser\Application\brave.exe"),
        ];
        if let Some(local) = dirs::data_local_dir() {
            candidates.push(local.join("Microsoft").join("Edge").join("Application").join("msedge.exe"));
            candidates.push(local.join("Google").join("Chrome").join("Application").join("chrome.exe"));
            candidates.push(local.join("BraveSoftware").join("Brave-Browser").join("Application").join("brave.exe"));
        }
        candidates.into_iter().find(|p| p.is_file())
    }
    #[cfg(target_os = "macos")]
    {
        let candidates = [
            "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
            "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
            "/Applications/Brave Browser.app/Contents/MacOS/Brave Browser",
            "/Applications/Chromium.app/Contents/MacOS/Chromium",
        ];
        candidates.iter().map(PathBuf::from).find(|p| p.is_file())
    }
    #[cfg(all(not(windows), not(target_os = "macos")))]
    {
        for bin in ["microsoft-edge", "google-chrome", "chromium", "chromium-browser", "brave-browser"] {
            if let Ok(out) = Command::new("which").arg(bin).output() {
                if out.status.success() {
                    let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
                    if !s.is_empty() {
                        return Some(PathBuf::from(s));
                    }
                }
            }
        }
        None
    }
}

struct CdpBrowserSession {
    child: Child,
    ws: tungstenite::WebSocket<MaybeTlsStream<std::net::TcpStream>>,
    next_id: u64,
}

impl Drop for CdpBrowserSession {
    fn drop(&mut self) {
        let _ = self.ws.close(None);
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl CdpBrowserSession {
    fn launch(provider_slug: &str, start_url: &str) -> Result<Self, String> {
        let browser = find_chromium_browser().ok_or_else(|| {
            "No Chromium browser (Microsoft Edge / Google Chrome / Brave) was found for web sign-in.".to_string()
        })?;
        let listener = TcpListener::bind("127.0.0.1:0")
            .map_err(|e| format!("Cannot allocate local debug port: {e}"))?;
        let port = listener.local_addr().map_err(|e| e.to_string())?.port();
        drop(listener);

        let profile_dir = crate::storage::persistence::data_root_dir()
            .join("web_auth")
            .join(provider_slug);
        let _ = std::fs::create_dir_all(&profile_dir);

        let mut child = Command::new(&browser)
            .arg(format!("--app={start_url}"))
            .arg("--window-size=1100,780")
            .arg(format!("--user-data-dir={}", profile_dir.to_string_lossy()))
            .arg(format!("--remote-debugging-port={port}"))
            .arg("--no-first-run")
            .arg("--no-default-browser-check")
            .arg("--disable-default-apps")
            .spawn()
            .map_err(|e| format!("Could not launch sign-in browser window: {e}"))?;

        let ws_url = wait_for_cdp_page_ws(port, &mut child, Duration::from_secs(12))?;
        let uri = ws_url
            .parse::<tungstenite::http::Uri>()
            .map_err(|e| format!("Invalid CDP WebSocket URI: {e}"))?;
        let req = ClientRequestBuilder::new(uri);
        let (mut ws, _) = connect_with_config(req, Some(WebSocketConfig::default()), 3)
            .map_err(|e| format!("Cannot attach to sign-in browser session: {e}"))?;
        match ws.get_mut() {
            MaybeTlsStream::Plain(s) => {
                let _ = s.set_read_timeout(Some(Duration::from_millis(120)));
            }
            MaybeTlsStream::NativeTls(s) => {
                let _ = s.get_ref().set_read_timeout(Some(Duration::from_millis(120)));
            }
            _ => {}
        }

        let mut sess = Self { child, ws, next_id: 1 };
        let _ = sess.send_cmd("Network.enable", json!({}));
        let _ = sess.send_cmd("Runtime.enable", json!({}));
        Ok(sess)
    }

    fn send_cmd(&mut self, method: &str, params: Value) -> Result<u64, String> {
        let id = self.next_id;
        self.next_id += 1;
        let payload = json!({ "id": id, "method": method, "params": params }).to_string();
        self.ws
            .send(Message::text(payload))
            .map_err(|e| format!("CDP send failed: {e}"))?;
        Ok(id)
    }

    fn is_window_closed(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(Some(_)))
    }

    fn poll_frame(&mut self) -> Result<Option<Value>, String> {
        match self.ws.read() {
            Ok(Message::Text(t)) => Ok(serde_json::from_str::<Value>(&t).ok()),
            Ok(Message::Ping(p)) => {
                let _ = self.ws.send(Message::Pong(p));
                Ok(None)
            }
            Ok(Message::Close(_)) => Err("Sign-in window was closed.".into()),
            Ok(_) => Ok(None),
            Err(tungstenite::Error::Io(ref ioe))
                if matches!(
                    ioe.kind(),
                    std::io::ErrorKind::WouldBlock
                        | std::io::ErrorKind::TimedOut
                        | std::io::ErrorKind::Interrupted
                ) =>
            {
                Ok(None)
            }
            Err(e) => Err(format!("Sign-in window closed: {e}")),
        }
    }
}

fn wait_for_cdp_page_ws(port: u16, child: &mut Child, timeout: Duration) -> Result<String, String> {
    let deadline = Instant::now() + timeout;
    let url = format!("http://127.0.0.1:{port}/json/list");
    while Instant::now() < deadline {
        if matches!(child.try_wait(), Ok(Some(_))) {
            return Err("Sign-in browser exited before connecting. Close other windows of that profile and try again.".into());
        }
        if let Ok(resp) = ureq::get(&url).timeout(Duration::from_millis(600)).call() {
            if let Ok(arr) = resp.into_json::<Vec<Value>>() {
                if let Some(ws) = arr.iter().find_map(|item| {
                    let typ = item.get("type").and_then(Value::as_str).unwrap_or("");
                    if typ == "page" {
                        item.get("webSocketDebuggerUrl").and_then(Value::as_str).map(str::to_string)
                    } else {
                        None
                    }
                }) {
                    return Ok(ws);
                }
            }
        }
        std::thread::sleep(Duration::from_millis(160));
    }
    Err("Timed out waiting for sign-in browser window to initialize.".into())
}

fn header_ci<'a>(headers: &'a Value, needle: &str) -> Option<&'a str> {
    let obj = headers.as_object()?;
    for (k, v) in obj {
        if k.eq_ignore_ascii_case(needle) {
            if let Some(s) = v.as_str() {
                if !s.trim().is_empty() {
                    return Some(s.trim());
                }
            }
        }
    }
    None
}

fn query_param_val(url: &str, key: &str) -> Option<String> {
    let (_, q) = url.split_once('?')?;
    for pair in q.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            if k.eq_ignore_ascii_case(key) && !v.trim().is_empty() {
                return Some(v.trim().to_string());
            }
        }
    }
    None
}

/// Pure helper: parses a Qobuz token/appId pair from CDP `Network.requestWillBeSent` params.
pub fn extract_qobuz_from_cdp_request(params: &Value) -> Option<(String, String)> {
    let req = params.get("request")?;
    let url = req.get("url").and_then(Value::as_str).unwrap_or("");
    if !url.to_ascii_lowercase().contains("qobuz.com") {
        return None;
    }
    let headers = req.get("headers").unwrap_or(&Value::Null);
    let tok = header_ci(headers, "x-user-auth-token")
        .map(str::to_string)
        .or_else(|| query_param_val(url, "user_auth_token"))
        .and_then(|s| qobuz::normalize_auth_token(&s))?;
    let app_id = header_ci(headers, "x-app-id")
        .map(str::to_string)
        .or_else(|| query_param_val(url, "app_id"))
        .unwrap_or_default();
    Some((tok, app_id))
}

/// Pure helper: parses a TIDAL Bearer access token from CDP `Network.requestWillBeSent` params.
pub fn extract_tidal_bearer_from_cdp_request(params: &Value) -> Option<String> {
    let req = params.get("request")?;
    let url = req.get("url").and_then(Value::as_str).unwrap_or("");
    let low_url = url.to_ascii_lowercase();
    if !low_url.contains("tidal.com") {
        return None;
    }
    let headers = req.get("headers").unwrap_or(&Value::Null);
    let auth = header_ci(headers, "authorization")?;
    let tok = auth
        .strip_prefix("Bearer ")
        .or_else(|| auth.strip_prefix("bearer "))
        .map(str::trim)?;
    if tok.len() >= 32 {
        Some(tok.to_string())
    } else {
        None
    }
}

/// Pure helper: parses a TIDAL PKCE OAuth token response JSON body (`access_token`, `refresh_token`, `expires_in`).
pub fn parse_tidal_pkce_body(body: &str) -> Option<(String, String, u64)> {
    let val: Value = serde_json::from_str(body).ok()?;
    let access = val
        .get("access_token")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| s.len() >= 24)?
        .to_string();
    let refresh = val
        .get("refresh_token")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("")
        .to_string();
    let expires_in = val.get("expires_in").and_then(Value::as_u64).unwrap_or(86_400);
    Some((access, refresh, expires_in))
}

/// Pure helper: extracts a valid Deezer `arl` cookie from a CDP `Network.getAllCookies` result.
pub fn extract_deezer_arl_from_cdp_cookies(result: &Value) -> Option<String> {
    let cookies = result.get("cookies")?.as_array()?;
    for c in cookies {
        let domain = c.get("domain").and_then(Value::as_str).unwrap_or("").to_ascii_lowercase();
        let name = c.get("name").and_then(Value::as_str).unwrap_or("");
        let val = c.get("value").and_then(Value::as_str).unwrap_or("").trim();
        if domain.contains("deezer.com") && name.eq_ignore_ascii_case("arl") && val.len() >= 32 {
            return Some(val.to_string());
        }
    }
    None
}

/// Opens a dedicated `play.qobuz.com/login` app window, intercepts the live `X-User-Auth-Token`
/// directly from Qobuz's web player (identical to Android `QobuzLoginScreen.kt`), verifies it
/// via `/api.json/0.2/user/get`, and auto-closes the popup on success.
pub fn qobuz_browser_cdp_sign_in(
    existing_app_id: &str,
    existing_app_secret: &str,
) -> Result<QobuzSession, String> {
    let mut cdp = CdpBrowserSession::launch("qobuz", "https://play.qobuz.com/login")?;
    let deadline = Instant::now() + Duration::from_secs(240);
    let mut last_poll = Instant::now() - Duration::from_secs(5);
    let mut cookie_cmd_id: Option<u64> = None;
    let mut ls_cmd_id: Option<u64> = None;
    let mut tried_tokens: HashSet<String> = HashSet::new();

    while Instant::now() < deadline {
        if cdp.is_window_closed() {
            return Err("Qobuz sign-in window closed before authentication completed.".into());
        }
        if last_poll.elapsed() >= Duration::from_millis(1400) {
            last_poll = Instant::now();
            cookie_cmd_id = cdp.send_cmd("Network.getAllCookies", json!({})).ok();
            ls_cmd_id = cdp
                .send_cmd(
                    "Runtime.evaluate",
                    json!({
                        "expression": "(function(){try{return (localStorage.getItem('user_auth_token')||localStorage.getItem('qobuz_token')||sessionStorage.getItem('user_auth_token')||'').toString();}catch(e){return '';}})()",
                        "returnByValue": true
                    }),
                )
                .ok();
        }

        let Some(msg) = cdp.poll_frame()? else {
            continue;
        };

        let mut candidate: Option<(String, String)> = None;

        if msg.get("method").and_then(Value::as_str) == Some("Network.requestWillBeSent") {
            if let Some(params) = msg.get("params") {
                candidate = extract_qobuz_from_cdp_request(params);
            }
        } else if let Some(id) = msg.get("id").and_then(Value::as_u64) {
            if Some(id) == cookie_cmd_id {
                if let Some(cookies) = msg.pointer("/result/cookies").and_then(Value::as_array) {
                    for c in cookies {
                        let dom = c.get("domain").and_then(Value::as_str).unwrap_or("").to_ascii_lowercase();
                        let name = c.get("name").and_then(Value::as_str).unwrap_or("").to_ascii_lowercase();
                        let val = c.get("value").and_then(Value::as_str).unwrap_or("");
                        if dom.contains("qobuz.com")
                            && matches!(name.as_str(), "user_auth_token" | "qobuz_token" | "auth_token")
                        {
                            if let Some(clean) = qobuz::normalize_auth_token(val) {
                                if clean.len() >= 16 {
                                    candidate = Some((clean, String::new()));
                                    break;
                                }
                            }
                        }
                    }
                }
            } else if Some(id) == ls_cmd_id {
                if let Some(val) = msg.pointer("/result/result/value").and_then(Value::as_str) {
                    if let Some(clean) = qobuz::normalize_auth_token(val) {
                        if clean.len() >= 16 {
                            candidate = Some((clean, String::new()));
                        }
                    }
                }
            }
        }

        if let Some((tok, captured_aid)) = candidate {
            if tried_tokens.insert(tok.clone()) {
                let aid = if !captured_aid.is_empty() {
                    captured_aid.as_str()
                } else {
                    existing_app_id
                };
                if let Ok(sess) = qobuz::verify_user_auth_token(&tok, aid, existing_app_secret) {
                    return Ok(sess);
                }
            }
        }
    }

    Err("Qobuz web sign-in timed out — please try again.".into())
}

/// Opens a dedicated `listen.tidal.com` app window so TIDAL's own official web PKCE login
/// runs without Error 11102, intercepts the real verified PKCE `access_token` (+ `refresh_token`
/// when exchanged at `auth.tidal.com/v1/oauth2/token`), verifies live against TIDAL's API,
/// and auto-closes the popup on success.
pub fn tidal_browser_cdp_sign_in() -> Result<TidalNativeSession, String> {
    let mut cdp = CdpBrowserSession::launch("tidal", "https://listen.tidal.com/")?;
    let deadline = Instant::now() + Duration::from_secs(240);
    let mut last_poll = Instant::now() - Duration::from_secs(5);
    let mut ls_cmd_id: Option<u64> = None;
    let mut body_req_ids: HashSet<u64> = HashSet::new();
    let mut tried_tokens: HashSet<String> = HashSet::new();
    let mut captured_refresh = String::new();
    let mut captured_expires_epoch: u64 = 0;

    while Instant::now() < deadline {
        if cdp.is_window_closed() {
            return Err("TIDAL sign-in window closed before authentication completed.".into());
        }
        if last_poll.elapsed() >= Duration::from_millis(1600) {
            last_poll = Instant::now();
            ls_cmd_id = cdp
                .send_cmd(
                    "Runtime.evaluate",
                    json!({
                        "expression": "(function(){try{for(var i=0;i<localStorage.length;i++){var k=localStorage.key(i)||'';var v=localStorage.getItem(k)||'';if(v.indexOf('access_token')!==-1||k.toLowerCase().indexOf('oauth')!==-1||k.toLowerCase().indexOf('token')!==-1){try{var o=JSON.parse(v);var t=o.access_token||o.token||(o.tokens&&o.tokens.access_token)||'';if(typeof t==='string'&&t.length>=32){return JSON.stringify({access_token:t,refresh_token:(o.refresh_token||(o.tokens&&o.tokens.refresh_token)||''),expires_in:(o.expires_in||86400)});}}catch(_){}}}return '';}catch(e){return '';}})()",
                        "returnByValue": true
                    }),
                )
                .ok();
        }

        let Some(msg) = cdp.poll_frame()? else {
            continue;
        };

        let mut candidate_access: Option<String> = None;

        match msg.get("method").and_then(Value::as_str) {
            Some("Network.requestWillBeSent") => {
                if let Some(params) = msg.get("params") {
                    candidate_access = extract_tidal_bearer_from_cdp_request(params);
                }
            }
            Some("Network.responseReceived") => {
                if let Some(params) = msg.get("params") {
                    let url = params.pointer("/response/url").and_then(Value::as_str).unwrap_or("");
                    let status = params.pointer("/response/status").and_then(Value::as_u64).unwrap_or(0);
                    if url.contains("auth.tidal.com/v1/oauth2/token") && status == 200 {
                        if let Some(req_id) = params.get("requestId").and_then(Value::as_str) {
                            if let Ok(cid) = cdp.send_cmd("Network.getResponseBody", json!({ "requestId": req_id })) {
                                body_req_ids.insert(cid);
                            }
                        }
                    }
                }
            }
            _ => {
                if let Some(id) = msg.get("id").and_then(Value::as_u64) {
                    if body_req_ids.remove(&id) {
                        if let Some(body) = msg.pointer("/result/body").and_then(Value::as_str) {
                            if let Some((acc, refr, exp_in)) = parse_tidal_pkce_body(body) {
                                if !refr.is_empty() {
                                    captured_refresh = refr;
                                }
                                let now = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
                                captured_expires_epoch = now.saturating_add(exp_in);
                                candidate_access = Some(acc);
                            }
                        }
                    } else if Some(id) == ls_cmd_id {
                        if let Some(raw_json) = msg.pointer("/result/result/value").and_then(Value::as_str) {
                            if let Some((acc, refr, exp_in)) = parse_tidal_pkce_body(raw_json) {
                                if !refr.is_empty() && captured_refresh.is_empty() {
                                    captured_refresh = refr;
                                }
                                if captured_expires_epoch == 0 {
                                    let now = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
                                    captured_expires_epoch = now.saturating_add(exp_in);
                                }
                                candidate_access = Some(acc);
                            }
                        }
                    }
                }
            }
        }

        if let Some(tok) = candidate_access {
            if tried_tokens.insert(tok.clone()) {
                if let Ok(mut sess) = streaming::tidal_verify_access_token(&tok) {
                    if !captured_refresh.is_empty() {
                        sess.refresh_token = captured_refresh.clone();
                    }
                    if captured_expires_epoch > 0 {
                        sess.expires_epoch = captured_expires_epoch;
                    }
                    return Ok(sess);
                }
            }
        }
    }

    Err("TIDAL web sign-in timed out — please try again.".into())
}

/// Opens a dedicated `deezer.com/login` app window, reads the decrypted `arl` HttpOnly cookie
/// directly via CDP `Network.getAllCookies` (bypassing Windows Chrome/Edge `v20` ABE),
/// verifies it live against `deezer.getUserData` (`USER_ID > 0`), and auto-closes on success.
pub fn deezer_browser_cdp_sign_in() -> Result<DeezerSession, String> {
    let mut cdp = CdpBrowserSession::launch("deezer", "https://www.deezer.com/login")?;
    let deadline = Instant::now() + Duration::from_secs(240);
    let mut last_poll = Instant::now() - Duration::from_secs(5);
    let mut cookie_cmd_id: Option<u64> = None;
    let mut tried_arls: HashSet<String> = HashSet::new();

    while Instant::now() < deadline {
        if cdp.is_window_closed() {
            return Err("Deezer sign-in window closed before authentication completed.".into());
        }
        if last_poll.elapsed() >= Duration::from_millis(1200) {
            last_poll = Instant::now();
            cookie_cmd_id = cdp.send_cmd("Network.getAllCookies", json!({})).ok();
        }

        let Some(msg) = cdp.poll_frame()? else {
            continue;
        };

        if let Some(id) = msg.get("id").and_then(Value::as_u64) {
            if Some(id) == cookie_cmd_id {
                if let Some(res) = msg.get("result") {
                    if let Some(arl) = extract_deezer_arl_from_cdp_cookies(res) {
                        if tried_arls.insert(arl.clone()) {
                            if let Ok(sess) = deezer::verify_deezer_arl(&arl) {
                                return Ok(sess);
                            }
                        }
                    }
                }
            }
        }
    }

    Err("Deezer web sign-in timed out — please try again.".into())
}
