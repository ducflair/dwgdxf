"""Sandboxed DWG to DXF converter powered by acadrust over WASI WebAssembly."""

from __future__ import annotations

from importlib import resources
import os
from os import PathLike
from pathlib import Path
import threading
import wasmtime

__all__ = [
    "DwgConversionError",
    "DwgConverter",
    "convert_dwg_to_dxf",
    "convert_file",
]

_ENV_WASM_PATH = "DWGDXF_WASM_PATH"
_BUNDLED_WASM_NAME = "dwgdxf_wasi.wasm"
_WASM32_POINTER_MASK = 0xFFFF_FFFF

_DEFAULT_CONVERTER: DwgConverter | None = None
_DEFAULT_CONVERTER_LOCK = threading.Lock()


class DwgConversionError(RuntimeError):
    """Raised when a DWG file cannot be parsed or converted to DXF."""


def _load_wasm_bytes(wasm_path: str | PathLike[str] | None) -> bytes:
    """Resolve and read the WASI module bytes."""
    if wasm_path is not None:
        path = Path(wasm_path)
        if not path.is_file():
            raise FileNotFoundError(f"WASM module not found at {path}")
        return path.read_bytes()

    env_path = os.environ.get(_ENV_WASM_PATH)
    if env_path:
        path = Path(env_path)
        if not path.is_file():
            raise FileNotFoundError(
                f"WASM module configured via {_ENV_WASM_PATH} not found at {path}"
            )
        return path.read_bytes()

    resource = resources.files("dwgdxf").joinpath(_BUNDLED_WASM_NAME)
    if not resource.is_file():
        raise FileNotFoundError(
            f"Bundled WASI module '{_BUNDLED_WASM_NAME}' is missing from the dwgdxf package."
        )
    return resource.read_bytes()


class DwgConverter:
    """Reusable, thread-safe DWG-to-DXF converter backed by a compiled WASI module.

    Compiles the WebAssembly module once at construction time and creates an
    isolated, zero-capability WASI ``Store`` per conversion call.
    """

    def __init__(
        self,
        wasm_path: str | PathLike[str] | None = None,
        *,
        memory_limit_bytes: int | None = None,
        fuel_limit: int | None = None,
    ) -> None:
        if memory_limit_bytes is not None and memory_limit_bytes <= 0:
            raise ValueError("memory_limit_bytes must be positive")
        if fuel_limit is not None and fuel_limit <= 0:
            raise ValueError("fuel_limit must be positive")

        config = wasmtime.Config()
        if fuel_limit is not None:
            config.consume_fuel = True

        self._engine = wasmtime.Engine(config)
        wasm_bytes = _load_wasm_bytes(wasm_path)
        self._module = wasmtime.Module(self._engine, wasm_bytes)
        self._linker = wasmtime.Linker(self._engine)
        self._linker.define_wasi()
        self._memory_limit_bytes = memory_limit_bytes
        self._fuel_limit = fuel_limit

    def convert(
        self,
        dwg_bytes: bytes | bytearray | memoryview,
    ) -> bytes:
        """Convert in-memory DWG bytes into ASCII DXF bytes."""
        if not isinstance(dwg_bytes, (bytes, bytearray, memoryview)):
            raise TypeError(
                f"dwg_bytes must be bytes, bytearray, or memoryview, got {type(dwg_bytes).__name__}"
            )

        payload_in = dwg_bytes if isinstance(dwg_bytes, bytearray) else bytearray(dwg_bytes)
        in_len = len(payload_in)

        try:
            store = wasmtime.Store(self._engine)
            # Empty WasiConfig grants no filesystem, env, stdin, or stdout access.
            store.set_wasi(wasmtime.WasiConfig())
            if self._memory_limit_bytes is not None:
                store.set_limits(memory_size=self._memory_limit_bytes)
            if self._fuel_limit is not None:
                store.set_fuel(self._fuel_limit)

            instance = self._linker.instantiate(store, self._module)
            exports = instance.exports(store)

            init_fn = exports.get("_initialize")
            if init_fn is not None:
                init_fn(store)

            memory = exports["memory"]
            alloc_fn = exports["dwgdxf_alloc"]
            free_fn = exports["dwgdxf_free"]
            convert_fn = exports["dwgdxf_convert"]
            out_ptr_fn = exports["dwgdxf_output_ptr"]
            out_len_fn = exports["dwgdxf_output_len"]
            out_clear_fn = exports["dwgdxf_output_clear"]

            # Wasmtime exposes i32 results as signed, but memory offsets are unsigned.
            in_ptr = alloc_fn(store, in_len) & _WASM32_POINTER_MASK
            if in_len > 0 and in_ptr == 0:
                raise DwgConversionError(
                    f"Failed to allocate {in_len} bytes inside WASM linear memory"
                )

            try:
                if in_len > 0:
                    memory.write(store, payload_in, in_ptr)
                status = convert_fn(store, in_ptr, in_len)
            finally:
                if in_len > 0 and in_ptr != 0:
                    free_fn(store, in_ptr, in_len)

            out_ptr = out_ptr_fn(store) & _WASM32_POINTER_MASK
            out_len = out_len_fn(store)
            result_bytes = (
                bytes(memory.read(store, out_ptr, out_ptr + out_len))
                if out_len > 0
                else b""
            )
            out_clear_fn(store)
        except DwgConversionError:
            raise
        except (wasmtime.Trap, wasmtime.WasmtimeError, KeyError, IndexError) as exc:
            raise DwgConversionError(
                f"WASM runtime error during DWG conversion: {exc}"
            ) from exc

        if status != 0:
            message = result_bytes.decode("utf-8", errors="replace").strip()
            raise DwgConversionError(
                message or f"DWG conversion failed with status {status}"
            )

        return result_bytes

    def convert_file(
        self,
        input_path: str | PathLike[str],
        output_path: str | PathLike[str] | None = None,
    ) -> Path:
        """Read a DWG file from disk, convert it to ASCII DXF, and write the result."""
        src = Path(input_path)
        dst = Path(output_path) if output_path is not None else src.with_suffix(".dxf")
        dxf_bytes = self.convert(src.read_bytes())
        dst.parent.mkdir(parents=True, exist_ok=True)
        dst.write_bytes(dxf_bytes)
        return dst


def _get_default_converter() -> DwgConverter:
    global _DEFAULT_CONVERTER
    if _DEFAULT_CONVERTER is None:
        with _DEFAULT_CONVERTER_LOCK:
            if _DEFAULT_CONVERTER is None:
                _DEFAULT_CONVERTER = DwgConverter()
    return _DEFAULT_CONVERTER


def convert_dwg_to_dxf(
    dwg_bytes: bytes | bytearray | memoryview,
    *,
    wasm_path: str | PathLike[str] | None = None,
) -> bytes:
    """Convert in-memory DWG bytes into ASCII DXF bytes using the WASI WebAssembly module."""
    converter = (
        DwgConverter(wasm_path=wasm_path)
        if wasm_path is not None
        else _get_default_converter()
    )
    return converter.convert(dwg_bytes)


def convert_file(
    input_path: str | PathLike[str],
    output_path: str | PathLike[str] | None = None,
    *,
    wasm_path: str | PathLike[str] | None = None,
) -> Path:
    """Convert a DWG file on disk to ASCII DXF and return the output path."""
    converter = (
        DwgConverter(wasm_path=wasm_path)
        if wasm_path is not None
        else _get_default_converter()
    )
    return converter.convert_file(input_path, output_path)
