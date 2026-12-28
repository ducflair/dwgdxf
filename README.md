# dwgdxf

DWG (R13–R2018) to DXF converter powered by [acadrust](https://github.com/hakanaktt/acadrust) and WebAssembly.

## Python (`uv` + WASI)

```bash
uv add "dwgdxf @ git+https://github.com/ducflair/dwgdxf.git"
```

```python
from dwgdxf import convert_dwg_to_dxf

dxf_bytes = convert_dwg_to_dxf(dwg_bytes)
```

```bash
uvx dwgdxf drawing.dwg drawing.dxf
```

## JavaScript / TypeScript

```bash
npm install dwgdxf
```

```ts
import { init, convertDwgToDxf } from 'dwgdxf';

await init();
const dxfBytes = await convertDwgToDxf(dwgBytes);
```

By default a single undecodable record fails the whole conversion. Failsafe mode skips such records and reports them:

```ts
const { dxf, skippedRecords, diagnostics } = await convertDwgToDxf(dwgBytes, { failsafe: true });
```
