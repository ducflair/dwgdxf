from __future__ import annotations

from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import ezdxf
import pytest
from wasmtime import wat2wasm

from dwgdxf import DwgConversionError, DwgConverter, convert_dwg_to_dxf, convert_file
from dwgdxf.cli import main as cli_main

FIXTURES_DIR = Path(__file__).resolve().parent / "fixtures"
DWG_FIXTURES = sorted(
    p for p in FIXTURES_DIR.iterdir() if p.is_file() and p.suffix.lower() == ".dwg"
)


@pytest.mark.parametrize("dwg_path", DWG_FIXTURES, ids=lambda p: p.name)
def test_converts_dwg_fixture_to_valid_ascii_dxf(dwg_path: Path, tmp_path: Path) -> None:
    dxf_bytes = convert_dwg_to_dxf(dwg_path.read_bytes())
    assert len(dxf_bytes) > 512
    assert b"SECTION" in dxf_bytes[:256]
    assert b"EOF" in dxf_bytes[-32:]

    out_path = tmp_path / f"{dwg_path.stem}.dxf"
    out_path.write_bytes(dxf_bytes)

    doc = ezdxf.readfile(out_path)
    assert doc.dxfversion is not None
    auditor = doc.audit()
    assert not auditor.has_errors, f"{dwg_path.name} audit errors: {auditor.errors}"


def test_convert_file_and_cli(tmp_path: Path) -> None:
    sample = FIXTURES_DIR / "sample_AC1021.dwg"
    if not sample.is_file():
        pytest.skip("sample_AC1021.dwg not downloaded")

    out_path = tmp_path / "out.dxf"
    returned = convert_file(sample, out_path)
    assert returned == out_path
    assert out_path.is_file()
    doc = ezdxf.readfile(out_path)
    assert len(doc.modelspace()) > 0

    cli_out = tmp_path / "cli_out.dxf"
    rc = cli_main([str(sample), str(cli_out)])
    assert rc == 0
    assert cli_out.read_bytes() == out_path.read_bytes()


def test_input_validation_and_error_messages() -> None:
    with pytest.raises(TypeError):
        convert_dwg_to_dxf("not bytes")  # type: ignore[arg-type]

    with pytest.raises(DwgConversionError, match="at least 6 bytes"):
        convert_dwg_to_dxf(b"")

    with pytest.raises(DwgConversionError, match="Invalid DWG header"):
        convert_dwg_to_dxf(b"  0\nSECTION\n")

    with pytest.raises(DwgConversionError, match="Failed to read DWG"):
        convert_dwg_to_dxf(b"AC1009\x00\x00\x00\x00")


def test_wasm_buffers_above_signed_i32_range(tmp_path: Path) -> None:
    # One page above 2 GiB holds both buffers without a large DWG fixture.
    wasm_path = tmp_path / "high-pointers.wasm"
    wasm_path.write_bytes(wat2wasm("""
        (module
            (memory (export "memory") 32769)
            (func (export "dwgdxf_alloc") (param i32) (result i32)
                i32.const 0x80000000)
            (func (export "dwgdxf_free") (param i32 i32))
            (func (export "dwgdxf_convert") (param $ptr i32) (param $len i32) (result i32)
                i32.const 0x80008000
                local.get $ptr
                local.get $len
                memory.copy
                i32.const 0)
            (func (export "dwgdxf_output_ptr") (result i32) i32.const 0x80008000)
            (func (export "dwgdxf_output_len") (result i32) i32.const 6)
            (func (export "dwgdxf_output_clear")))
    """))

    assert DwgConverter(wasm_path).convert(b"AC1032") == b"AC1032"


def test_reusable_converter_recovers_after_error_and_supports_limits() -> None:
    converter = DwgConverter(memory_limit_bytes=256 * 1024 * 1024)
    with pytest.raises(DwgConversionError):
        converter.convert(b"AC1032corrupt")

    sample = FIXTURES_DIR / "sample_AC1018.dwg"
    if sample.is_file():
        dxf = converter.convert(sample.read_bytes())
        assert b"EOF" in dxf[-32:]

    tiny_fuel = DwgConverter(fuel_limit=10)
    with pytest.raises(DwgConversionError, match="WASM runtime error"):
        tiny_fuel.convert(b"AC1032" + b"\x00" * 64)


def test_concurrent_conversions_with_shared_converter() -> None:
    sample = FIXTURES_DIR / "sample_AC1027.dwg"
    if not sample.is_file():
        pytest.skip("sample_AC1027.dwg not downloaded")

    dwg_bytes = sample.read_bytes()
    converter = DwgConverter()

    with ThreadPoolExecutor(max_workers=4) as pool:
        results = list(pool.map(lambda _: converter.convert(dwg_bytes), range(8)))

    assert all(r == results[0] for r in results)
