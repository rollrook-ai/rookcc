//! The C ABI of rookcc, for the RollRook app and any other native host: UTF-8 source in, the JSON
//! report out, as `include/rookcc.h` declares.
#![allow(unsafe_code)]

use rookcc::api::Api;
use rookcc::source::SourceFile;
use std::ffi::{CString, c_char};

/// The C ABI's entry points, each a thin call into [`Api`].
pub struct Ffi;

impl Ffi {
    /// The report given when the source is not UTF-8.
    const FFI_NOT_UTF8: &'static str = "{\"format\":\"rookcc-diagnostics\",\"version\":1,\"ok\":false,\"internal_error\":\"the source is not UTF-8\"}";

    /// Read the source a host passed: `length` bytes from `source`.
    ///
    /// # Safety
    ///
    /// `source` points to `length` readable bytes, or is null with `length` zero.
    unsafe fn source(source: *const u8, length: usize) -> Option<SourceFile> {
        if source.is_null() {
            return (length == 0).then(|| SourceFile::new(None, String::new()));
        }
        // SAFETY: the caller promises `length` readable bytes at `source`.
        let bytes = unsafe { std::slice::from_raw_parts(source, length) };
        let text = std::str::from_utf8(bytes).ok()?;
        Some(SourceFile::new(None, text))
    }

    /// Hand a report to the host as a C string it frees with `rookcc_free`.
    fn hand_over(report: String) -> *mut c_char {
        let report = report.replace('\0', "\u{FFFD}");
        CString::new(report).map_or(std::ptr::null_mut(), CString::into_raw)
    }

    fn run(source: *const u8, length: usize, compile: fn(&SourceFile) -> String) -> *mut c_char {
        // SAFETY: the host promises what `rookcc_check` and `rookcc_build` document.
        match unsafe { Self::source(source, length) } {
            Some(source) => Self::hand_over(compile(&source)),
            None => Self::hand_over(Self::FFI_NOT_UTF8.to_string()),
        }
    }
}

/// Check a program: the JSON report of its diagnostics.
///
/// # Safety
///
/// `source` points to `length` bytes of UTF-8, or is null with `length` zero. The result is freed
/// with `rookcc_free`, and is null only when the report cannot be made.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rookcc_check(source: *const u8, length: usize) -> *mut c_char {
    Ffi::run(source, length, Api::check_json)
}

/// Build a program: the JSON report of its diagnostics, with its rookbin under `rookbin` when
/// nothing refused it.
///
/// # Safety
///
/// As for `rookcc_check`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rookcc_build(source: *const u8, length: usize) -> *mut c_char {
    Ffi::run(source, length, Api::build_json)
}

/// Outline a program: the JSON report of its diagnostics with the outline of what parsed of it,
/// as `docs/outline.md` describes.
///
/// # Safety
///
/// As for `rookcc_check`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rookcc_outline(source: *const u8, length: usize) -> *mut c_char {
    Ffi::run(source, length, Api::outline_json)
}

/// Free a report returned by `rookcc_check`, `rookcc_build` or `rookcc_outline`.
///
/// # Safety
///
/// `report` is null or a pointer returned by one of them, not yet freed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rookcc_free(report: *mut c_char) {
    if !report.is_null() {
        // SAFETY: the pointer came from `CString::into_raw` in `Ffi::hand_over` and is freed once.
        drop(unsafe { CString::from_raw(report) });
    }
}

/// The compiler's version, as a static C string the host does not free.
#[unsafe(no_mangle)]
pub extern "C" fn rookcc_version() -> *const c_char {
    concat!("rookcc ", env!("CARGO_PKG_VERSION"), "\0")
        .as_ptr()
        .cast::<c_char>()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::CStr;

    fn call(entry: unsafe extern "C" fn(*const u8, usize) -> *mut c_char, source: &str) -> String {
        let report = unsafe { entry(source.as_ptr(), source.len()) };
        let text = unsafe { CStr::from_ptr(report) }
            .to_str()
            .unwrap()
            .to_string();
        unsafe { rookcc_free(report) };
        text
    }

    #[test]
    fn check_reports_diagnostics_as_json() {
        let report: serde_json::Value =
            serde_json::from_str(&call(rookcc_check, "task a\n  run b\n")).unwrap();
        assert_eq!(report["ok"], false);
        assert_eq!(report["diagnostics"][0]["code"], "RL0105");
    }

    #[test]
    fn build_carries_the_rookbin() {
        let report: serde_json::Value =
            serde_json::from_str(&call(rookcc_build, "task a\n  do \"x\"\nstart a\n")).unwrap();
        assert_eq!(report["ok"], true);
        assert_eq!(report["rookbin"]["format"], "rookbin");
    }

    #[test]
    fn outline_carries_the_program_and_its_diagnostics() {
        let report: serde_json::Value = serde_json::from_str(&call(
            rookcc_outline,
            "task a(v)\n  return v\ntask b\n  let r = run a(\"1\")\n  run c\n",
        ))
        .unwrap();
        assert_eq!(report["format"], "rookcc-outline");
        assert_eq!(report["version"], 1);
        assert_eq!(report["diagnostics"][0]["code"], "RL0105");
        assert_eq!(report["program"]["tasks"][0]["params"][0]["name"], "v");
        let call = &report["program"]["tasks"][1]["body"][0]["value"]["call"];
        assert_eq!(call["target"][0], "a");
        assert_eq!(
            report["program"]["tasks"][1]["body"][1]["call"]["target"],
            serde_json::Value::Null
        );
    }

    #[test]
    fn source_that_is_not_utf8_is_refused() {
        let bytes = [0xff_u8, 0xfe];
        let report = unsafe { rookcc_check(bytes.as_ptr(), bytes.len()) };
        let text = unsafe { CStr::from_ptr(report) }
            .to_str()
            .unwrap()
            .to_string();
        unsafe { rookcc_free(report) };
        assert!(text.contains("not UTF-8"));
    }

    #[test]
    fn version_names_the_crate_version() {
        let version = unsafe { CStr::from_ptr(rookcc_version()) }
            .to_str()
            .unwrap();
        assert_eq!(version, format!("rookcc {}", env!("CARGO_PKG_VERSION")));
    }
}
