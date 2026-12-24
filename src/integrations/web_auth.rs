//! Dedicated App-Window Browser Sign-On via Local Chromium DevTools Protocol (CDP).
//!
//! Launches an isolated Edge/Chrome `--app=<login_url>` window with `--remote-debugging-port`
//! and attaches over localhost WebSocket (`tungstenite`):
//! - **Windows Launcher-Stub Safe:** Never treats `child.try_wait()` exiting 0 as window closure
//!   (Microsoft Edge / Chrome launchers hand off to a browser process and exit immediately while
//!   the sign-in window and CDP WebSocket remain open). True window closure is detected strictly
//!   via CDP WebSocket disconnect / `Inspector.detached` / empty `/json/list`, and `Drop` sends
//!   CDP `Browser.close` to close the actual sign-in window cleanly on completion.
//! - **Qobuz:** Intercepts live `X-User-Auth-Token` headers, `/user/login` response bodies,
//!   cookies, and `localStorage`/`sessionStorage`, and reloads once if already on `Discover`.
//! - **TIDAL:** Runs TIDAL's official web OAuth 2.0 PKCE login (`listen.tidal.com`) and captures
//!   the verified Bearer `access_token` + `refresh_token` from `auth.tidal.com/v1/oauth2/token`
//!   (on `Network.loadingFinished`) and `api.tidal.com` headers.
//! - **Deezer:** Reads the live decrypted `arl` HttpOnly cookie via CDP `Network.getAllCookies`
//!   (completely bypassing Windows Chrome/Edge `v20` App-Bound Encryption) and verifies via
//!   `deezer.getUserData`.

use std::collections::{HashMap, HashSet};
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
    port: u16,
    ws: tungstenite::WebSocket<MaybeTlsStream<std::net::TcpStream>>,
    next_id: u64,
    close_browser_on_drop: bool,
}

impl Drop for CdpBrowserSession {
    fn drop(&mut self) {
        if self.close_browser_on_drop {
            // Gracefully close the actual Edge/Chrome window even if the launcher stub exited earlier.
            let _ = self.send_cmd("Browser.close", json!({}));
            let _ = self.ws.flush();
            std::thread::sleep(Duration::from_millis(80));
        }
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

        let child = Command::new(&browser)
            .arg(format!("--app={start_url}"))
            .arg("--window-size=1120,800")
            .arg(format!("--user-data-dir={}", profile_dir.to_string_lossy()))
            .arg(format!("--remote-debugging-port={port}"))
            .arg("--remote-allow-origins=*")
            .arg("--disable-background-mode")
            .arg("--no-first-run")
            .arg("--no-default-browser-check")
            .arg("--disable-default-apps")
            .spawn()
            .map_err(|e| format!("Could not launch sign-in browser window: {e}"))?;

        let ws_url = wait_for_cdp_page_ws(port, Duration::from_secs(14))?;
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

        let mut sess = Self {
            child,
            port,
            ws,
            next_id: 1,
            close_browser_on_drop: true,
        };
        let _ = sess.send_cmd("Network.enable", json!({}));
        let _ = sess.send_cmd("Page.enable", json!({}));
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

    /// True ONLY when the CDP debug endpoint confirms zero open pages (window actually closed by user).
    fn cdp_has_open_pages(&self) -> bool {
        let url = format!("http://127.0.0.1:{}/json/list", self.port);
        match ureq::get(&url).timeout(Duration::from_millis(500)).call() {
            Ok(resp) => resp
                .into_json::<Vec<Value>>()
                .map(|arr| arr.iter().any(|it| it.get("type").and_then(Value::as_str) == Some("page")))
                .unwrap_or(true),
            Err(_) => false,
        }
    }

    fn poll_frame(&mut self) -> Result<Option<Value>, String> {
        match self.ws.read() {
            Ok(Message::Text(t)) => {
                let parsed = serde_json::from_str::<Value>(&t).ok();
                if let Some(ref v) = parsed {
                    if v.get("method").and_then(Value::as_str) == Some("Inspector.detached") {
                        self.close_browser_on_drop = false;
                        return Err("Sign-in window closed before authentication completed.".into());
                    }
                }
                Ok(parsed)
            }
            Ok(Message::Ping(p)) => {
                let _ = self.ws.send(Message::Pong(p));
                Ok(None)
            }
            Ok(Message::Close(_)) => {
                self.close_browser_on_drop = false;
                Err("Sign-in window closed before authentication completed.".into())
            }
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
            Err(_) => {
                self.close_browser_on_drop = false;
                Err("Sign-in window closed before authentication completed.".into())
            }
        }
    }
}

fn wait_for_cdp_page_ws(port: u16, timeout: Duration) -> Result<String, String> {
    let deadline = Instant::now() + timeout;
    let url = format!("http://127.0.0.1:{port}/json/list");
    while Instant::now() < deadline {
        if let Ok(resp) = ureq::get(&url).timeout(Duration::from_millis(600)).call() {
            if let Ok(arr) = resp.into_json::<Vec<Value>>() {
                if let Some(ws) = arr.iter().find_map(|item| {
                    let typ = item.get("type").and_then(Value::as_str).unwrap_or("");
                    if typ == "page" {
                        item.get("webSocketDebuggerUrl")
                            .and_then(Value::as_str)
                            .map(str::to_string)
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
    Err(
        "Could not attach to the sign-in window. If an earlier sign-in popup is still open, close it and click Sign in again."
            .into(),
    )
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

/// Pure helper: parses a Qobuz `user_auth_token` from a JSON response body (`/user/login` or web state).
pub fn parse_qobuz_token_from_json_body(body: &str) -> Option<String> {
    let val: Value = serde_json::from_str(body).ok()?;
    let raw = val
        .get("user_auth_token")
        .or_else(|| val.pointer("/user/user_auth_token"))
        .and_then(Value::as_str)?;
    let clean = qobuz::normalize_auth_token(raw)?;
    if clean.len() >= 16 {
        Some(clean)
    } else {
        None
    }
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

const QOBUZ_JS_SCAN: &str = r#"(function(){try{
  if(!window.__rcQobuzHook){
    window.__rcQobuzHook=true;
    var of=window.fetch;
    if(of){window.fetch=function(u,o){try{var h=o&&o.headers;if(h){var t=h['X-User-Auth-Token']||h['x-user-auth-token']||(h.get&&h.get('X-User-Auth-Token'));var a=h['X-App-Id']||h['x-app-id']||(h.get&&h.get('X-App-Id'));if(t)window.__rcQTok=t;if(a)window.__rcQApp=a;}}catch(e){}return of.apply(this,arguments);};}
    var ox=XMLHttpRequest.prototype.setRequestHeader;
    XMLHttpRequest.prototype.setRequestHeader=function(k,v){try{var kl=String(k||'').toLowerCase();if(kl==='x-user-auth-token'&&v)window.__rcQTok=v;if(kl==='x-app-id'&&v)window.__rcQApp=v;}catch(e){}return ox.apply(this,arguments);};
  }
  if(window.__rcQTok){return JSON.stringify({user_auth_token:String(window.__rcQTok),app_id:String(window.__rcQApp||'')});}
  var stores=[window.localStorage,window.sessionStorage];
  for(var s=0;s<stores.length;s++){
    var st=stores[s];if(!st)continue;
    for(var i=0;i<st.length;i++){
      var k=st.key(i)||'';var v=st.getItem(k)||'';
      var kl=k.toLowerCase();
      if((kl==='user_auth_token'||kl==='qobuz_token')&&v.length>=16){return JSON.stringify({user_auth_token:v});}
      if(v.indexOf('user_auth_token')!==-1){
        try{var o=JSON.parse(v);var t=o.user_auth_token||(o.user&&o.user.user_auth_token)||(o.auth&&o.auth.user_auth_token)||'';if(typeof t==='string'&&t.length>=16){return JSON.stringify({user_auth_token:t});}}catch(_){}
      }
    }
  }
  return JSON.stringify({href:String(location.href||'')});
}catch(e){return '';}})()"#;

/// Opens a dedicated `play.qobuz.com/login` app window, intercepts the live `X-User-Auth-Token`
/// directly from Qobuz's web player (headers, `/user/login` body, cookies, and storage),
/// verifies it via `/api.json/0.2/user/get`, and auto-closes the popup on success.
pub fn qobuz_browser_cdp_sign_in(
    existing_app_id: &str,
    existing_app_secret: &str,
) -> Result<QobuzSession, String> {
    let mut cdp = CdpBrowserSession::launch("qobuz", "https://play.qobuz.com/login")?;
    let _ = cdp.send_cmd(
        "Page.addScriptToEvaluateOnNewDocument",
        json!({ "source": QOBUZ_JS_SCAN }),
    );
    let started = Instant::now();
    let deadline = started + Duration::from_secs(240);
    let mut last_poll = started - Duration::from_secs(5);
    let mut last_alive_chk = started;
    let mut reloaded_once = false;
    let mut cookie_cmd_id: Option<u64> = None;
    let mut ls_cmd_id: Option<u64> = None;
    let mut login_req_ids: HashSet<String> = HashSet::new();
    let mut body_cmd_ids: HashSet<u64> = HashSet::new();
    let mut tried_tokens: HashSet<String> = HashSet::new();

    while Instant::now() < deadline {
        if last_alive_chk.elapsed() >= Duration::from_secs(4) {
            last_alive_chk = Instant::now();
            if !cdp.cdp_has_open_pages() {
                cdp.close_browser_on_drop = false;
                return Err("Qobuz sign-in window closed before authentication completed.".into());
            }
        }
        if last_poll.elapsed() >= Duration::from_millis(1200) {
            last_poll = Instant::now();
            cookie_cmd_id = cdp.send_cmd("Network.getAllCookies", json!({})).ok();
            ls_cmd_id = cdp
                .send_cmd(
                    "Runtime.evaluate",
                    json!({ "expression": QOBUZ_JS_SCAN, "returnByValue": true }),
                )
                .ok();
        }

        let Some(msg) = cdp.poll_frame()? else {
            continue;
        };

        let mut candidate: Option<(String, String)> = None;

        match msg.get("method").and_then(Value::as_str) {
            Some("Network.requestWillBeSent") => {
                if let Some(params) = msg.get("params") {
                    candidate = extract_qobuz_from_cdp_request(params);
                }
            }
            Some("Network.responseReceived") => {
                if let Some(params) = msg.get("params") {
                    let url = params.pointer("/response/url").and_then(Value::as_str).unwrap_or("");
                    let status = params.pointer("/response/status").and_then(Value::as_u64).unwrap_or(0);
                    if status == 200 && url.contains("qobuz.com") && url.contains("/user/login") {
                        if let Some(rid) = params.get("requestId").and_then(Value::as_str) {
                            login_req_ids.insert(rid.to_string());
                        }
                    }
                }
            }
            Some("Network.loadingFinished") => {
                if let Some(rid) = msg.pointer("/params/requestId").and_then(Value::as_str) {
                    if login_req_ids.remove(rid) {
                        if let Ok(cid) = cdp.send_cmd("Network.getResponseBody", json!({ "requestId": rid })) {
                            body_cmd_ids.insert(cid);
                        }
                    }
                }
            }
            _ => {
                if let Some(id) = msg.get("id").and_then(Value::as_u64) {
                    if body_cmd_ids.remove(&id) {
                        if let Some(body) = msg.pointer("/result/body").and_then(Value::as_str) {
                            if let Some(tok) = parse_qobuz_token_from_json_body(body) {
                                candidate = Some((tok, String::new()));
                            }
                        }
                    } else if Some(id) == cookie_cmd_id {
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
                        if let Some(raw_val) = msg.pointer("/result/result/value").and_then(Value::as_str) {
                            if let Ok(v) = serde_json::from_str::<Value>(raw_val) {
                                if let Some(tok) = v.get("user_auth_token").and_then(Value::as_str).and_then(qobuz::normalize_auth_token) {
                                    if tok.len() >= 16 {
                                        let aid = v.get("app_id").and_then(Value::as_str).unwrap_or("").to_string();
                                        candidate = Some((tok, aid));
                                    }
                                } else if !reloaded_once && started.elapsed() >= Duration::from_secs(2) {
                                    // User was ALREADY signed in on play.qobuz.com (e.g. Discover) before
                                    // Network.enable attached: reload once so the SPA emits X-User-Auth-Token!
                                    let href = v.get("href").and_then(Value::as_str).unwrap_or("");
                                    if href.contains("play.qobuz.com") && !href.contains("/login") {
                                        reloaded_once = true;
                                        let _ = cdp.send_cmd("Page.reload", json!({ "ignoreCache": false }));
                                    }
                                }
                            }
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

/// Opens a dedicated `listen.tidal.com` app window so TIDAL's official web OAuth 2.0 PKCE login
/// runs without Error 11102, intercepts the real verified PKCE `access_token` (+ `refresh_token`
/// on `Network.loadingFinished` for `auth.tidal.com/v1/oauth2/token`), verifies live against
/// TIDAL's API, and auto-closes the popup on success.
pub fn tidal_browser_cdp_sign_in() -> Result<TidalNativeSession, String> {
    let mut cdp = CdpBrowserSession::launch("tidal", "https://listen.tidal.com/")?;
    let started = Instant::now();
    let deadline = started + Duration::from_secs(240);
    let mut last_poll = started - Duration::from_secs(5);
    let mut last_alive_chk = started;
    let mut ls_cmd_id: Option<u64> = None;
    let mut token_req_ids: HashSet<String> = HashSet::new();
    let mut body_cmd_ids: HashMap<u64, String> = HashMap::new();
    let mut tried_tokens: HashSet<String> = HashSet::new();
    let mut captured_refresh = String::new();
    let mut captured_expires_epoch: u64 = 0;

    while Instant::now() < deadline {
        if last_alive_chk.elapsed() >= Duration::from_secs(4) {
            last_alive_chk = Instant::now();
            if !cdp.cdp_has_open_pages() {
                cdp.close_browser_on_drop = false;
                return Err("TIDAL sign-in window closed before authentication completed.".into());
            }
        }
        if last_poll.elapsed() >= Duration::from_millis(1400) {
            last_poll = Instant::now();
            ls_cmd_id = cdp
                .send_cmd(
                    "Runtime.evaluate",
                    json!({
                        "expression": "(function(){try{var stores=[window.localStorage,window.sessionStorage];for(var s=0;s<stores.length;s++){var st=stores[s];if(!st)continue;for(var i=0;i<st.length;i++){var k=st.key(i)||'';var v=st.getItem(k)||'';if(v.indexOf('access_token')!==-1||k.toLowerCase().indexOf('oauth')!==-1||k.toLowerCase().indexOf('token')!==-1){try{var o=JSON.parse(v);var t=o.access_token||o.token||(o.tokens&&o.tokens.access_token)||'';if(typeof t==='string'&&t.length>=32){return JSON.stringify({access_token:t,refresh_token:(o.refresh_token||(o.tokens&&o.tokens.refresh_token)||''),expires_in:(o.expires_in||86400)});}}catch(_){}}}}return '';}catch(e){return '';}})()",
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
                            token_req_ids.insert(req_id.to_string());
                        }
                    }
                }
            }
            Some("Network.loadingFinished") => {
                if let Some(rid) = msg.pointer("/params/requestId").and_then(Value::as_str) {
                    if token_req_ids.remove(rid) {
                        if let Ok(cid) = cdp.send_cmd("Network.getResponseBody", json!({ "requestId": rid })) {
                            body_cmd_ids.insert(cid, rid.to_string());
                        }
                    }
                }
            }
            _ => {
                if let Some(id) = msg.get("id").and_then(Value::as_u64) {
                    if body_cmd_ids.remove(&id).is_some() {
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
    let started = Instant::now();
    let deadline = started + Duration::from_secs(240);
    let mut last_poll = started - Duration::from_secs(5);
    let mut last_alive_chk = started;
    let mut cookie_cmd_id: Option<u64> = None;
    let mut tried_arls: HashSet<String> = HashSet::new();

    while Instant::now() < deadline {
        if last_alive_chk.elapsed() >= Duration::from_secs(4) {
            last_alive_chk = Instant::now();
            if !cdp.cdp_has_open_pages() {
                cdp.close_browser_on_drop = false;
                return Err("Deezer sign-in window closed before authentication completed.".into());
            }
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
