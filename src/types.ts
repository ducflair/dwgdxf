// ---------------------------------------------------------------------------
// Types shared between runtime.ts and the public index.ts
// ---------------------------------------------------------------------------

/** Options accepted by {@link init} and {@link convertDwgToDxf}. */
export interface ConvertOptions {
  /**
   * Base URL of the directory containing the published WASM assets
   * (`dwgdxf.js`, `dwgdxf_bg.wasm`).
   *
   * **Default** — assets are loaded from `./wasm/` relative to the JS bundle,
   * which is where the npm package ships them. Most bundler setups (Vite,
   * Rollup, webpack ≥ 5) copy the `dist/wasm/` directory to your output
   * folder automatically when they process `new URL('./wasm', import.meta.url)`.
   * ```ts
   * await init({ wasmBase: '/assets/dwgdxf-wasm' });
   * ```
   */
  wasmBase?: string;

  /**
   * Skip records that cannot be decoded instead of failing the whole
   * conversion. With `true`, `convertDwgToDxf` resolves to a
   * {@link FailsafeResult}; see {@link FailsafeConvertOptions}.
   */
  failsafe?: false;
}

/** Options that switch `convertDwgToDxf` to failsafe mode. */
export interface FailsafeConvertOptions extends Omit<ConvertOptions, 'failsafe'> {
  failsafe: true;
}

/** Something the reader could not decode in failsafe mode. */
export interface ReadDiagnostic {
  /** Machine-readable kind, e.g. `record-decode-failed`. */
  code: string;
  /** Reading stage, e.g. `file-header` or `record-stream`. */
  stage: string;
  /** Human-readable description. */
  message: string;
  /** DXF name of the affected record, e.g. `BREAKDATA`. */
  recordType?: string;
  /** Hexadecimal handle of the affected record, e.g. `A2A`. */
  recordHandle?: string;
}

/** Result of a failsafe conversion. */
export interface FailsafeResult {
  /** The DXF file contents, without the parts that could not be read. */
  dxf: Uint8Array;
  /**
   * Number of records dropped while reading. Non-graphical objects whose data
   * could not be decoded may be listed only in `diagnostics`, so an empty
   * `diagnostics` array, not a zero here, means a clean read.
   */
  skippedRecords: number;
  /** What could not be read. At most 1000 entries. */
  diagnostics: ReadDiagnostic[];
}

// ---------------------------------------------------------------------------
// Internal types for the Rust WASM runtime
// ---------------------------------------------------------------------------

/** Shape of the exports produced by dwgdxf wasm-pack bindings. */
export interface WasmModule {
  convertDwgToDxf(dwg: Uint8Array): Uint8Array;
  convertDwgToDxfFailsafe(dwg: Uint8Array): FailsafeResult;
}

