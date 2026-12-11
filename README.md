<div align="center">

# 123D-SC_Make

**A stacked-slice plugin for SolidCraft**

![123D-SC_Make banner](assets/images/123D-SC_MAKE-Banner.png)

</div>

123D-SC_Make brings stacked and interlocked slicing from Autodesk 123D Make to SolidCraft. It turns a solid or mesh into flat parts for fabrication.

## Project status

Version 0.6.32 reports interlock errors and measured weak stock under Assembly before Run. The package requests up to 5,000 host calls per invocation.

[Functionality guide](Functionality.md) · [Roadmap](ROADMAP.md) · [Regression cases](tests/README.md) · [Support](SUPPORT.md)

## Download and install

SolidCraft 0.55.0 or later is required.

1. Download the [Stacked Slice DXF 0.6.32 package](dist/stacked-slice.zip).
2. In SolidCraft, open **Preferences → Plugins → Install plugin**, select the ZIP, and review the requested permissions. The file-command grant creates editable sheet sketches. The `exports` folder grant enables file exports.
3. Set **Max plugin host calls** to at least 5,000 in **Preferences → Plugins**.

## What it does

- Slice a model into a single stack with optional dowels or two interlocking sets with half-lap joints.
- Preview the parts, check for assembly issues, and generate the sliced model in SolidCraft.
- Nest the parts on stock sheets and create editable cut sketches in SolidCraft. Optionally write DXF, SVG, PDF, or EPS files.

[Read the full functionality guide](Functionality.md).

## Use the plugin

1. Open **Stacked Slice DXF** and choose the body in **Setup**. Set the finished size under **Scaling** if needed.
2. Set the count or spacing under **Slice Direction 1**. Enable **Slice Direction 2** for interlocking. Choose stock and fit settings under **Manufacturing**.
3. Review the preview and **Assembly** checks, then click **Run**.
4. To edit the generated sheets, expand **Nested Sheet DXF** in the Browser. Edit a **Sheet … Cut** sketch and use **Save As DXF**. [Editable sheet workflow](Functionality.md#editable-sheets-in-solidcraft)

![SolidCraft plugin preview](assets/images/App_Preview.png)

## Build from source

Requirements:

- Rust stable with the `wasm32-unknown-unknown` target
- [`wasm-tools`](https://github.com/bytecodealliance/wasm-tools)
- `solidcraft-cli` from the target SolidCraft release

From the repository root, build and check the package:

```powershell
powershell -ExecutionPolicy Bypass -File scripts\build.ps1
'{"max_host_calls":5000}' | Set-Content -Encoding ascii "$env:TEMP/solidcraft-plugin-limits.json"
solidcraft-cli plugin check dist\stacked-slice.zip --plugin-limits "$env:TEMP/solidcraft-plugin-limits.json"
```

The installable archive is written to `dist/stacked-slice.zip`. The manifest and WIT component format are checked by `solidcraft-cli plugin check` before installation. After a successful build, the build script updates the `Available in` heading in `ROADMAP.md` from the version in the packaged `plugin.json`.

Run the plugin regressions against the package folder after building:

```powershell
solidcraft-cli plugin test dist\stacked-slice --require-cases --plugin-limits "$env:TEMP/solidcraft-plugin-limits.json"
```

The [regression cases](tests/README.md) include both slice directions, coincident-plane reuse, and the overlap warning. The same 5,000-call ceiling applies to both CLI commands.

## License

[LICENSE](LICENSE) for the MIT license.

## Test model attribution

`assets/test_files/Low_Poly_Cat.stl` is a noncommercial test/reference model under CC BY-NC 4.0. See its [attribution and license details](assets/test_files/README.md). It is not covered by the repository's MIT license and is not included in the plugin ZIP.
