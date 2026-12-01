//! The C ABI of runa-cc, for the RollRook app and any other native host: UTF-8 source, or a
//! cookbook as JSON, in, the JSON report out, as `include/runa_cc.h` declares.
#![allow(unsafe_code)]

use runa_cc::api::Api;
use runa_cc::source::SourceFile;
use std::ffi::{CString, c_char};

/// The C ABI's entry points, each a thin call into [`Api`].
pub struct Ffi;

impl Ffi {
    /// The report given when the source is not UTF-8.
    const FFI_NOT_UTF8: &'static str = "{\"format\":\"runa-cc-diagnostics\",\"version\":1,\"ok\":false,\"internal_error\":\"the source is not UTF-8\"}";

    /// Read the text a host passed: `length` bytes from `text`.
    ///
    /// # Safety
    ///
    /// `text` points to `length` readable bytes, or is null with `length` zero.
    unsafe fn text<'a>(text: *const u8, length: usize) -> Option<&'a str> {
        if text.is_null() {
            return (length == 0).then_some("");
        }
        // SAFETY: the caller promises `length` readable bytes at `text`.
        let bytes = unsafe { std::slice::from_raw_parts(text, length) };
        std::str::from_utf8(bytes).ok()
    }

    /// Hand a report to the host as a C string it frees with `runa_cc_free`.
    fn hand_over(report: String) -> *mut c_char {
        let report = report.replace('\0', "\u{FFFD}");
        CString::new(report).map_or(std::ptr::null_mut(), CString::into_raw)
    }

    fn run(source: *const u8, length: usize, compile: fn(&SourceFile) -> String) -> *mut c_char {
        // SAFETY: the host promises what `runa_cc_check` and `runa_cc_build` document.
        match unsafe { Self::text(source, length) } {
            Some(text) => Self::hand_over(compile(&SourceFile::new(None, text))),
            None => Self::hand_over(Self::FFI_NOT_UTF8.to_string()),
        }
    }

    fn run_cookbook(
        cookbook: *const u8,
        length: usize,
        compile: fn(&str) -> String,
    ) -> *mut c_char {
        // SAFETY: the host promises what `runa_cc_check_cookbook` documents.
        match unsafe { Self::text(cookbook, length) } {
            Some(json) => Self::hand_over(compile(json)),
            None => Self::hand_over(Self::FFI_NOT_UTF8.to_string()),
        }
    }
}

/// Check a program: the JSON report of its diagnostics.
///
/// # Safety
///
/// `source` points to `length` bytes of UTF-8, or is null with `length` zero. The result is freed
/// with `runa_cc_free`, and is null only when the report cannot be made.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn runa_cc_check(source: *const u8, length: usize) -> *mut c_char {
    Ffi::run(source, length, Api::check_json)
}

/// Build a program: the JSON report of its diagnostics, with its runa-bin under `runa_bin` when
/// nothing refused it.
///
/// # Safety
///
/// As for `runa_cc_check`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn runa_cc_build(source: *const u8, length: usize) -> *mut c_char {
    Ffi::run(source, length, Api::build_json)
}

/// Outline a program: the JSON report of its diagnostics with the outline of what parsed of it,
/// as `docs/outline.md` describes.
///
/// # Safety
///
/// As for `runa_cc_check`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn runa_cc_outline(source: *const u8, length: usize) -> *mut c_char {
    Ffi::run(source, length, Api::outline_json)
}

/// Check every module of a cookbook given as JSON, `{"files": {...}, "dependencies": {...}}`:
/// the JSON report of their diagnostics, each with its file.
///
/// # Safety
///
/// `cookbook` points to `length` bytes of UTF-8, or is null with `length` zero. The result is freed
/// with `runa_cc_free`, and is null only when the report cannot be made.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn runa_cc_check_cookbook(cookbook: *const u8, length: usize) -> *mut c_char {
    Ffi::run_cookbook(cookbook, length, Api::check_cookbook_json)
}

/// Build a cookbook's program given as JSON: the JSON report of its diagnostics, with its runa-bin
/// under `runa_bin` when nothing refused it.
///
/// # Safety
///
/// As for `runa_cc_check_cookbook`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn runa_cc_build_cookbook(cookbook: *const u8, length: usize) -> *mut c_char {
    Ffi::run_cookbook(cookbook, length, Api::build_cookbook_json)
}

/// Outline every file of a cookbook given as JSON, with the diagnostics, as `docs/outline.md`
/// describes.
///
/// # Safety
///
/// As for `runa_cc_check_cookbook`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn runa_cc_outline_cookbook(
    cookbook: *const u8,
    length: usize,
) -> *mut c_char {
    Ffi::run_cookbook(cookbook, length, Api::outline_cookbook_json)
}

/// Free a report returned by any of the functions above.
///
/// # Safety
///
/// `report` is null or a pointer returned by one of them, not yet freed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn runa_cc_free(report: *mut c_char) {
    if !report.is_null() {
        // SAFETY: the pointer came from `CString::into_raw` in `Ffi::hand_over` and is freed once.
        drop(unsafe { CString::from_raw(report) });
    }
}

/// The compiler's version, as a static C string the host does not free.
#[unsafe(no_mangle)]
pub extern "C" fn runa_cc_version() -> *const c_char {
    concat!("runa-cc ", env!("CARGO_PKG_VERSION"), "\0")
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
        unsafe { runa_cc_free(report) };
        text
    }

    #[test]
    fn check_reports_diagnostics_as_json() {
        let report: serde_json::Value =
            serde_json::from_str(&call(runa_cc_check, "def a():\n    b()\n")).unwrap();
        assert_eq!(report["ok"], false);
        assert_eq!(report["diagnostics"][0]["code"], "RL0110");
    }

    #[test]
    fn build_carries_the_runa_bin() {
        let report: serde_json::Value = serde_json::from_str(&call(
            runa_cc_build,
            "from runa import Do, Start\n\ndef a():\n    Do(\"x\")\n\nStart(a)\n",
        ))
        .unwrap();
        assert_eq!(report["ok"], true);
        assert_eq!(report["runa_bin"]["format"], "runa-bin");
        assert_eq!(report["runa_bin"]["version"], 5);
    }

    #[test]
    fn outline_carries_the_program_and_its_diagnostics() {
        let report: serde_json::Value = serde_json::from_str(&call(
            runa_cc_outline,
            "def a(v: str) -> str:\n    return v\n\ndef b():\n    r = a(\"1\")\n    c()\n",
        ))
        .unwrap();
        assert_eq!(report["format"], "runa-cc-outline");
        assert_eq!(report["version"], 3);
        assert_eq!(report["diagnostics"][0]["code"], "RL0110");
        assert_eq!(report["program"]["tasks"][0]["params"][0]["name"], "v");
        assert_eq!(report["program"]["tasks"][0]["params"][0]["type"], "str");
        let call = &report["program"]["tasks"][1]["body"][0]["value"]["call"];
        assert_eq!(call["target"][0], "a");
        assert_eq!(report["program"]["tasks"][1]["body"][1]["kind"], "expr");
    }

    #[test]
    fn the_cookbook_functions_take_its_files_and_dependencies() {
        let cookbook = serde_json::json!({
            "files": {
                "main.runa": "from runa import Start\nimport a\nfrom dep.x import t\n\ndef main():\n    a.go()\n    t()\n\nStart(main)\n",
                "a.runa": "from runa import Do\n\ndef go():\n    Do(\"go\")\n",
            },
            "dependencies": { "dep": { "files": { "x.runa": "from runa import Do\n\ndef t():\n    Do(\"t\")\n" } } },
        })
        .to_string();
        let check: serde_json::Value =
            serde_json::from_str(&call(runa_cc_check_cookbook, &cookbook)).unwrap();
        assert_eq!(check["ok"], true);
        assert_eq!(check["file"], "main.runa");
        let build: serde_json::Value =
            serde_json::from_str(&call(runa_cc_build_cookbook, &cookbook)).unwrap();
        assert_eq!(build["runa_bin"]["sources"][2]["name"], "@dep/x.runa");
        let outline: serde_json::Value =
            serde_json::from_str(&call(runa_cc_outline_cookbook, &cookbook)).unwrap();
        assert_eq!(outline["version"], 4);
        assert_eq!(outline["files"]["a.runa"]["module"], "a");
        let refused: serde_json::Value =
            serde_json::from_str(&call(runa_cc_check_cookbook, "{")).unwrap();
        assert!(refused["internal_error"].is_string());
    }

    #[test]
    fn source_that_is_not_utf8_is_refused() {
        let bytes = [0xff_u8, 0xfe];
        let report = unsafe { runa_cc_check(bytes.as_ptr(), bytes.len()) };
        let text = unsafe { CStr::from_ptr(report) }
            .to_str()
            .unwrap()
            .to_string();
        unsafe { runa_cc_free(report) };
        assert!(text.contains("not UTF-8"));
    }

    #[test]
    fn version_names_the_crate_version() {
        let version = unsafe { CStr::from_ptr(runa_cc_version()) }
            .to_str()
            .unwrap();
        assert_eq!(version, format!("runa-cc {}", env!("CARGO_PKG_VERSION")));
    }
}
