export type {
  ConvertOptions,
  FailsafeConvertOptions,
  FailsafeResult,
  ReadDiagnostic,
} from './types.js';
export { CDN_WASM_BASE, LOCAL_WASM_BASE } from './runtime.js';

import { loadRuntime } from './runtime.js';
import type { ConvertOptions, FailsafeConvertOptions, FailsafeResult } from './types.js';

/**
 * Converts a DWG binary buffer to a DXF byte array entirely in the browser
 * using acadrust compiled to WebAssembly.
 *
 * The Rust WASM runtime is initialised lazily on the first call and reused
 * for all subsequent calls — warm conversions are significantly faster.
 *
 * @param dwg  The DWG file contents as `Uint8Array` or `ArrayBuffer`.
 * @param options  Optional configuration (e.g. a custom `wasmBase` URL).
 * @returns  The DXF file contents as a `Uint8Array`.
 *
 * @example
 * import { convertDwgToDxf } from 'dwgdxf';
 *
 * const response = await fetch('/models/drawing.dwg');
 * const dwgBytes = new Uint8Array(await response.arrayBuffer());
 * const dxfBytes = await convertDwgToDxf(dwgBytes);
 *
 * // Download the result
 * const blob = new Blob([dxfBytes], { type: 'application/dxf' });
 * const url  = URL.createObjectURL(blob);
 * Object.assign(document.createElement('a'), { href: url, download: 'drawing.dxf' }).click();
 * URL.revokeObjectURL(url);
 *
 * @example
 * // Keep a drawing with undecodable records and report what was skipped
 * const { dxf, diagnostics } = await convertDwgToDxf(dwgBytes, { failsafe: true });
 */
export async function convertDwgToDxf(
  dwg: Uint8Array | ArrayBuffer,
  options: FailsafeConvertOptions,
): Promise<FailsafeResult>;
export async function convertDwgToDxf(
  dwg: Uint8Array | ArrayBuffer,
  options?: ConvertOptions,
): Promise<Uint8Array>;
export async function convertDwgToDxf(
  dwg: Uint8Array | ArrayBuffer,
  options?: ConvertOptions | FailsafeConvertOptions,
): Promise<Uint8Array | FailsafeResult> {
  const exports = await loadRuntime(options);
  const input = dwg instanceof Uint8Array ? dwg : new Uint8Array(dwg);
  return options?.failsafe
    ? exports.convertDwgToDxfFailsafe(input)
    : exports.convertDwgToDxf(input);
}

/**
 * Pre-initialises the Rust WASM runtime without performing a conversion.
 * Call this during application startup to eliminate cold-start latency on
 * the first {@link convertDwgToDxf} invocation.
 *
 * @param options  Optional configuration (e.g. a custom `wasmBase` URL).
 */
export async function init(options?: ConvertOptions | FailsafeConvertOptions): Promise<void> {
  await loadRuntime(options);
}
