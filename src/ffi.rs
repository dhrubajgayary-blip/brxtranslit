//! C functions, for keyboards in other languages (see `include/brxtranslit.h`) and for the browser.

use crate::Engine;
use std::ffi::{c_char, c_int, CStr, CString};
use std::ptr::null_mut;

unsafe fn text<'a>(p: *const c_char) -> Option<&'a str> {
    if p.is_null() {
        return None;
    }
    CStr::from_ptr(p).to_str().ok()
}

/// Load the engine from a folder. NULL if it fails.
///
/// # Safety
/// `folder` is NULL or a zero-terminated UTF-8 string.
#[no_mangle]
pub unsafe extern "C" fn brx_open(folder: *const c_char) -> *mut Engine {
    let engine = text(folder).and_then(|f| Engine::open(f).ok());
    engine.map_or(null_mut(), |e| Box::into_raw(Box::new(e)))
}

/// The bar for a typed word, one suggestion per line; free it with `brx_free_text`. NULL if the input is not UTF-8.
/// `prev` = the word before in Devanagari, or NULL. `english` = 1 for English mode.
///
/// # Safety
/// `engine` comes from `brx_open` or `brx_load` and is not closed yet; the strings are zero-terminated or NULL.
#[no_mangle]
pub unsafe extern "C" fn brx_suggest(engine: *const Engine, typed: *const c_char, prev: *const c_char, english: c_int) -> *mut c_char {
    let (Some(engine), Some(typed)) = (engine.as_ref(), text(typed)) else { return null_mut() };
    let s = if english != 0 { engine.suggest_english(typed, text(prev)) } else { engine.suggest(typed, text(prev)) };
    CString::new(s.bar.join("\n")).map_or(null_mut(), CString::into_raw)
}

/// The engine's own answer before the bar is put together, for a keyboard that builds its own bar. One item per line:
/// four digits (0 or 1: the first spelling is only a guess, is an exact word of the list, slot 3 is worth keeping,
/// the first spelling is a known word), the first spelling with its ending written apart (may be empty), then the
/// spellings, with the typed word second. `light` = 1 for the shorter English mode search. Free it with
/// `brx_free_text`. NULL if the input is not UTF-8.
///
/// # Safety
/// As for `brx_suggest`.
#[no_mangle]
pub unsafe extern "C" fn brx_slots(engine: *const Engine, typed: *const c_char, prev: *const c_char, light: c_int) -> *mut c_char {
    let (Some(engine), Some(typed)) = (engine.as_ref(), text(typed)) else { return null_mut() };
    let s = engine.slots(typed.trim(), text(prev), light != 0);
    let flags: String = [s.weak, s.exact, s.keep_third, s.attested].iter().map(|&f| if f { '1' } else { '0' }).collect();
    CString::new(format!("{flags}\n{}\n{}", s.apart, s.slots.join("\n"))).map_or(null_mut(), CString::into_raw)
}

/// # Safety
/// `text` is NULL or comes from `brx_suggest` or `brx_slots`, and is freed once.
#[no_mangle]
pub unsafe extern "C" fn brx_free_text(text: *mut c_char) {
    if !text.is_null() {
        drop(CString::from_raw(text));
    }
}

/// # Safety
/// `engine` is NULL or comes from `brx_open` or `brx_load`, and is closed once.
#[no_mangle]
pub unsafe extern "C" fn brx_close(engine: *mut Engine) {
    if !engine.is_null() {
        drop(Box::from_raw(engine));
    }
}

/// Room for `len` bytes, to pass a file or a string in from the browser.
#[no_mangle]
pub extern "C" fn brx_alloc(len: usize) -> *mut u8 {
    Box::into_raw(vec![0u8; len].into_boxed_slice()) as *mut u8
}

/// # Safety
/// `p` comes from `brx_alloc(len)` with the same `len`, and is freed once.
#[no_mangle]
pub unsafe extern "C" fn brx_dealloc(p: *mut u8, len: usize) {
    if !p.is_null() {
        drop(Box::from_raw(std::ptr::slice_from_raw_parts_mut(p, len)));
    }
}

/// Load the engine from the contents of the four data files. The engine takes over all four buffers,
/// also when it fails and gives NULL.
///
/// # Safety
/// Each buffer comes from `brx_alloc` with the length given here, and is not used afterwards.
#[no_mangle]
pub unsafe extern "C" fn brx_load(
    fst: *mut u8, fst_len: usize, runtime_data: *mut u8, runtime_data_len: usize,
    chunks: *mut u8, chunks_len: usize, counts: *mut u8, counts_len: usize,
) -> *mut Engine {
    let own = |p: *mut u8, len: usize| {
        if p.is_null() { Vec::new() } else { Box::from_raw(std::ptr::slice_from_raw_parts_mut(p, len)).into_vec() }
    };
    let (fst, counts) = (own(fst, fst_len), own(counts, counts_len));
    let (runtime, chunks) = (own(runtime_data, runtime_data_len), own(chunks, chunks_len));
    let (Ok(runtime), Ok(chunks)) = (String::from_utf8(runtime), String::from_utf8(chunks)) else { return null_mut() };
    Engine::from_bytes(fst, &runtime, &chunks, counts).map_or(null_mut(), |e| Box::into_raw(Box::new(e)))
}
