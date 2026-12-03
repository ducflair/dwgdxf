"""Command-line interface for the Python dwgdxf WASI converter."""

from __future__ import annotations

import argparse
from pathlib import Path
import sys
from typing import Sequence

from dwgdxf import DwgConversionError, convert_dwg_to_dxf


def main(argv: Sequence[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        prog="dwgdxf",
        description="Convert DWG files to DXF via sandboxed WASI WebAssembly.",
    )
    parser.add_argument(
        "input",
        help="Input DWG path, or '-' to read DWG bytes from stdin.",
    )
    parser.add_argument(
        "output",
        nargs="?",
        help="Output DXF path (defaults to input with .dxf suffix, or '-' for stdout).",
    )
    parser.add_argument(
        "--wasm",
        dest="wasm_path",
        default=None,
        help="Optional override path to dwgdxf_wasi.wasm.",
    )
    args = parser.parse_args(argv)

    try:
        if args.input == "-":
            dwg_bytes = sys.stdin.buffer.read()
            default_stdout = True
        else:
            src = Path(args.input)
            if not src.is_file():
                print(f"Error: input file not found: {src}", file=sys.stderr)
                return 1
            dwg_bytes = src.read_bytes()
            default_stdout = False

        dxf_bytes = convert_dwg_to_dxf(
            dwg_bytes,
            wasm_path=args.wasm_path,
        )

        if args.output == "-" or (args.output is None and default_stdout):
            sys.stdout.buffer.write(dxf_bytes)
            sys.stdout.buffer.flush()
        else:
            dst = (
                Path(args.output)
                if args.output is not None
                else Path(args.input).with_suffix(".dxf")
            )
            dst.parent.mkdir(parents=True, exist_ok=True)
            dst.write_bytes(dxf_bytes)
        return 0
    except DwgConversionError as exc:
        print(f"Conversion failed: {exc}", file=sys.stderr)
        return 1
    except OSError as exc:
        print(f"I/O error: {exc}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
