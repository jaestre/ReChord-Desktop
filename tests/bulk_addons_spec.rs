use std::io::{Read, Write};
use std::net::TcpListener;
use std::thread;

use rechord_pc::addons::{normalize_addon_base_url, AddonKind, AddonRegistry, MAX_BULK_ADDON_URLS};
use rechord_pc::storage::secure_vault::SecureSecrets;

fn spawn_mock_addon_server(routes: Vec<(&'static str, u16, &'static str)>, max_reqs: usize) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock addon server");
    let addr = listener.local_addr().unwrap();
    thread::spawn(move || {
        for _ in 0..max_reqs {
            let Ok((mut stream, _)) = listener.accept() else { break };
            let mut buf = [0u8; 2048];
            let n = stream.read(&mut buf).unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]);
            let first_line = req.lines().next().unwrap_or("");
            let path = first_line.split_whitespace().nth(1).unwrap_or("/");

            let (code, body) = routes
                .iter()
                .find(|(prefix, _, _)| path.starts_with(prefix))
                .map(|(_, c, b)| (*c, *b))
                .unwrap_or((404, r#"{"error":"not found"}"#));
            let status_txt = if code == 200 { "OK" } else { "Not Found" };
            let _ = write!(
                stream,
                "HTTP/1.1 {code} {status_txt}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
        }
    });
    format!("http://{addr}")
}

#[test]
fn bulk_json_array_and_bundle_detect_multiple_addons_in_order_and_skip_duplicates() {
    let mut reg = AddonRegistry::default_with_lrclib();
    let mut vault = SecureSecrets::default();

    let bundle = r#"{
        "addons": [
            {"id": "hi.one", "name": "Alpha FLAC", "version": "1.2", "resources": ["search", "stream"], "url": "https://alpha.example.com/manifest.json"},
            {"id": "hi.two", "name": "Beta Studio", "version": "2.0", "resources": ["search"], "url": "https://beta.example.com", "allowDownloads": 0},
            {"id": "lyr.three", "name": "Gamma Lyrics", "version": "1.0", "resources": ["lyrics"], "url": "https://gamma.example.com/api"},
            {"id": "hi.one.dup", "name": "Alpha Duplicate", "version": "1.2", "url": "https://alpha.example.com/"}
        ]
    }"#;

    let rep = reg
        .install_bulk_manifest_json(&mut vault, bundle, None, "")
        .expect("parse bulk bundle");
    assert_eq!(rep.added_names, vec!["Alpha FLAC", "Beta Studio", "Gamma Lyrics"]);
    assert_eq!(rep.skipped_duplicates, 1);
    assert!(rep.failures.is_empty());

    // Also test a plain JSON array `[...]` of 2 additional add-ons
    let array_json = r#"[
        {"id": "hi.four", "name": "Delta Master", "version": "3.1", "url": "https://delta.example.com"},
        {"id": "hi.two.dup", "name": "Beta Dup", "url": "https://beta.example.com/manifest.json"}
    ]"#;
    let rep2 = reg
        .install_bulk_manifest_json(&mut vault, array_json, None, "")
        .expect("parse json array");
    assert_eq!(rep2.added_names, vec!["Delta Master"]);
    assert_eq!(rep2.skipped_duplicates, 1);

    let ordered = reg.ordered_audio_addon_base_urls(&vault, "", "");
    assert_eq!(
        ordered,
        vec![
            "https://alpha.example.com".to_string(),
            "https://beta.example.com".to_string(),
            "https://delta.example.com".to_string(),
        ],
        "Bulk import must preserve exact top-to-bottom order across multiple add-ons"
    );

    let alpha = reg.addons.iter().find(|a| a.id == "hi.one").unwrap();
    let beta = reg.addons.iter().find(|a| a.id == "hi.two").unwrap();
    let gamma = reg.addons.iter().find(|a| a.id == "lyr.three").unwrap();
    assert!(alpha.allow_downloads, "Absent allowDownloads must default to true like Android");
    assert!(!beta.allow_downloads, "allowDownloads: 0 must disable downloads");
    assert_eq!(gamma.kind, AddonKind::LyricsProvider);
}

#[test]
fn bulk_urls_detect_root_manifest_and_manifestless_search_servers_and_cap_50() {
    let srv_a = spawn_mock_addon_server(
        vec![(
            "/manifest.json",
            200,
            r#"{"id":"srv.a","name":"Server A Lossless","version":"1.0","resources":["search","stream"]}"#,
        )],
        2,
    );
    let srv_b = spawn_mock_addon_server(
        vec![(
            "/manifest.json",
            200,
            r#"{"id":"srv.b","name":"Server B HiRes","version":"1.1","resources":["search","stream"]}"#,
        )],
        2,
    );
    // Server C has NO /manifest.json (404), only a working /search endpoint!
    let srv_c = spawn_mock_addon_server(
        vec![(
            "/search",
            200,
            r#"{"tracks":[{"id":"1","title":"Love","artist":"Test"}]}"#,
        )],
        4,
    );
    // Server D returns HTML instead of JSON
    let srv_d = spawn_mock_addon_server(vec![("/", 200, "<html>not an addon</html>")], 4);

    let pasted = format!(
        "# Bulk audiophile add-on list\n\
         {srv_a}\n\
         {srv_b}/manifest.json\n\
         {srv_b}/\n\
         {srv_c}\n\
         {srv_d}\n"
    );

    let mut reg = AddonRegistry::default_with_lrclib();
    let mut vault = SecureSecrets::default();
    let rep = reg.install_bulk_urls(&mut vault, &pasted, "");

    assert_eq!(
        rep.added_names.len(),
        3,
        "Servers A, B, and manifest-less C must all be detected: {rep:?}"
    );
    assert_eq!(rep.added_names[0], "Server A Lossless");
    assert_eq!(rep.added_names[1], "Server B HiRes");
    assert_eq!(rep.skipped_duplicates, 1);
    assert_eq!(rep.failures.len(), 1);

    let urls = reg.ordered_audio_addon_base_urls(&vault, "", "");
    assert_eq!(
        urls,
        vec![
            normalize_addon_base_url(&srv_a),
            normalize_addon_base_url(&srv_b),
            normalize_addon_base_url(&srv_c),
        ]
    );

    // Verify > 50 URLs guard matches Android's BulkSourceImportDialog
    let too_many: String = (0..=MAX_BULK_ADDON_URLS)
        .map(|i| format!("https://addon-{i}.example.com"))
        .collect::<Vec<_>>()
        .join("\n");
    let over_rep = reg.install_bulk_urls(&mut vault, &too_many, "");
    assert!(over_rep.added_names.is_empty() && over_rep.failures.len() == 1);
}
