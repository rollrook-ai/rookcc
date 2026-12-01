//! runa-cc as a WebAssembly module for the site and VS Code, with a plain C-style ABI and no
//! JavaScript glue: the host copies UTF-8 source, or a cookbook as JSON, into memory it got from
//! `runa_cc_alloc`, calls `runa_cc_check`, `runa_cc_build_cookbook` or another entry point, and reads
//! the JSON report from the result, a little-endian `u32` length followed by that many bytes, which
//! it frees with `runa_cc_result_free`.
#![allow(unsafe_code)]

use runa_cc::api::Api;
use runa_cc::source::SourceFile;

/// The module's entry points, each a thin call into [`Api`].
pub struct Wasm;

impl Wasm {
    /// The bytes before a result's report: its length, as a little-endian `u32`.
    const WASM_LENGTH_BYTES: usize = 4;
    const WASM_NOT_UTF8: &'static str = "{\"format\":\"runa-cc-diagnostics\",\"version\":1,\"ok\":false,\"internal_error\":\"the source is not UTF-8\"}";

    /// A result buffer: the report's length, then the report.
    pub fn encode(report: &str) -> Vec<u8> {
        let length = u32::try_from(report.len()).unwrap_or(u32::MAX);
        let mut buffer = Vec::with_capacity(Self::WASM_LENGTH_BYTES + report.len());
        buffer.extend_from_slice(&length.to_le_bytes());
        buffer.extend_from_slice(report.as_bytes());
        buffer
    }

    /// Run a compiler entry point on source the host placed in memory, leaking the result buffer
    /// to the host.
    ///
    /// # Safety
    ///
    /// `source` points to `length` readable bytes, or is null with `length` zero.
    unsafe fn run(source: *const u8, length: usize, compile: fn(&SourceFile) -> String) -> *mut u8 {
        // SAFETY: passed on from the host's promise.
        unsafe { Self::run_text(source, length, |text| compile(&SourceFile::new(None, text))) }
    }

    /// Run a compiler entry point on text the host placed in memory, leaking the result buffer to
    /// the host.
    ///
    /// # Safety
    ///
    /// `text` points to `length` readable bytes, or is null with `length` zero.
    unsafe fn run_text(
        text: *const u8,
        length: usize,
        compile: impl Fn(&str) -> String,
    ) -> *mut u8 {
        let bytes: &[u8] = if text.is_null() {
            &[]
        } else {
            // SAFETY: the host promises `length` readable bytes at `text`.
            unsafe { std::slice::from_raw_parts(text, length) }
        };
        let report = match std::str::from_utf8(bytes) {
            Ok(text) => compile(text),
            Err(_) => Self::WASM_NOT_UTF8.to_string(),
        };
        let buffer = Self::encode(&report).into_boxed_slice();
        Box::into_raw(buffer).cast::<u8>()
    }
}

/// Memory of `length` bytes for the host to copy source into; freed with `runa_cc_dealloc`.
#[unsafe(no_mangle)]
pub extern "C" fn runa_cc_alloc(length: usize) -> *mut u8 {
    let buffer = vec![0u8; length].into_boxed_slice();
    Box::into_raw(buffer).cast::<u8>()
}

/// Free memory from `runa_cc_alloc`.
///
/// # Safety
///
/// `pointer` and `length` are those of one `runa_cc_alloc` call, not yet freed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn runa_cc_dealloc(pointer: *mut u8, length: usize) {
    if !pointer.is_null() {
        // SAFETY: the buffer was made by `runa_cc_alloc` with this length.
        drop(unsafe { Box::from_raw(std::ptr::slice_from_raw_parts_mut(pointer, length)) });
    }
}

/// Check a program: a result buffer holding the JSON report of its diagnostics.
///
/// # Safety
///
/// `source` points to `length` readable bytes, or is null with `length` zero.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn runa_cc_check(source: *const u8, length: usize) -> *mut u8 {
    // SAFETY: passed on from the host's promise.
    unsafe { Wasm::run(source, length, Api::check_json) }
}

/// Build a program: a result buffer holding the JSON report, with its runa-bin when nothing refused it.
///
/// # Safety
///
/// As for `runa_cc_check`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn runa_cc_build(source: *const u8, length: usize) -> *mut u8 {
    // SAFETY: passed on from the host's promise.
    unsafe { Wasm::run(source, length, Api::build_json) }
}

/// Outline a program: a result buffer holding the outline report `docs/outline.md` describes.
///
/// # Safety
///
/// As for `runa_cc_check`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn runa_cc_outline(source: *const u8, length: usize) -> *mut u8 {
    // SAFETY: passed on from the host's promise.
    unsafe { Wasm::run(source, length, Api::outline_json) }
}

/// Check every module of a cookbook given as JSON, `{"files": {...}, "dependencies": {...}}`: a
/// result buffer holding the JSON report of their diagnostics.
///
/// # Safety
///
/// `cookbook` points to `length` readable bytes, or is null with `length` zero.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn runa_cc_check_cookbook(cookbook: *const u8, length: usize) -> *mut u8 {
    // SAFETY: passed on from the host's promise.
    unsafe { Wasm::run_text(cookbook, length, Api::check_cookbook_json) }
}

/// Build a cookbook's program given as JSON: a result buffer holding the JSON report, with its
/// runa-bin when nothing refused it.
///
/// # Safety
///
/// As for `runa_cc_check_cookbook`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn runa_cc_build_cookbook(cookbook: *const u8, length: usize) -> *mut u8 {
    // SAFETY: passed on from the host's promise.
    unsafe { Wasm::run_text(cookbook, length, Api::build_cookbook_json) }
}

/// Outline every file of a cookbook given as JSON: a result buffer holding the outline report
/// `docs/outline.md` describes.
///
/// # Safety
///
/// As for `runa_cc_check_cookbook`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn runa_cc_outline_cookbook(cookbook: *const u8, length: usize) -> *mut u8 {
    // SAFETY: passed on from the host's promise.
    unsafe { Wasm::run_text(cookbook, length, Api::outline_cookbook_json) }
}

/// Free a result buffer from any entry point above.
///
/// # Safety
///
/// `result` is null or a result buffer not yet freed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn runa_cc_result_free(result: *mut u8) {
    if result.is_null() {
        return;
    }
    let mut length_bytes = [0u8; Wasm::WASM_LENGTH_BYTES];
    // SAFETY: a result buffer begins with its report's length.
    unsafe {
        std::ptr::copy_nonoverlapping(result, length_bytes.as_mut_ptr(), Wasm::WASM_LENGTH_BYTES)
    };
    let total = Wasm::WASM_LENGTH_BYTES + u32::from_le_bytes(length_bytes) as usize;
    // SAFETY: the buffer was made by `Wasm::run` with this total length.
    drop(unsafe { Box::from_raw(std::ptr::slice_from_raw_parts_mut(result, total)) });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(entry: unsafe extern "C" fn(*const u8, usize) -> *mut u8, source: &str) -> String {
        let input = runa_cc_alloc(source.len());
        unsafe { std::ptr::copy_nonoverlapping(source.as_ptr(), input, source.len()) };
        let result = unsafe { entry(input, source.len()) };
        unsafe { runa_cc_dealloc(input, source.len()) };
        let length = u32::from_le_bytes(unsafe { *(result as *const [u8; 4]) }) as usize;
        let bytes = unsafe { std::slice::from_raw_parts(result.add(4), length) }.to_vec();
        unsafe { runa_cc_result_free(result) };
        String::from_utf8(bytes).unwrap()
    }

    #[test]
    fn check_and_build_give_the_report() {
        assert!(call(runa_cc_check, "def a():\n    b()\n").contains("RL0110"));
        let program = "from runa import Do, Start\n\ndef a():\n    Do(\"x\")\n\nStart(a)\n";
        assert!(call(runa_cc_build, program).contains("\"runa_bin\""));
        assert!(call(runa_cc_outline, program).contains("\"runa-cc-outline\""));
    }

    #[test]
    fn the_cookbook_entry_points_give_the_report() {
        let cookbook = "{\"files\": {\"main.runa\": \"import a\\n\\ndef m():\\n    a.t()\\n\", \"a.runa\": \"from runa import Do\\n\\ndef t():\\n    Do(\\\"t\\\")\\n\"}}";
        assert!(call(runa_cc_check_cookbook, cookbook).contains("\"ok\": true"));
        assert!(call(runa_cc_build_cookbook, cookbook).contains("\"a.t\""));
        assert!(call(runa_cc_outline_cookbook, cookbook).contains("\"version\": 4"));
    }
}
