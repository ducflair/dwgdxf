use std::io::Cursor;

use acadrust::io::dwg::DwgReader;
use acadrust::io::dxf::DxfWriter;

const DWG_HEADER_LEN: usize = 6;

/// Convert DWG binary bytes into ASCII DXF bytes.
pub fn convert_dwg_to_dxf_bytes(dwg_bytes: &[u8]) -> Result<Vec<u8>, String> {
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

    let cursor = Cursor::new(dwg_bytes);
    let mut reader = DwgReader::from_stream(cursor);
    let doc = reader
        .read()
        .map_err(|e| format!("Failed to read DWG: {e}"))?;

    let writer = DxfWriter::new(&doc);
    writer
        .write_to_vec()
        .map_err(|e| format!("Failed to write DXF: {e}"))
}

#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
mod js_api {
    use wasm_bindgen::prelude::*;

    /// Convert DWG binary bytes to ASCII DXF bytes for JavaScript / browser callers.
    #[wasm_bindgen(js_name = convertDwgToDxf)]
    pub fn convert_dwg_to_dxf(dwg_bytes: &[u8]) -> Result<Vec<u8>, JsValue> {
        crate::convert_dwg_to_dxf_bytes(dwg_bytes).map_err(|e| JsValue::from_str(&e))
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

    #[test]
    fn rejects_short_and_non_dwg_inputs() {
        let err = convert_dwg_to_dxf_bytes(b"").unwrap_err();
        assert!(err.contains("at least 6 bytes"));

        let err = convert_dwg_to_dxf_bytes(b"  0\nSECTION\n").unwrap_err();
        assert!(err.contains("Invalid DWG header"));

        let err = convert_dwg_to_dxf_bytes(b"AC1009\0\0\0\0").unwrap_err();
        assert!(err.contains("Failed to read DWG"));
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
