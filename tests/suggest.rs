//! Needs the data files in `data/` (or in the folder named by BRXTRANSLIT_DATA); without them the tests are skipped.

use brxtranslit::Engine;
use std::ffi::{CStr, CString};

fn folder() -> Option<String> {
    let dir = std::env::var("BRXTRANSLIT_DATA").unwrap_or_else(|_| concat!(env!("CARGO_MANIFEST_DIR"), "/data").into());
    let there = std::path::Path::new(&dir).join("translit.hfstol").exists();
    if !there {
        eprintln!("skipped: no data files in {dir}");
    }
    there.then_some(dir)
}

#[test]
fn bodo_and_english_mode() {
    let Some(dir) = folder() else { return };
    let e = Engine::open(dir).unwrap();
    let s = e.suggest("mwihur", None);
    assert_eq!(s.bar[..2], ["मैहुर", "mwihur"]);
    assert!(s.known);
    assert!(s.bar.len() <= 5);
    assert_eq!(e.suggest("angni", None).bar[0], "आंनि");
    assert_eq!(e.suggest("a", None).bar[..3], ["आ", "a", "ा"]);
    assert_eq!(e.suggest("12mwihur", None).bar[0], "12मैहुर");
    let s = e.suggest_english("Mwihur", None);
    assert_eq!(s.bar[0], "Mwihur");
    assert!(s.bar.contains(&"मैहुर".to_string()));
}

#[test]
fn any_input_is_safe() {
    let Some(dir) = folder() else { return };
    let e = Engine::open(dir).unwrap();
    for w in ["", " ", "'", "ʼ", "123", "é", "x9y", "मैहुर", "ab\u{1F600}cdefgh", "wi", "....", "ng", "aaaaaaaaaaaaaaaaaaaa", "ngngngngngng"] {
        for prev in [None, Some(""), Some("आं"), Some("\t")] {
            assert!(!e.suggest(w, prev).bar.is_empty());
            assert!(!e.suggest_english(w, prev).bar.is_empty());
        }
    }
}

#[test]
fn wrong_files_give_an_error() {
    assert!(Engine::open("no such folder").is_err());
    assert!(Engine::from_bytes(vec![1, 2, 3], "{}", "{}", vec![]).is_err());
    let rt = r#"{"part":{},"affixes":[],"words":[],"zones":{}}"#;
    assert!(Engine::from_bytes(vec![0; 60], rt, "{}", vec![]).is_err());
    assert!(Engine::from_bytes(b"HFST\0".to_vec(), rt, "{\"a\":", b"BDC1".to_vec()).is_err());
}

#[allow(improper_ctypes)] // the engine is only passed around as a pointer
extern "C" {
    fn brx_open(folder: *const std::ffi::c_char) -> *mut Engine;
    fn brx_suggest(e: *const Engine, typed: *const std::ffi::c_char, prev: *const std::ffi::c_char, english: i32) -> *mut std::ffi::c_char;
    fn brx_free_text(t: *mut std::ffi::c_char);
    fn brx_close(e: *mut Engine);
}

#[test]
fn c_functions() {
    let Some(dir) = folder() else { return };
    let (dir, word) = (CString::new(dir).unwrap(), CString::new("mwihur").unwrap());
    unsafe {
        let e = brx_open(dir.as_ptr());
        assert!(!e.is_null());
        let t = brx_suggest(e, word.as_ptr(), std::ptr::null(), 0);
        assert!(CStr::from_ptr(t).to_str().unwrap().starts_with("मैहुर\nmwihur\n"));
        brx_free_text(t);
        assert!(brx_suggest(e, std::ptr::null(), std::ptr::null(), 0).is_null());
        brx_close(e);
        assert!(brx_open(std::ptr::null()).is_null());
    }
}
