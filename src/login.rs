//! "Sign in with Google" and "Sign in to Spotify" windows.
//!
//! Opens the service's normal sign-in page in the system webview (WebView2 on Windows,
//! WKWebView on macOS, WebKitGTK on Linux), waits until the flow lands on the app's
//! site, then hands the session cookies (HttpOnly ones included) to the app.
//!
//! The window runs in a child process (`bitchord --login <dir>`): tao and winit crash
//! when both pump windows in one process (STATUS_FATAL_USER_CALLBACK_EXCEPTION), and a
//! separate process also returns all webview memory to the OS once sign-in ends.

use std::path::PathBuf;

use tao::event::{Event, StartCause, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tao::platform::run_return::EventLoopExtRunReturn;
use tao::window::WindowBuilder;
use wry::{PageLoadEvent, WebContext, WebViewBuilder};

/// Which sign-in.
#[derive(Clone, Copy)]
pub enum Site {
    /// youtube.com, for YouTube Music.
    Google,
    /// open.spotify.com, for the Spotify transfer.
    Spotify,
    /// discord.com, for Rich Presence through the linked account (fresh-iframe
    /// token capture, like ForkChord's agent shim).
    Discord,
    /// listenbrainz.org, for scrobbling (reads `current_user.auth_token` once signed in).
    ListenBrainz,
    /// Qobuz native hi-res add-on sign-in.
    Qobuz,
    /// TIDAL native PKCE add-on sign-in.
    Tidal,
    /// Deezer native add-on sign-in.
    Deezer,
    /// Jellyfin native self-hosted server WebView2 sign-in.
    Jellyfin,
    /// Plex native WebView2 sign-in (`app.plex.tv`).
    Plex,
}

impl Site {
    fn flag(self) -> &'static str {
        match self {
            Site::Google => FLAG,
            Site::Spotify => SPOTIFY_FLAG,
            Site::Discord => DISCORD_FLAG,
            Site::ListenBrainz => LISTENBRAINZ_FLAG,
            Site::Qobuz => QOBUZ_FLAG,
            Site::Tidal => TIDAL_FLAG,
            Site::Deezer => DEEZER_FLAG,
            Site::Jellyfin => JELLYFIN_FLAG,
            Site::Plex => PLEX_FLAG,
        }
    }

    fn title(self) -> &'static str {
        match self {
            Site::Google => tr!("login-youtube"),
            Site::Spotify => tr!("transfer-sign-in-spotify"),
            Site::Discord => tr!("login-discord"),
            Site::ListenBrainz => tr!("login-listenbrainz"),
            Site::Qobuz => "Sign in to Qobuz Add-on",
            Site::Tidal => "Sign in to TIDAL Add-on (PKCE)",
            Site::Deezer => "Sign in to Deezer Add-on",
            Site::Jellyfin => "Sign in to Jellyfin Server",
            Site::Plex => "Sign in to Plex",
        }
    }

    fn start(self) -> &'static str {
        match self {
            Site::Google => "https://accounts.google.com/ServiceLogin?service=youtube&continue=https%3A%2F%2Fmusic.youtube.com%2F",
            Site::Spotify => "https://accounts.spotify.com/en/login?continue=https%3A%2F%2Fopen.spotify.com%2F",
            Site::Discord => "https://discord.com/login",
            Site::ListenBrainz => "https://listenbrainz.org/login/musicbrainz/?next=/settings/",
            Site::Qobuz => "https://play.qobuz.com/login",
            Site::Tidal => "https://listen.tidal.com/",
            Site::Deezer => "https://www.deezer.com/login",
            Site::Jellyfin => "http://localhost:8096/",
            Site::Plex => "https://app.plex.tv/desktop/#!/",
        }
    }

    /// Where the flow lands once signed in.
    fn home(self) -> &'static str {
        match self {
            Site::Google => "https://music.youtube.com/",
            Site::Spotify => "https://open.spotify.com/",
            Site::Discord => "https://discord.com/",
            Site::ListenBrainz => "https://listenbrainz.org/",
            Site::Qobuz => "https://play.qobuz.com/",
            Site::Tidal => "https://listen.tidal.com/",
            Site::Deezer => "https://www.deezer.com/",
            Site::Jellyfin => "http://localhost:8096/",
            Site::Plex => "https://app.plex.tv/",
        }
    }

    /// Desktop viewport size for the sign-in window. Qobuz's web player refuses to render
    /// login below 1024 px wide and shows a "Download Qobuz" gate instead.
    fn window_size(self) -> (f64, f64) {
        match self {
            Site::Qobuz | Site::Jellyfin | Site::Plex => (1120.0, 800.0),
            _ => (480.0, 720.0),
        }
    }

    /// The cookie that only a signed-in session has.
    fn session_cookie(self) -> &'static str {
        match self {
            Site::Google => "SAPISID",
            Site::Spotify => "sp_dc",
            Site::Discord | Site::ListenBrainz | Site::Qobuz | Site::Tidal | Site::Jellyfin | Site::Plex => "",
            Site::Deezer => "arl",
        }
    }
}

pub enum Outcome {
    /// Google: the `Cookie` header value for youtube.com. Spotify: the `sp_dc` cookie's value.
    Cookie(String),
    /// Discord: the account token read out of the page (fresh-iframe trick).
    Token(String),
    Cancelled,
    Failed(String),
}

/// Safari's user agent (macOS always reports 10_15_7 here, whatever the version).
#[cfg(target_os = "macos")]
const SAFARI_UA: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.0 Safari/605.1.15";

/// Command-line flags that make the binary run only a sign-in window.
pub const FLAG: &str = "--login";
pub const SPOTIFY_FLAG: &str = "--login-spotify";
pub const DISCORD_FLAG: &str = "--login-discord";
pub const LISTENBRAINZ_FLAG: &str = "--login-listenbrainz";
pub const QOBUZ_FLAG: &str = "--login-qobuz";
pub const TIDAL_FLAG: &str = "--login-tidal";
pub const DEEZER_FLAG: &str = "--login-deezer";
pub const JELLYFIN_FLAG: &str = "--login-jellyfin";
pub const PLEX_FLAG: &str = "--login-plex";

/// Show the sign-in window in a child process; `done` is called exactly once.
pub fn spawn(site: Site, profile_dir: PathBuf, done: impl FnOnce(Outcome) + Send + 'static) {
    spawn_with_url(site, profile_dir, None, done);
}

/// Opens Plex's official OAuth PIN consent page inside a native WebView2 child window while
/// polling `GET https://plex.tv/api/v2/pins/{pin_id}` in the background; closes the window and
/// delivers the verified `authToken` immediately upon sign-in.
pub fn spawn_plex_pin(
    http: reqwest::Client,
    profile_dir: PathBuf,
    auth_url: String,
    pin_id: u64,
    pin_code: String,
    done: impl FnOnce(Outcome) + Send + 'static,
) {
    std::thread::Builder::new()
        .name("login-plex-pin".into())
        .spawn(move || {
            let child_res = std::env::current_exe().and_then(|exe| {
                let mut cmd = std::process::Command::new(exe);
                crate::proxy::pass_to(&mut cmd);
                webkit_env(&mut cmd);
                #[cfg(target_os = "linux")]
                {
                    cmd.env("WEBKIT_DISABLE_DMABUF_RENDERER", "1").env("WEBKIT_DISABLE_COMPOSITING_MODE", "1");
                }
                cmd.arg(Site::Plex.flag())
                    .arg(&profile_dir)
                    .arg(crate::i18n::current())
                    .arg(&auth_url)
                    .stdin(std::process::Stdio::null())
                    .stdout(std::process::Stdio::piped())
                    .stderr(std::process::Stdio::piped());
                cmd.spawn()
            });
            let mut child = match child_res {
                Ok(c) => c,
                Err(e) => {
                    done(Outcome::Failed(format!("could not start Plex sign-in window: {e}")));
                    return;
                }
            };
            if let Some(stderr) = child.stderr.take() {
                log_stderr("plex sign-in window", stderr);
            }
            let rt = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
                Ok(r) => r,
                Err(e) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    done(Outcome::Failed(format!("could not start Plex PIN poller: {e}")));
                    return;
                }
            };
            let mut outcome = Outcome::Cancelled;
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(300);
            loop {
                if let Ok(Some(status)) = child.try_wait() {
                    log::info!("plex pin login: sign-in window exited ({status}); performing final PIN check");
                    if let Ok(Some(tok)) = rt.block_on(crate::rechord_servers::plex_poll_pin(&http, pin_id, &pin_code)) {
                        log::info!("plex pin login: verified authToken received on final poll");
                        outcome = Outcome::Token(tok);
                    } else if !status.success() {
                        outcome = Outcome::Failed(format!("Plex sign-in window closed unexpectedly ({status}). Export diagnostic logs for details."));
                    }
                    break;
                }
                if std::time::Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    outcome = Outcome::Failed("Plex sign-in timed out after 5 minutes.".to_owned());
                    break;
                }
                match rt.block_on(crate::rechord_servers::plex_poll_pin(&http, pin_id, &pin_code)) {
                    Ok(Some(tok)) => {
                        log::info!("plex pin login: verified OAuth authToken issued by plex.tv");
                        let _ = child.kill();
                        let _ = child.wait();
                        outcome = Outcome::Token(tok);
                        break;
                    }
                    Ok(None) => {}
                    Err(e) => log::warn!("plex pin login poll warning: {e}"),
                }
                std::thread::sleep(std::time::Duration::from_millis(1000));
            }
            done(outcome);
        })
        .expect("spawn plex pin login thread");
}

/// Show the sign-in window in a child process with an optional custom start URL (used by Jellyfin).
pub fn spawn_with_url(site: Site, profile_dir: PathBuf, custom_url: Option<String>, done: impl FnOnce(Outcome) + Send + 'static) {
    std::thread::Builder::new()
        .name("login".into())
        .spawn(move || {
            let res = std::env::current_exe().and_then(|exe| {
                let mut cmd = std::process::Command::new(exe);
                crate::proxy::pass_to(&mut cmd);
                webkit_env(&mut cmd);
                // WebKitGTK renders a blank page (or none) on some Linux drivers, NVIDIA
                // and Wayland most of all, unless its accelerated path is switched off.
                // The sign-in page needs no speed, so the safe path is always the one.
                #[cfg(target_os = "linux")]
                {
                    cmd.env("WEBKIT_DISABLE_DMABUF_RENDERER", "1").env("WEBKIT_DISABLE_COMPOSITING_MODE", "1");
                }
                cmd.arg(site.flag())
                    .arg(&profile_dir)
                    // The language picked in Settings, so the child's own words come in it.
                    .arg(crate::i18n::current());
                if let Some(u) = &custom_url {
                    cmd.arg(u);
                }
                cmd.stdin(std::process::Stdio::null())
                    .stdout(std::process::Stdio::piped())
                    .stderr(std::process::Stdio::piped());
                let mut child = cmd.spawn()?;
                if let Some(stderr) = child.stderr.take() {
                    log_stderr("sign-in window", stderr);
                }
                child.wait_with_output()
            });
            done(match res {
                Err(e) => Outcome::Failed(format!("could not start sign-in window: {e}")),
                Ok(out) => {
                    let text = String::from_utf8_lossy(&out.stdout);
                    let line = text.lines().last().unwrap_or_default();
                    if let Some(c) = line.strip_prefix("cookie ") {
                        Outcome::Cookie(c.to_owned())
                    } else if let Some(t) = line.strip_prefix("discord ") {
                        Outcome::Token(t.to_owned())
                    } else if let Some(e) = line.strip_prefix("failed ") {
                        Outcome::Failed(e.to_owned())
                    } else if line == "cancelled" {
                        Outcome::Cancelled
                    } else {
                        Outcome::Failed(format!("sign-in window exited unexpectedly ({})", out.status))
                    }
                }
            })
        })
        .expect("spawn login thread");
}

/// What a webview window's process writes to stderr, in the log as it comes: WebKitGTK,
/// GTK and GStreamer say there why a page hangs or stays blank ("GStreamer element
/// autoaudiosink not found", #625), which nothing else shows. Read on its own thread, so
/// the window's outcome never waits for its helpers to let go of stderr.
pub fn log_stderr(window: &'static str, stderr: impl std::io::Read + Send + 'static) {
    let spawned = std::thread::Builder::new()
        .name("window-stderr".into())
        .spawn(move || watch_stderr(stderr, |m| log::info!("{window}: {m}")));
    if let Err(e) = spawned {
        log::debug!("{window}: stderr not read: {e}");
    }
}

/// Reads stderr to its end, a line at a time and only its start, and hands on each
/// diagnostic it knows, once. Anything else can quote the page's addresses, cookies or
/// account, so it's only counted.
fn watch_stderr(stderr: impl std::io::Read, mut log: impl FnMut(&str)) {
    use std::io::{BufRead, Read};
    const LONGEST: u64 = 1024;
    const MOST: usize = 20;
    let mut r = std::io::BufReader::new(stderr);
    let mut line = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    let mut other = 0;
    loop {
        line.clear();
        match (&mut r).take(LONGEST).read_until(b'\n', &mut line) {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
        // A longer line: the rest of it goes unread.
        if line.last() != Some(&b'\n') && r.skip_until(b'\n').is_err() {
            break;
        }
        let text = String::from_utf8_lossy(&line);
        if text.trim().is_empty() {
            continue;
        }
        match diagnostic(text.trim()) {
            Some(d) if seen.contains(&d) => {}
            Some(d) if seen.len() < MOST => {
                log(&d);
                seen.push(d);
            }
            _ => other += 1,
        }
    }
    if other > 0 {
        log(&format!("{other} other line(s) not shown: they can quote the page's addresses, cookies or account"));
    }
}

/// A stderr line we know, in words that can't carry anything from the page: names are
/// only repeated when they're on these lists.
fn diagnostic(line: &str) -> Option<String> {
    const ELEMENTS: &[&str] = &[
        "autoaudiosink", "autovideosink", "pulsesink", "pipewiresink", "alsasink", "fakesink", "fakeaudiosink", "fakevideosink",
        "appsink", "appsrc", "playbin", "playbin3", "decodebin", "decodebin3", "uridecodebin", "uridecodebin3",
        "audioconvert", "audioresample", "volume", "videoconvert", "videoscale",
    ];
    const PROCESSES: &[&str] = &["WebKitWebProcess", "WebKitNetworkProcess", "WebKitGPUProcess", "bitchord"];
    const DOMAINS: &[&str] = &["GLib", "GLib-GObject", "GLib-GIO", "GLib-Net", "Gtk", "Gdk", "GStreamer", "WebKit", "libsoup", "Pango", "Atk", "dconf"];
    if let Some((_, rest)) = line.split_once("GStreamer element ") {
        let element = rest.split_once(" not found")?.0;
        let element = if ELEMENTS.contains(&element) { element } else { "(name not shown)" };
        return Some(format!("GStreamer element {element} not found: a GStreamer plugins package is missing (autoaudiosink is in gst-plugins-good)"));
    }
    if line.contains("Failed to create GBM buffer") {
        return Some("WebKit couldn't create a GBM buffer; WEBKIT_DISABLE_DMABUF_RENDERER=1 may help".into());
    }
    if line.contains("EGL display") {
        return Some("WebKit couldn't open an EGL display".into());
    }
    if line.contains("Error 71 (Protocol error)") {
        return Some("Wayland protocol error 71: the window lost its connection to the compositor".into());
    }
    // GLib's own form, "(WebKitWebProcess:6120): GLib-GObject-CRITICAL **: …": who and how
    // bad, not what.
    let (who, rest) = line.strip_prefix('(')?.split_once("): ")?;
    let (process, _) = who.split_once(':')?;
    let (domain, level) = rest.split_once(" **")?.0.rsplit_once('-')?;
    (PROCESSES.contains(&process) && DOMAINS.contains(&domain) && matches!(level, "CRITICAL" | "WARNING" | "ERROR"))
        .then(|| format!("{process}: {domain} {level} (what it said isn't shown)"))
}

/// For a webview window's process. WebKitGTK's DMA-BUF renderer draws nothing at all
/// with NVIDIA's own driver on many cards, so the window stays blank: there it draws
/// the older way. `WEBKIT_DISABLE_DMABUF_RENDERER=0` keeps it.
pub fn webkit_env(cmd: &mut std::process::Command) {
    const VAR: &str = "WEBKIT_DISABLE_DMABUF_RENDERER";
    if cfg!(target_os = "linux") && std::env::var_os(VAR).is_none() && std::path::Path::new("/proc/driver/nvidia/version").exists() {
        cmd.env(VAR, "1");
    }
}

/// Entry point of the child process: run the window and report on stdout.
pub fn child_main(site: Site, profile_dir: PathBuf) {
    child_main_with_url(site, profile_dir, None);
}

/// Entry point of a `--login-*` child process with an optional custom URL (Jellyfin server URL).
pub fn child_main_with_url(site: Site, profile_dir: PathBuf, custom_url: Option<String>) {
    match run(site, profile_dir, custom_url) {
        Ok(Outcome::Cookie(c)) => println!("cookie {c}"),
        Ok(Outcome::Token(t)) => println!("discord {t}"),
        Ok(Outcome::Cancelled) => println!("cancelled"),
        Ok(Outcome::Failed(e)) => println!("failed {e}"),
        Err(e) => println!("failed {e:#}"),
    }
}

/// Put the webview in its window. On Linux it goes in the GTK box tao made for it:
/// wry's plain `build` only works with an X11 window that already exists, and these
/// start hidden (and Wayland has no such window at all).
pub fn build_in<'a>(builder: WebViewBuilder<'a>, window: &'a tao::window::Window) -> wry::Result<wry::WebView> {
    #[cfg(target_os = "linux")]
    {
        use tao::platform::unix::WindowExtUnix;
        use wry::WebViewBuilderExtUnix;
        builder.build_gtk(window.default_vbox().expect("tao makes a vbox by default"))
    }
    #[cfg(not(target_os = "linux"))]
    builder.build(window)
}

/// The cookies the browser would send to `url`.
#[cfg(not(target_os = "macos"))]
fn cookies_for(webview: &wry::WebView, url: &str) -> wry::Result<Vec<wry::cookie::Cookie<'static>>> {
    webview.cookies_for_url(url)
}

/// On macOS wry's `cookies_for_url` keeps only cookies set for exactly the page's host, so
/// Google's, set for `.youtube.com`, never came back and signing in never finished.
#[cfg(target_os = "macos")]
fn cookies_for(webview: &wry::WebView, url: &str) -> wry::Result<Vec<wry::cookie::Cookie<'static>>> {
    let host = url::Url::parse(url).ok().and_then(|u| u.host_str().map(str::to_owned)).unwrap_or_default();
    Ok(webview.cookies()?.into_iter().filter(|c| c.domain().is_some_and(|d| domain_matches(&host, d))).collect())
}

/// Whether a cookie for `domain` (".youtube.com", "youtube.com", "music.youtube.com")
/// goes to `host`.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn domain_matches(host: &str, domain: &str) -> bool {
    let domain = domain.trim_start_matches('.').to_ascii_lowercase();
    let host = host.to_ascii_lowercase();
    !domain.is_empty() && (host == domain || host.ends_with(&format!(".{domain}")))
}

/// Delete the webview profile so the next sign-in starts fresh (on sign-out, and after
/// signing in). The browser processes can hold its files for a moment after the
/// window closes, so it tries again for a few seconds; blocks meanwhile.
pub fn forget(profile_dir: &std::path::Path) -> bool {
    for tries in 1..=10 {
        match std::fs::remove_dir_all(profile_dir) {
            Ok(()) => return true,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return true,
            Err(e) if tries == 10 => {
                log::warn!("couldn't delete the sign-in window's profile {}: {e}", profile_dir.display());
                return false;
            }
            Err(_) => std::thread::sleep(std::time::Duration::from_millis(500)),
        }
    }
    false
}

/// WKWebView has no profile folder (wry ignores the context's on macOS), so each
/// profile gets a data store of its own (macOS 14+; older ones share the default),
/// named by an id kept in the folder. `forget` deletes the folder, so the next sign-in
/// starts from a fresh store.
#[cfg(target_os = "macos")]
fn store_id(profile_dir: &std::path::Path) -> [u8; 16] {
    use sha1::Digest;
    let file = profile_dir.join("store-id");
    if let Ok(saved) = std::fs::read(&file)
        && let Ok(id) = <[u8; 16]>::try_from(saved.as_slice())
    {
        return id;
    }
    let seed = format!("{} {:?} {}", profile_dir.display(), std::time::SystemTime::now(), std::process::id());
    let mut id = [0u8; 16];
    id.copy_from_slice(&sha1::Sha1::digest(seed)[..16]);
    let _ = std::fs::create_dir_all(profile_dir);
    let _ = std::fs::write(&file, id);
    id
}

fn run(site: Site, profile_dir: PathBuf, custom_url: Option<String>) -> anyhow::Result<Outcome> {
    if matches!(site, Site::Discord) {
        return run_token_window(site, profile_dir, DISCORD_TOKEN_SCRIPT, None);
    }
    if matches!(site, Site::ListenBrainz) {
        return run_token_window(site, profile_dir, LISTENBRAINZ_TOKEN_SCRIPT, None);
    }
    if matches!(site, Site::Qobuz | Site::Tidal) {
        return run_token_window(site, profile_dir, crate::rechord_phase2::WEBVIEW_HOOK_SCRIPT, None);
    }
    if matches!(site, Site::Jellyfin) {
        return run_token_window(site, profile_dir, JELLYFIN_TOKEN_SCRIPT, custom_url);
    }
    if matches!(site, Site::Plex) {
        // When launched via the official Plex OAuth PIN URL (`custom_url.is_some()`), NEVER inject
        // `PLEX_TOKEN_SCRIPT` — otherwise WebView2 sees a cached localStorage/header token on first
        // load and exits immediately before the user can complete OAuth consent!
        let script = if custom_url.is_some() { "" } else { PLEX_TOKEN_SCRIPT };
        return run_token_window(site, profile_dir, script, custom_url);
    }
    let mut event_loop = EventLoopBuilder::<()>::with_user_event().build();

    let (win_w, win_h) = site.window_size();
    let window = WindowBuilder::new()
        .with_title(site.title())
        .with_inner_size(tao::dpi::LogicalSize::new(win_w, win_h))
        .build(&event_loop)?;

    let proxy = event_loop.create_proxy();
    #[cfg(target_os = "macos")]
    let store = store_id(&profile_dir);
    let mut context = WebContext::new(Some(profile_dir));
    let builder = WebViewBuilder::new_with_web_context(&mut context);
    #[cfg(target_os = "macos")]
    let builder = {
        use wry::WebViewBuilderExtDarwin;
        // WKWebView's own user agent has no "Version/… Safari/…", so YouTube Music takes it
        // for an unknown browser and shows "not optimized for your browser" instead of the
        // site. Say it's Safari, which is the engine it is.
        builder.with_data_store_identifier(store).with_user_agent(SAFARI_UA)
    };
    // Google binds a sign-in from a browser that offers device-bound sessions to a key
    // only that browser holds (`__Secure-1PSIDRTS`, renewed every 10 minutes), so the
    // copy the app takes stops working after some hours. Without them Google signs in
    // the way it does Firefox and Safari, and the copy lasts.
    let webview = build_in(
        crate::proxy::webview(builder, matches!(site, Site::Google))
            .with_url(site.start())
            .with_on_page_load_handler(move |ev, url| {
                // For Deezer, `start` (`https://www.deezer.com/login`) already starts with `home`
                // (`https://www.deezer.com/`): wait until the flow actually leaves `/login` so a
                // stale `arl` cookie in the WebView profile is never captured prematurely!
                let on_login_gate = matches!(site, Site::Deezer) && url.contains("/login");
                if matches!(ev, PageLoadEvent::Finished) && url.starts_with(site.home()) && !on_login_gate {
                    let _ = proxy.send_event(());
                }
            }),
        &window,
    )?;

    let mut outcome = Outcome::Cancelled;
    // The session cookie isn't always in the store the moment the page lands there:
    // WKWebView hands its cookies over asynchronously, so Spotify's `sp_dc` (set well
    // after the page's own cookies) could miss the first check and the window would
    // sit there looking broken. After landing, the store is asked again for a few
    // seconds before the flow is left alone.
    let mut rechecking: Option<u32> = None;
    event_loop.run_return(|event, _, flow| {
        *flow = ControlFlow::Wait;
        match event {
            Event::UserEvent(()) => match cookies_for(&webview, site.home()) {
                Ok(cookies) => {
                    // Landing there while signed out also fires this; only a signed-in
                    // session has the session cookie (SAPISID, sp_dc).
                    if let Some(c) = cookies.iter().find(|c| c.name() == site.session_cookie()) {
                        outcome = Outcome::Cookie(match site {
                            Site::Spotify | Site::Deezer => c.value().to_owned(),
                            Site::Google => cookies.iter().map(|c| format!("{}={}", c.name(), c.value())).collect::<Vec<_>>().join("; "),
                            // Never reached: token-capture windows branch before this path.
                            Site::Discord | Site::ListenBrainz | Site::Qobuz | Site::Tidal | Site::Jellyfin | Site::Plex => String::new(),
                        });
                        *flow = ControlFlow::Exit;
                    } else {
                        rechecking = Some(0);
                        *flow = ControlFlow::WaitUntil(std::time::Instant::now() + std::time::Duration::from_millis(300));
                    }
                }
                Err(e) => {
                    outcome = Outcome::Failed(format!("could not read cookies: {e}"));
                    *flow = ControlFlow::Exit;
                }
            },
            Event::NewEvents(StartCause::ResumeTimeReached { .. }) => {
                // The store's turn again: the session cookie, or one more wait.
                if let Some(n) = rechecking {
                    match cookies_for(&webview, site.home()) {
                        Ok(cookies) => {
                            if let Some(c) = cookies.iter().find(|c| c.name() == site.session_cookie()) {
                                outcome = Outcome::Cookie(match site {
                                    Site::Spotify | Site::Deezer => c.value().to_owned(),
                                    Site::Google => cookies.iter().map(|c| format!("{}={}", c.name(), c.value())).collect::<Vec<_>>().join("; "),
                                    // Never reached: token-capture windows branch before this path.
                                    Site::Discord | Site::ListenBrainz | Site::Qobuz | Site::Tidal | Site::Jellyfin | Site::Plex => String::new(),
                                });
                                *flow = ControlFlow::Exit;
                            } else if n < 30 {
                                rechecking = Some(n + 1);
                                *flow = ControlFlow::WaitUntil(std::time::Instant::now() + std::time::Duration::from_millis(300));
                            } else {
                                // Still signed out, whatever the page says: the user can
                                // keep trying in the window, or close it.
                                rechecking = None;
                            }
                        }
                        Err(e) => {
                            outcome = Outcome::Failed(format!("could not read cookies: {e}"));
                            *flow = ControlFlow::Exit;
                        }
                    }
                }
            }
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => *flow = ControlFlow::Exit,
            _ => {}
        }
    });
    drop(webview);
    Ok(outcome)
}

/// The token grab, run in the page: Discord takes `localStorage` away from its own
/// window, so a fresh same-origin iframe reads it every two seconds until it's there
/// and posts it to the IPC handler (DiscordLoginScreen's TOKEN_SNIPPET, and the same
/// trick ForkChord's agent shim plays).
const DISCORD_TOKEN_SCRIPT: &str = concat!(
    "(function(){var grab=function(){try{var f=document.createElement('iframe');",
    "f.style.display='none';(document.body||document.documentElement).appendChild(f);",
    "var t=f.contentWindow.localStorage.getItem('token');f.remove();",
    "if(t&&t.length>20){window.ipc.postMessage(t);}}catch(e){}};",
    "grab();window.addEventListener('load',grab);setInterval(grab,2000);})();"
);

/// Reads `current_user.auth_token` from ListenBrainz's `#global-react-props` JSON once
/// signed in (with a fallback to the token input on `/settings/`).
const LISTENBRAINZ_EXTRACT_SCRIPT: &str = concat!(
    "(function(){try{",
    "if(location.hostname!=='listenbrainz.org')return;",
    "var el=document.getElementById('global-react-props');",
    "if(el&&el.textContent){var d=JSON.parse(el.textContent);",
    "var t=d&&d.current_user&&d.current_user.auth_token;",
    "if(typeof t==='string'&&t.length>=20){window.ipc.postMessage(t);return;}}",
    "var inp=document.querySelector('input#auth-token, input[name=\"auth_token\"]');",
    "if(inp&&typeof inp.value==='string'&&inp.value.trim().length>=20){",
    "window.ipc.postMessage(inp.value.trim());}",
    "}catch(e){}})();"
);

const LISTENBRAINZ_TOKEN_SCRIPT: &str = concat!(
    "(function(){var grab=function(){try{",
    "if(location.hostname!=='listenbrainz.org')return;",
    "var el=document.getElementById('global-react-props');",
    "if(el&&el.textContent){var d=JSON.parse(el.textContent);",
    "var t=d&&d.current_user&&d.current_user.auth_token;",
    "if(typeof t==='string'&&t.length>=20){window.ipc.postMessage(t);return;}}",
    "var inp=document.querySelector('input#auth-token, input[name=\"auth_token\"]');",
    "if(inp&&typeof inp.value==='string'&&inp.value.trim().length>=20){",
    "window.ipc.postMessage(inp.value.trim());}",
    "}catch(e){}};",
    "grab();window.addEventListener('DOMContentLoaded',grab);window.addEventListener('load',grab);setInterval(grab,1500);})();"
);

enum TokenEvent {
    Token(String),
    PageLoaded(String),
}

/// Captures Jellyfin web login credentials from `localStorage.jellyfin_credentials` (works with
/// password login, Quick Connect, SSO/OIDC, LDAP, and 2FA on any self-hosted Jellyfin server).
const JELLYFIN_TOKEN_SCRIPT: &str = concat!(
    "(function(){var sent=false;",
    "function emit(obj){if(sent)return;if(obj&&obj.token&&obj.token.length>=16&&obj.userId){sent=true;try{window.ipc.postMessage(JSON.stringify(obj));}catch(e){}}}",
    "function check(){if(sent)return;try{",
    "var raw=window.localStorage.getItem('jellyfin_credentials');",
    "if(raw){var d=JSON.parse(raw);var srvs=(d&&d.Servers)||[];",
    "for(var i=0;i<srvs.length;i++){var s=srvs[i];",
    "if(s&&s.AccessToken&&s.UserId){emit({url:s.ManualAddress||s.LocalAddress||location.origin,token:s.AccessToken,userId:s.UserId,serverName:s.Name||''});return;}}}",
    "}catch(e){}}",
    "var origFetch=window.fetch;if(origFetch){window.fetch=function(){return origFetch.apply(this,arguments).then(function(r){",
    "try{var u=String(arguments[0]&&arguments[0].url||arguments[0]||'');",
    "if(u.indexOf('Authenticate')!==-1&&r.ok){r.clone().json().then(function(j){",
    "if(j&&j.AccessToken&&j.User&&j.User.Id){emit({url:location.origin,token:j.AccessToken,userId:j.User.Id,serverName:'',username:j.User.Name||''});}",
    "}).catch(function(){});}}catch(e){}return r;});};}",
    "check();window.addEventListener('load',check);setInterval(check,900);})();"
);

/// Captures Plex account `myPlexAccessToken` from `app.plex.tv` after native Plex sign-in
/// (monitors `localStorage`, `sessionStorage`, `XMLHttpRequest`, and `window.fetch`).
const PLEX_TOKEN_SCRIPT: &str = concat!(
    "(function(){var sent=false;",
    "function emit(t){if(sent)return;if(typeof t==='string'){t=t.trim().replace(/^\"|\"$/g,'');if(t.length>=16&&t.indexOf(' ')===-1&&t!=='null'&&t!=='undefined'){sent=true;try{window.ipc.postMessage(t);}catch(e){}}}}",
    "function scanStore(st){if(!st)return;try{",
    "var direct=st.getItem('myPlexAccessToken');if(direct){emit(direct);return;}",
    "for(var i=0;i<st.length;i++){var k=st.key(i)||'';var kl=k.toLowerCase();",
    "if(kl.indexOf('plex')!==-1||kl.indexOf('token')!==-1||kl.indexOf('user')!==-1){",
    "var v=st.getItem(k)||'';",
    "if(v.indexOf('authToken')!==-1||v.indexOf('myPlexAccessToken')!==-1){try{var o=JSON.parse(v);if(o&&o.authToken){emit(o.authToken);return;}if(o&&o.myPlexAccessToken){emit(o.myPlexAccessToken);return;}if(o&&o.users&&o.users.length){for(var u=0;u<o.users.length;u++){if(o.users[u]&&o.users[u].authToken){emit(o.users[u].authToken);return;}}}}catch(e){}}",
    "}}",
    "}catch(e){}}",
    "function check(){if(sent)return;scanStore(window.localStorage);scanStore(window.sessionStorage);}",
    "var origSet=XMLHttpRequest.prototype.setRequestHeader;",
    "if(origSet){XMLHttpRequest.prototype.setRequestHeader=function(k,v){try{if(String(k).toLowerCase()==='x-plex-token'&&v)emit(String(v));}catch(e){}return origSet.apply(this,arguments);};}",
    "var origFetch=window.fetch;",
    "if(origFetch){window.fetch=function(input,init){try{",
    "var hdrs=init&&init.headers;",
    "if(hdrs){if(typeof hdrs.get==='function'){var ft=hdrs.get('X-Plex-Token')||hdrs.get('x-plex-token');if(ft)emit(ft);}else if(Array.isArray(hdrs)){for(var j=0;j<hdrs.length;j++){if(String(hdrs[j][0]).toLowerCase()==='x-plex-token')emit(String(hdrs[j][1]));}}else{for(var hk in hdrs){if(hk.toLowerCase()==='x-plex-token')emit(String(hdrs[hk]));}}}",
    "var url=(typeof input==='string')?input:(input&&input.url||'');",
    "var m=url.match(/[?&]X-Plex-Token=([^&]+)/i);if(m&&m[1])emit(decodeURIComponent(m[1]));",
    "}catch(e){}return origFetch.apply(this,arguments);};}",
    "check();window.addEventListener('load',check);setInterval(check,850);})();"
);

/// Token-capture login window (Discord, ListenBrainz, Qobuz, TIDAL, Jellyfin, Plex): injects `script`
/// and waits until the signed-in page posts the account token/payload over the webview's IPC channel.
fn run_token_window(site: Site, profile_dir: PathBuf, script: &str, custom_url: Option<String>) -> anyhow::Result<Outcome> {
    let mut event_loop = EventLoopBuilder::<TokenEvent>::with_user_event().build();
    let (win_w, win_h) = site.window_size();
    let mut wb = WindowBuilder::new()
        .with_title(site.title())
        .with_inner_size(tao::dpi::LogicalSize::new(win_w, win_h));
    if matches!(site, Site::Qobuz | Site::Jellyfin | Site::Plex) {
        wb = wb.with_min_inner_size(tao::dpi::LogicalSize::new(1024.0, 680.0));
    }
    let window = wb.build(&event_loop)?;
    let ipc_proxy = event_loop.create_proxy();
    let page_proxy = event_loop.create_proxy();
    #[cfg(target_os = "macos")]
    let store = store_id(&profile_dir);
    let mut context = WebContext::new(Some(profile_dir));
    let builder = WebViewBuilder::new_with_web_context(&mut context);
    #[cfg(target_os = "macos")]
    let builder = {
        use wry::WebViewBuilderExtDarwin;
        builder.with_data_store_identifier(store)
    };
    let webview = build_in(
        crate::proxy::webview(builder, false)
            .with_ipc_handler(move |req| {
                let raw = req.body().trim();
                let token = if matches!(site, Site::Qobuz | Site::Tidal | Site::Jellyfin) {
                    raw
                } else {
                    raw.trim_matches('"')
                };
                let valid = if matches!(site, Site::Qobuz | Site::Tidal | Site::Jellyfin) {
                    token.len() >= 20 && token.bytes().all(|b| (0x20..=0x7E).contains(&b))
                } else if matches!(site, Site::Plex) {
                    token.len() >= 16 && token.bytes().all(|b| b.is_ascii_graphic())
                } else {
                    token.len() >= 20 && token.bytes().all(|b| b.is_ascii_graphic())
                };
                if valid {
                    let _ = ipc_proxy.send_event(TokenEvent::Token(token.to_owned()));
                }
            })
            .with_on_page_load_handler(move |ev, url| {
                if matches!(ev, PageLoadEvent::Finished) {
                    let _ = page_proxy.send_event(TokenEvent::PageLoaded(url));
                }
            })
            .with_initialization_script(script)
            .with_url(custom_url.as_deref().unwrap_or_else(|| site.start())),
        &window,
    )?;

    let mut outcome = Outcome::Cancelled;
    let mut saw_mb_login = false;
    event_loop.run_return(|event, _, flow| {
        *flow = ControlFlow::Wait;
        match event {
            Event::UserEvent(TokenEvent::Token(token)) => {
                outcome = Outcome::Token(token);
                *flow = ControlFlow::Exit;
            }
            Event::UserEvent(TokenEvent::PageLoaded(url)) if matches!(site, Site::ListenBrainz) => {
                let base = url.split(['?', '#']).next().unwrap_or(&url);
                log::info!("listenbrainz login: loaded {base}");
                if base.starts_with("https://metabrainz.org/login") {
                    saw_mb_login = true;
                } else if saw_mb_login
                    && (base == "https://metabrainz.org/" || base == "https://metabrainz.org" || base == "https://metabrainz.org/profile")
                {
                    // MetaBrainz's React login form drops `?next=` and lands on its homepage
                    // once signed in; resume ListenBrainz's OAuth flow now that the session exists.
                    saw_mb_login = false;
                    let _ = webview.load_url(site.start());
                } else if base.starts_with("https://listenbrainz.org/") {
                    let _ = webview.evaluate_script(LISTENBRAINZ_EXTRACT_SCRIPT);
                }
            }
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => *flow = ControlFlow::Exit,
            _ => {}
        }
    });
    drop(webview);
    Ok(outcome)
}

#[cfg(test)]
mod tests {
    use super::domain_matches;

    #[test]
    fn only_known_window_errors_reach_the_log_and_in_our_words() {
        let long = "x".repeat(5000);
        let mut stderr = format!(
            "GStreamer element autoaudiosink not found. Please install it\n\n\
            (WebKitWebProcess:6120): GLib-GObject-CRITICAL **: 22:29:05.005: invalid (NULL) pointer instance\n\
            (WebKitWebProcess:6121): GLib-GObject-CRITICAL **: 22:29:05.006: SAPISID=secret\n\
            {long}GStreamer element secret not found\n\
            GStreamer element pulsesink not found\n\
            GStreamer element 0123456789abcdef0123456789abcdef not found\n\
            Cookie: SAPISID=secret; SID=secret\n\
            (x:1): SAPISID=secret-WARNING **: token\n\
            (secret:1): GLib-WARNING **: token\n\
            (WebKitWebProcess:1): secret-WARNING **: token\n\
            GStreamer element autoaudiosink not found. Please install it\n"
        )
        .into_bytes();
        stderr.extend_from_slice(b"\xff\xfe SID=\xc3 secret\n");
        stderr.extend_from_slice(b"Failed to create GBM buffer of size 480x720: Invalid argument");
        let mut logged = Vec::new();
        super::watch_stderr(&stderr[..], |m| logged.push(m.to_owned()));
        assert_eq!(
            logged,
            [
                "GStreamer element autoaudiosink not found: a GStreamer plugins package is missing (autoaudiosink is in gst-plugins-good)",
                "WebKitWebProcess: GLib-GObject CRITICAL (what it said isn't shown)",
                "GStreamer element pulsesink not found: a GStreamer plugins package is missing (autoaudiosink is in gst-plugins-good)",
                "GStreamer element (name not shown) not found: a GStreamer plugins package is missing (autoaudiosink is in gst-plugins-good)",
                "WebKit couldn't create a GBM buffer; WEBKIT_DISABLE_DMABUF_RENDERER=1 may help",
                "6 other line(s) not shown: they can quote the page's addresses, cookies or account",
            ]
        );
        let mut none = Vec::new();
        super::watch_stderr(&b""[..], |m| none.push(m.to_owned()));
        assert!(none.is_empty());
    }

    #[test]
    fn parent_domain_cookies_go_to_subdomains() {
        assert!(domain_matches("music.youtube.com", ".youtube.com"));
        assert!(domain_matches("music.youtube.com", "youtube.com"));
        assert!(domain_matches("music.youtube.com", "music.youtube.com"));
        assert!(!domain_matches("music.youtube.com", "accounts.google.com"));
        assert!(!domain_matches("music.youtube.com", "tube.com"));
        assert!(!domain_matches("evilyoutube.com", ".youtube.com"));
    }
}
