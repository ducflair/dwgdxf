use std::io::Cursor;

use acadrust::CadDocument;
use acadrust::io::dwg::{DwgReadOptions, DwgReader};
use acadrust::io::dxf::DxfWriter;
use acadrust::io::read::ReadDiagnostic;

const DWG_HEADER_LEN: usize = 6;

/// Result of a failsafe conversion.
pub struct FailsafeConversion {
    /// ASCII DXF bytes of everything that could be read.
    pub dxf: Vec<u8>,
    /// Source records missing from the document.
    pub skipped_records: usize,
    /// What the reader could not decode, including records it did not count as skipped.
    pub diagnostics: Vec<ReadDiagnostic>,
}

fn check_header(dwg_bytes: &[u8]) -> Result<(), String> {
    if dwg_bytes.len() < DWG_HEADER_LEN {
        return Err(format!(
            "Invalid DWG input: expected at least {DWG_HEADER_LEN} bytes, got {}",
            dwg_bytes.len()
        ));
    }

    let header = &dwg_bytes[..DWG_HEADER_LEN];
    if !header.starts_with(b"AC10") && !header.starts_with(b"AD10") {
        let preview = String::from_utf8_lossy(header);
        return Err(format!(
            "Invalid DWG header: expected AC10xx/AD10xx magic, got {preview:?}"
        ));
    }

    Ok(())
}

fn write_dxf(doc: &CadDocument) -> Result<Vec<u8>, String> {
    DxfWriter::new(doc)
        .write_to_vec()
        .map_err(|e| format!("Failed to write DXF: {e}"))
}

/// Convert DWG binary bytes into ASCII DXF bytes.
pub fn convert_dwg_to_dxf_bytes(dwg_bytes: &[u8]) -> Result<Vec<u8>, String> {
    check_header(dwg_bytes)?;

    let cursor = Cursor::new(dwg_bytes);
    let mut reader = DwgReader::from_stream(cursor);
    let doc = reader
        .read()
        .map_err(|e| format!("Failed to read DWG: {e}"))?;

    write_dxf(&doc)
}

/// Convert DWG binary bytes into ASCII DXF bytes, stepping over records that cannot be decoded.
pub fn convert_dwg_to_dxf_failsafe(dwg_bytes: &[u8]) -> Result<FailsafeConversion, String> {
    check_header(dwg_bytes)?;

    let cursor = Cursor::new(dwg_bytes);
    let outcome = DwgReader::from_stream_with_options(cursor, DwgReadOptions::failsafe())
        .read_with_stats()
        .map_err(|e| format!("Failed to read DWG: {e}"))?;

    // Failsafe mode turns even a broken file header into an empty document. Report that as an
    // error, so a damaged file is not mistaken for an empty drawing.
    if !outcome.stats.has_usable_drawing_data() {
        let reason = outcome
            .stats
            .diagnostics
            .first()
            .map_or("no drawing data found", |d| d.message.as_str());
        return Err(format!("Failed to read DWG: {reason}"));
    }

    Ok(FailsafeConversion {
        dxf: write_dxf(&outcome.document)?,
        skipped_records: outcome.stats.skipped_source_records,
        diagnostics: outcome.stats.diagnostics,
    })
}

#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
mod js_api {
    use acadrust::io::read::ReadDiagnostic;
    use js_sys::{Array, Object, Reflect, Uint8Array};
    use wasm_bindgen::prelude::*;

    /// Convert DWG binary bytes to ASCII DXF bytes for JavaScript / browser callers.
    #[wasm_bindgen(js_name = convertDwgToDxf)]
    pub fn convert_dwg_to_dxf(dwg_bytes: &[u8]) -> Result<Vec<u8>, JsValue> {
        crate::convert_dwg_to_dxf_bytes(dwg_bytes).map_err(|e| JsValue::from_str(&e))
    }

    /// Failsafe conversion for JavaScript / browser callers. Returns a plain object:
    /// `{ dxf, skippedRecords, diagnostics }`.
    #[wasm_bindgen(js_name = convertDwgToDxfFailsafe)]
    pub fn convert_dwg_to_dxf_failsafe(dwg_bytes: &[u8]) -> Result<Object, JsValue> {
        let conversion =
            crate::convert_dwg_to_dxf_failsafe(dwg_bytes).map_err(|e| JsValue::from_str(&e))?;

        let diagnostics = Array::new();
        for diagnostic in &conversion.diagnostics {
            diagnostics.push(&diagnostic_to_js(diagnostic)?.into());
        }

        let result = Object::new();
        set(&result, "dxf", Uint8Array::from(&conversion.dxf[..]))?;
        set(&result, "skippedRecords", conversion.skipped_records as f64)?;
        set(&result, "diagnostics", diagnostics)?;
        Ok(result)
    }

    fn diagnostic_to_js(diagnostic: &ReadDiagnostic) -> Result<Object, JsValue> {
        let result = Object::new();
        set(&result, "code", diagnostic.code.as_str())?;
        set(&result, "stage", diagnostic.stage.to_string())?;
        set(&result, "message", diagnostic.message.as_str())?;
        if let Some(record_type) = &diagnostic.record_type {
            set(&result, "recordType", record_type.as_str())?;
        }
        if let Some(handle) = diagnostic.record_handle {
            set(&result, "recordHandle", format!("{handle:X}"))?;
        }
        Ok(result)
    }

    fn set(target: &Object, key: &str, value: impl Into<JsValue>) -> Result<(), JsValue> {
        Reflect::set(target, &JsValue::from_str(key), &value.into()).map(|_| ())
    }
}

#[cfg(any(target_os = "wasi", test))]
pub mod wasi_ffi {
    use std::alloc::{Layout, alloc, dealloc};
    use std::cell::RefCell;

    thread_local! {
        static OUTPUT: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
    }

    fn set_output(bytes: Vec<u8>) {
        OUTPUT.with(|buf| {
            *buf.borrow_mut() = bytes;
        });
    }

    /// Allocate a byte buffer in linear memory for host-to-WASM input transfer.
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn dwgdxf_alloc(len: usize) -> *mut u8 {
        if len == 0 {
            return std::ptr::NonNull::<u8>::dangling().as_ptr();
        }
        let Ok(layout) = Layout::from_size_align(len, 1) else {
            return std::ptr::null_mut();
        };
        unsafe { alloc(layout) }
    }

    /// Free a byte buffer previously allocated with `dwgdxf_alloc`.
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn dwgdxf_free(ptr: *mut u8, len: usize) {
        if ptr.is_null() || len == 0 {
            return;
        }
        if let Ok(layout) = Layout::from_size_align(len, 1) {
            unsafe { dealloc(ptr, layout) };
        }
    }

    /// Convert DWG bytes at `[in_ptr .. in_ptr + in_len]` to ASCII DXF.
    ///
    /// Returns `0` on success (output DXF bytes stored in the output buffer) or `1` on error
    /// (UTF-8 error message stored in the output buffer).
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn dwgdxf_convert(in_ptr: *const u8, in_len: usize) -> i32 {
        if in_len > 0 && in_ptr.is_null() {
            set_output(b"Invalid DWG input: null pointer".to_vec());
            return 1;
        }

        let input = if in_len == 0 {
            &[][..]
        } else {
            unsafe { std::slice::from_raw_parts(in_ptr, in_len) }
        };

        match crate::convert_dwg_to_dxf_bytes(input) {
            Ok(dxf_bytes) => {
                set_output(dxf_bytes);
                0
            }
            Err(err) => {
                set_output(err.into_bytes());
                1
            }
        }
    }

    /// Pointer to the most recent `dwgdxf_convert` output buffer (DXF bytes or UTF-8 error).
    #[unsafe(no_mangle)]
    pub extern "C" fn dwgdxf_output_ptr() -> *const u8 {
        OUTPUT.with(|buf| buf.borrow().as_ptr())
    }

    /// Byte length of the most recent `dwgdxf_convert` output buffer.
    #[unsafe(no_mangle)]
    pub extern "C" fn dwgdxf_output_len() -> usize {
        OUTPUT.with(|buf| buf.borrow().len())
    }

    /// Release memory held by the output buffer.
    #[unsafe(no_mangle)]
    pub extern "C" fn dwgdxf_output_clear() {
        OUTPUT.with(|buf| {
            *buf.borrow_mut() = Vec::new();
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acadrust::DwgWriter;
    use acadrust::entities::{Circle, EntityType, Line};
    use acadrust::types::DxfVersion;

    #[test]
    fn rejects_short_and_non_dwg_inputs() {
        let err = convert_dwg_to_dxf_bytes(b"").unwrap_err();
        assert!(err.contains("at least 6 bytes"));

        let err = convert_dwg_to_dxf_bytes(b"  0\nSECTION\n").unwrap_err();
        assert!(err.contains("Invalid DWG header"));

        let err = convert_dwg_to_dxf_bytes(b"AC1009\0\0\0\0").unwrap_err();
        assert!(err.contains("Failed to read DWG"));
    }

    /// A drawing with a circle and a line whose record ends too early, like the BREAKDATA
    /// record of https://github.com/ducflair/dwgdxf/issues/22.
    fn dwg_with_undecodable_line() -> Vec<u8> {
        let mut doc = CadDocument::with_version(DxfVersion::AC1015);
        let line = Line::from_coords(0.0, 0.0, 0.0, 10.0, 5.0, 0.0);
        doc.add_entity(EntityType::Line(line)).unwrap();
        let circle = Circle::from_coords(1.0, 2.0, 0.0, 3.0);
        doc.add_entity(EntityType::Circle(circle)).unwrap();
        let mut dwg = DwgWriter::write_to_vec(&doc).unwrap();

        // AC1015 stores records uncompressed, so the line's bytes can be found in the file.
        let doc = DwgReader::from_stream(Cursor::new(&dwg[..]))
            .read()
            .unwrap();
        let record = doc
            .entities()
            .find(|entity| matches!(entity, EntityType::Line(_)))
            .and_then(|line| line.common().raw_record.clone())
            .unwrap();
        let start = dwg
            .windows(record.data.len())
            .position(|bytes| bytes == record.data)
            .unwrap();
        // Keep the type, size and handle; wipe the entity data.
        dwg[start + 12..start + record.data.len()].fill(0);
        dwg
    }

    #[test]
    fn failsafe_skips_undecodable_record() {
        let dwg = dwg_with_undecodable_line();

        let err = convert_dwg_to_dxf_bytes(&dwg).unwrap_err();
        assert!(err.contains("Truncated DWG stream"), "{err}");

        let conversion = convert_dwg_to_dxf_failsafe(&dwg).unwrap();
        assert_eq!(conversion.skipped_records, 1);
        assert_eq!(conversion.diagnostics.len(), 1);
        assert_eq!(conversion.diagnostics[0].code, "record-decode-failed");
        assert_eq!(
            conversion.diagnostics[0].record_type.as_deref(),
            Some("LINE")
        );

        let dxf = String::from_utf8(conversion.dxf).unwrap();
        let has_line = |text: &str| dxf.lines().any(|line| line.trim() == text);
        assert!(has_line("AcDbCircle"));
        assert!(!has_line("AcDbLine"));
    }

    #[test]
    fn failsafe_rejects_files_without_drawing_data() {
        let err = convert_dwg_to_dxf_failsafe(b"").err().unwrap();
        assert!(err.contains("at least 6 bytes"));

        for dwg in [&b"AC1009\0\0\0\0"[..], &b"AC1032corrupt"[..]] {
            let err = convert_dwg_to_dxf_failsafe(dwg).err().unwrap();
            assert!(err.contains("Failed to read DWG"), "{err}");
        }
    }

    #[test]
    fn wasi_ffi_reports_errors_and_clears_buffer() {
        unsafe {
            let status = wasi_ffi::dwgdxf_convert(std::ptr::null(), 0);
            assert_eq!(status, 1);
            let len = wasi_ffi::dwgdxf_output_len();
            assert!(len > 0);
            let ptr = wasi_ffi::dwgdxf_output_ptr();
            let msg = std::str::from_utf8(std::slice::from_raw_parts(ptr, len)).unwrap();
            assert!(msg.contains("at least 6 bytes"));
            wasi_ffi::dwgdxf_output_clear();
            assert_eq!(wasi_ffi::dwgdxf_output_len(), 0);
        }
    }
}
