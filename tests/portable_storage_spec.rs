use std::fs;
use std::path::PathBuf;

use rechord_pc::storage::persistence::{
    detect_portable_data_candidate, is_macos_app_translocated_path, locate_macos_app_bundle,
    resolve_storage_for_exe, PortableStorageStatus,
};

fn unique_temp_sandbox(tag: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!(
        "rechord_portable_spec_{tag}_{}_{nanos}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create temp sandbox");
    dir
}

#[test]
fn standard_mode_when_no_portable_marker_exists() {
    let box_dir = unique_temp_sandbox("standard");
    let bin_dir = box_dir.join("bin");
    let std_dir = box_dir.join("appdata").join("ReChordPC");
    fs::create_dir_all(&bin_dir).unwrap();
    let exe = bin_dir.join("rechord.exe");
    fs::write(&exe, b"bin").unwrap();

    assert_eq!(detect_portable_data_candidate(&exe), None);
    let status = resolve_storage_for_exe(&exe, None, &std_dir);
    assert_eq!(status, PortableStorageStatus::Standard(std_dir.clone()));
    assert!(std_dir.join("peq_presets").is_dir());
    assert!(std_dir.join("cache").is_dir());

    let _ = fs::remove_dir_all(&box_dir);
}

#[test]
fn standalone_binary_portable_txt_uses_sibling_data_dir() {
    let box_dir = unique_temp_sandbox("win_portable");
    let usb_dir = box_dir.join("USB_ReChord");
    let std_dir = box_dir.join("appdata").join("ReChordPC");
    fs::create_dir_all(&usb_dir).unwrap();

    let exe = usb_dir.join("rechord.exe");
    fs::write(&exe, b"bin").unwrap();
    fs::write(usb_dir.join("portable.txt"), b"portable").unwrap();

    let status = resolve_storage_for_exe(&exe, None, &std_dir);
    let expected_data = usb_dir.join("data");
    assert_eq!(status, PortableStorageStatus::PortableActive(expected_data.clone()));
    assert!(status.is_portable_active());
    assert!(!status.is_translocated());
    assert!(expected_data.join("peq_presets").is_dir());
    assert!(expected_data.join("cache").is_dir());
    assert!(!std_dir.exists(), "standard profile dir must stay untouched in portable mode");

    let _ = fs::remove_dir_all(&box_dir);
}

#[test]
fn macos_app_bundle_supports_embedded_and_sibling_portable_txt() {
    let box_dir = unique_temp_sandbox("mac_bundle");
    let folder = box_dir.join("PortableMac");
    let std_dir = box_dir.join("Library").join("Application Support").join("ReChordPC");
    let app = folder.join("ReChord.app");
    let macos_dir = app.join("Contents").join("MacOS");
    let res_dir = app.join("Contents").join("Resources");
    fs::create_dir_all(&macos_dir).unwrap();
    fs::create_dir_all(&res_dir).unwrap();

    let exe = macos_dir.join("rechord");
    fs::write(&exe, b"macho").unwrap();
    assert_eq!(locate_macos_app_bundle(&exe), Some(app.clone()));

    // 1. Sealed Contents/Resources/portable.txt (created by `macos/bundle.sh ... portable`)
    let bundled_marker = res_dir.join("portable.txt");
    fs::write(&bundled_marker, b"portable").unwrap();
    let expected_data = folder.join("data");
    let status = resolve_storage_for_exe(&exe, None, &std_dir);
    assert_eq!(status, PortableStorageStatus::PortableActive(expected_data.clone()));
    assert!(expected_data.join("peq_presets").is_dir());

    // 2. External portable.txt placed beside ReChord.app (preserves Developer ID signature)
    fs::remove_file(&bundled_marker).unwrap();
    fs::write(folder.join("portable.txt"), b"portable").unwrap();
    let status_ext = resolve_storage_for_exe(&exe, None, &std_dir);
    assert_eq!(status_ext, PortableStorageStatus::PortableActive(expected_data));

    let _ = fs::remove_dir_all(&box_dir);
}

#[test]
fn macos_app_translocation_guard_falls_back_cleanly_without_writing_to_mount() {
    let box_dir = unique_temp_sandbox("translocated");
    let std_dir = box_dir.join("Library").join("Application Support").join("ReChordPC");

    // Simulate Gatekeeper's randomized read-only AppTranslocation mount path
    let translocated_d = box_dir
        .join("private")
        .join("var")
        .join("folders")
        .join("zz")
        .join("T")
        .join("AppTranslocation")
        .join("9B4E2D10-77BC-4C9A-9D40-123456789ABC")
        .join("d");
    let app = translocated_d.join("ReChord.app");
    let macos_dir = app.join("Contents").join("MacOS");
    let res_dir = app.join("Contents").join("Resources");
    fs::create_dir_all(&macos_dir).unwrap();
    fs::create_dir_all(&res_dir).unwrap();

    let exe = macos_dir.join("rechord");
    fs::write(&exe, b"macho").unwrap();
    fs::write(res_dir.join("portable.txt"), b"portable").unwrap();

    assert!(is_macos_app_translocated_path(&exe));
    assert!(is_macos_app_translocated_path(&PathBuf::from(
        "/private/var/folders/xy/123/T/AppTranslocation/ABCD/d/ReChord.app/Contents/MacOS/rechord"
    )));

    let status = resolve_storage_for_exe(&exe, Some(&exe), &std_dir);
    assert!(status.is_translocated());
    assert!(!status.is_portable_active());
    assert_eq!(status.active_dir(), std_dir.as_path());
    assert!(status.fallback_warning().unwrap_or_default().contains("App Translocation"));
    assert!(
        !translocated_d.join("data").exists(),
        "must never attempt to create data/ inside a read-only AppTranslocation mount"
    );
    assert!(std_dir.join("peq_presets").is_dir());
    assert!(std_dir.join("cache").is_dir());

    let _ = fs::remove_dir_all(&box_dir);
}
