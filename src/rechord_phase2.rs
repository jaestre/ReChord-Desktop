//! ReChord-on-BitChord 4.0.0 Phase 2 Module.
//!
//! Bridges ReChord's native streaming providers (Qobuz, TIDAL PKCE, Deezer) and
//! standardized FLAC download pipeline into BitChord 4.0.0's `src/login.rs`
//! (child-process `wry` WebView2), `src/vault.rs`, `src/hires.rs`, and `src/downloads.rs`.

use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StreamingAddonProvider {
    Qobuz,
    Tidal,
    Deezer,
}

impl StreamingAddonProvider {
    pub const ALL: [Self; 3] = [Self::Qobuz, Self::Tidal, Self::Deezer];

    pub fn id(self) -> &'static str {
        match self {
            Self::Qobuz => "qobuz",
            Self::Tidal => "tidal",
            Self::Deezer => "deezer",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Qobuz => "Qobuz",
            Self::Tidal => "TIDAL",
            Self::Deezer => "Deezer",
        }
    }

    pub fn login_url(self) -> &'static str {
        match self {
            Self::Qobuz => "https://play.qobuz.com/login",
            Self::Tidal => "https://listen.tidal.com/",
            Self::Deezer => "https://www.deezer.com/login",
        }
    }

    pub fn session_cookie_name(self) -> &'static str {
        match self {
            Self::Qobuz => "user_auth_token",
            Self::Tidal => "",
            Self::Deezer => "arl",
        }
    }

    pub fn supports_24bit_hires(self) -> bool {
        matches!(self, Self::Qobuz | Self::Tidal)
    }

    pub fn quality_ladder(self, strict_lossless: bool) -> &'static [&'static str] {
        match (self, strict_lossless) {
            (Self::Qobuz, true) => &["27", "7", "6"],
            (Self::Qobuz, false) => &["27", "7", "6", "5"],
            (Self::Tidal, true) => &["HI_RES_LOSSLESS", "LOSSLESS"],
            (Self::Tidal, false) => &["HI_RES_LOSSLESS", "LOSSLESS", "HIGH", "LOW"],
            (Self::Deezer, true) => &["FLAC"],
            (Self::Deezer, false) => &["FLAC", "MP3_320", "MP3_128"],
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StreamingAddonSession {
    pub provider: StreamingAddonProvider,
    pub credential: String,
    pub refresh_token: String,
    pub user_label: String,
    pub country_code: String,
    pub can_stream_lossless: bool,
    pub can_download_flac: bool,
}

/// Standardized filename stem shared across all streaming sites in ReChord:
/// `{artist_name} - {track_title}{track_explicit}` where explicit is `" (Explicit)"`.
pub fn format_streaming_flac_stem(artist: &str, title: &str, explicit: bool) -> String {
    let clean = |s: &str| -> String {
        let mapped: String = s
            .chars()
            .map(|ch| {
                if matches!(ch, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') || ch.is_control() {
                    ' '
                } else {
                    ch
                }
            })
            .collect();
        let trimmed = mapped.split_whitespace().collect::<Vec<_>>().join(" ");
        if trimmed.is_empty() {
            "Unknown Track".to_string()
        } else {
            trimmed
        }
    };
    let a = clean(artist);
    let t = clean(title);
    let exp = if explicit { " (Explicit)" } else { "" };
    format!("{a} - {t}{exp}")
}

pub fn build_flac_download_path(
    downloads_dir: &Path,
    artist: &str,
    title: &str,
    explicit: bool,
) -> PathBuf {
    let stem = format_streaming_flac_stem(artist, title, explicit);
    downloads_dir.join(format!("{stem}.flac"))
}

/// Builds FFmpeg arguments for lossless/24-bit FLAC muxing with optional cover art
/// and Vorbis `LYRICS` metadata. Uses `-c:a copy` when `audio_copy` is true.
pub fn build_ffmpeg_flac_mux_args(
    input_audio: &Path,
    output_flac: &Path,
    cover_image: Option<&Path>,
    lyrics_lrc: Option<&str>,
    audio_copy: bool,
    artist: &str,
    title: &str,
    album: &str,
) -> Vec<String> {
    let mut args = vec![
        "-y".to_string(),
        "-hide_banner".to_string(),
        "-loglevel".to_string(),
        "error".to_string(),
        "-i".to_string(),
        input_audio.to_string_lossy().to_string(),
    ];
    if let Some(cover) = cover_image {
        args.push("-i".to_string());
        args.push(cover.to_string_lossy().to_string());
    }
    args.extend(["-map".to_string(), "0:a:0".to_string()]);
    if cover_image.is_some() {
        args.extend([
            "-map".to_string(),
            "1:v:0".to_string(),
            "-c:v".to_string(),
            "copy".to_string(),
            "-disposition:v:0".to_string(),
            "attached_pic".to_string(),
        ]);
    }
    args.extend([
        "-c:a".to_string(),
        if audio_copy { "copy".to_string() } else { "flac".to_string() },
        "-f".to_string(),
        "flac".to_string(),
        "-metadata".to_string(),
        format!("ARTIST={artist}"),
        "-metadata".to_string(),
        format!("TITLE={title}"),
        "-metadata".to_string(),
        format!("ALBUM={album}"),
    ]);
    if let Some(lrc) = lyrics_lrc.map(str::trim).filter(|s| !s.is_empty()) {
        args.push("-metadata".to_string());
        args.push(format!("LYRICS={lrc}"));
    }
    args.push(output_flac.to_string_lossy().to_string());
    args
}

/// WebView2 IPC initialization script for capturing Qobuz `X-User-Auth-Token` and
/// TIDAL PKCE `access_token` / `refresh_token` inside BitChord's `src/login.rs` child process.
pub const WEBVIEW_HOOK_SCRIPT: &str = r#"(function(){
  try {
    if (window.__bitchordRechordHooked) return;
    window.__bitchordRechordHooked = true;
    function emitQobuz(tok, appId) {
      if (tok && String(tok).length >= 16 && window.ipc) {
        window.ipc.postMessage(JSON.stringify({ kind: 'qobuz_token', token: String(tok), app_id: String(appId || window.__rcQApp || '') }));
      }
    }
    var origFetch = window.fetch;
    if (origFetch) {
      window.fetch = function(input, init) {
        try {
          var h = init && init.headers;
          if (h) {
            var qTok = h['X-User-Auth-Token'] || h['x-user-auth-token'] || (h.get && h.get('X-User-Auth-Token'));
            var qApp = h['X-App-Id'] || h['x-app-id'] || (h.get && h.get('X-App-Id'));
            if (qApp) window.__rcQApp = String(qApp);
            if (qTok) emitQobuz(qTok, qApp);
            var reqUrl = String((typeof input === 'string' ? input : (input && input.url)) || '');
            var auth = h['Authorization'] || h['authorization'] || (h.get && h.get('Authorization'));
            if (auth && String(auth).toLowerCase().indexOf('bearer ') === 0) {
              var bTok = String(auth).slice(7).trim();
              if (bTok.length >= 40) window.__rcTidalLastBearer = bTok;
              // Never emit guest bearers! Only emit a bearer seen on a real signed-in user endpoint
              if (reqUrl.indexOf('/v1/users/') !== -1 && bTok.length >= 40 && window.ipc && !window.__rcTidalSent) {
                window.__rcTidalSent = true;
                window.ipc.postMessage(JSON.stringify({ kind: 'tidal_bearer', token: bTok }));
              }
            }
          }
        } catch (_) {}
        var reqBodyStr = '';
        try {
          if (init && init.body) {
            reqBodyStr = typeof init.body === 'string' ? init.body : (init.body.toString ? init.body.toString() : '');
          }
        } catch (_) {}
        return origFetch.apply(this, arguments).then(function(res) {
          try {
            var url = String((typeof input === 'string' ? input : (input && input.url)) || '');
            if (url.indexOf('auth.tidal.com/v1/oauth2/token') !== -1 && res.ok) {
              var cid = '';
              try {
                var m = reqBodyStr.match(/client_id=([^&]+)/);
                if (m && m[1]) cid = decodeURIComponent(m[1]);
              } catch (_) {}
              res.clone().text().then(function(txt) {
                if (txt && txt.indexOf('access_token') !== -1 && window.ipc) {
                  window.__rcTidalSent = true;
                  window.ipc.postMessage(JSON.stringify({ kind: 'tidal_oauth', client_id: cid, body: txt }));
                }
              }).catch(function(){});
            }
            if (url.indexOf('/api.json/0.2/user/login') !== -1 && res.ok) {
              res.clone().json().then(function(j) {
                if (j && j.user_auth_token) emitQobuz(j.user_auth_token, window.__rcQApp || '');
              }).catch(function(){});
            }
          } catch (_) {}
          return res;
        });
      };
    }
    var origSetHeader = XMLHttpRequest.prototype.setRequestHeader;
    if (origSetHeader) {
      XMLHttpRequest.prototype.setRequestHeader = function(k, v) {
        try {
          var kl = String(k || '').toLowerCase();
          if (kl === 'x-app-id' && v) window.__rcQApp = String(v);
          if (kl === 'x-user-auth-token' && v) emitQobuz(v, window.__rcQApp || '');
        } catch (_) {}
        return origSetHeader.apply(this, arguments);
      };
    }
    function scanQobuzStorage() {
      try {
        if (location.hostname.indexOf('qobuz.com') === -1) return;
        var stores = [window.localStorage, window.sessionStorage];
        for (var s = 0; s < stores.length; s++) {
          var st = stores[s];
          if (!st) continue;
          for (var i = 0; i < st.length; i++) {
            var k = st.key(i) || '';
            var v = st.getItem(k) || '';
            var kl = k.toLowerCase();
            if ((kl === 'user_auth_token' || kl === 'qobuz_token') && v.length >= 16) {
              emitQobuz(v, window.__rcQApp || '');
              return;
            }
            if (v.indexOf('user_auth_token') !== -1) {
              try {
                var o = JSON.parse(v);
                var t = o.user_auth_token || (o.user && o.user.user_auth_token) || (o.auth && o.auth.user_auth_token) || '';
                if (typeof t === 'string' && t.length >= 16) {
                  emitQobuz(t, window.__rcQApp || '');
                  return;
                }
              } catch (_) {}
            }
          }
        }
      } catch (_) {}
    }
    setInterval(scanQobuzStorage, 1200);
  } catch (_) {}
})();"#;
