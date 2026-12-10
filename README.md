<div align="center">

# 123D-SC_Make

**A stacked-slice plugin for SolidCraft**

![123D-SC_Make banner](assets/images/123D-SC_MAKE-Banner.png)

</div>

123D-SC_Make recreates the stacked-slice workflow from Autodesk 123D Make in SolidCraft. It turns a solid or mesh into material-thickness slabs, previews the slices, and exports nested DXF layouts.

## Project status

Version 0.6.25 adds a single-direction assembly preview, bright red overlap warnings, and reorganized dialog sections. The package requests up to 5,000 host calls per invocation.

See the [roadmap](ROADMAP.md) for completed and planned work, and the [regression cases](tests/README.md) for validation details.

## Download and install

SolidCraft 0.55.0 or later is required.

1. Download the [Stacked Slice DXF 0.6.25 package](dist/stacked-slice.zip).
2. In SolidCraft, open **Preferences → Plugins → Install plugin**, select the ZIP, and approve the requested `exports` folder write permission.
3. Set **Max plugin host calls** to at least 5,000 in **Preferences → Plugins**.

## What it does

- Slices a selected solid or mesh into material-thickness slabs. The optional second direction has independent count/spacing and Euler rotation settings; the first set defaults to 90° about world Z and the second to 90° about world X.
- Optionally removes one or more picked faces and hollows the selected body inward at a user-set wall thickness before slicing. This is the first section in the plugin dialog.
- Calculates automatic spacing from the body's projected extent and shows the maximum possible slice count. Spacing cannot be less than the material thickness.
- Previews disconnected cross-section islands as separate bodies. For a single slice direction, use **Assembly preview step** to reveal one more labeled part at each step. Use 0 for the complete model. Run always exports every included part.
- In a single-direction stack, preview and Run warn when a part has no projected material overlap with any part in the preceding generated layer. The first generated layer is the base. Omitted and empty layers are skipped. Affected bodies are bright red in the output component after Run. SolidCraft’s preview tint can cover the warning color. CLI results list the DXF part IDs. The check uses the section profiles, including openings.
- Transforms mesh vertices from component-local into world coordinates before checking intersections; skips layers that miss the model and nudges planes slightly when they coincide with mesh vertices or edges.
- If a fitted section fails, retries from the intersecting triangles at the same slice plane when they form closed loops.
- Reports empty and invalid sections and flags slices whose projected profile span is thinner than the material thickness. Thinness uses a conservative estimate from each generated slab's bounding box and is a warning, not a full structural or manufacturability check. Enter 1-based slice numbers or ranges to omit independently in each active direction, for example `2,5-7`.
- Optionally adds kerf-compensated round dowel holes to the first slice set when the second set is disabled. It plans two spaced holes per island where geometry allows, looks for shared indexing holes across neighboring slices, and keeps and highlights islands that cannot meet those conditions.
- Set **Laser kerf** to the full cut width and **Joint fit tolerance** to a signed diameter adjustment. The dowel cut diameter is dowel diameter plus fit tolerance minus kerf. Positive fit tolerance loosens the fit. Negative fit tolerance tightens it. These controls currently affect dowel holes only.
- Packs slice profiles using bounding rectangles, permits 90-degree rotation, and observes part spacing and sheet margins. Stock size starts at 400 mm and expands as needed to fit the largest part.
- Choose **Nesting method → contours** to try packing parts closer together while preserving clearance and sheet margins. It checks supported exterior contours at 0° and 90°, uses bounding rectangles for other shapes, and treats internal holes as occupied. The search keeps a change only when it saves a sheet. The export result includes the number of sheets saved.
- Reports material utilization in the export result and on each DXF’s GUIDE layer. The percentage uses the full stock area, including margins, and subtracts cutouts and dowel holes from part area. Sheets with unclosed cut contours report utilization as unavailable.
- Independently enables three export modes by default: separate DXFs per sheet, one combined model-space DXF with sheets side by side, and a ZIP of per-sheet DXFs.
- Writes outlines on the red `OUTLINE` layer, openings and dowel holes on the blue `HOLES` layer, and non-cutting labels on `GUIDE`. Labels use assembly identifiers such as `A-1`, `B-1`, and island suffixes such as `A-1.1`; the combined DXF includes a sheet-to-model map.
- Moves generated slice and dowel features into a `Stacked Slice Output` component while preserving their world positions.

**Half-lap slot cutting is not included.** The two directions are sliced independently; they are not automatically notched or interlocked. Dowel holes are a separate option and are available only when the second slice set is disabled.

## Current limits

Rectangular nesting is the default. Contour nesting uses a bounded search and may miss layouts that would use fewer sheets. The 2D preview opens as an SVG in a browser. Sliced STL/OBJ export, radial/curved slicing, folded panels, and angled 3D slices remain planned.

![SolidCraft plugin preview](assets/images/App_Preview.png)

## Use the plugin

1. In **Setup**, select a solid or mesh by name if the design contains multiple bodies. For a solid, optionally enable **Hollow model before slicing**, pick the faces to remove, and set the wall thickness. For a single slice direction, you can also enable dowel holes and set the dowel diameter here.
2. In **Scaling**, choose **Uniform** to set the solid’s longest dimension or **Per axis** to set X, Y, and Z separately. Scaling uses the original bounding-box center and applies after hollowing, so it also scales the wall thickness.
3. In **Slice Direction 1**, choose count or spacing and set the Euler rotations. Enable **Slice Direction 2** for a second independently configured set. Enter optional 1-based omissions such as `2,5-7` in the relevant direction.
4. In **Manufacturing**, choose the material thickness, stock and nesting settings, and kerf and fit for dowel holes.
5. In **Assembly**, turn on live **Preview** and increase **Assembly preview step** one at a time for a single direction. Use `0` to show the full stack. To see the overlap warning on a reference design, follow the [cat assembly check](tests/README.md#desktop-assembly-check).
6. In **Export**, select the formats you want and click **Run**. Unsupported islands are bright red under **Stacked Slice Output**.

Enable **2D layout preview (SVG)** and open `<prefix>-layout.svg` from the exports folder to review the sheets, margins, part labels, and utilization. To write only the preview file, clear the DXF, PDF, and EPS options. Run still performs the normal slice operation in SolidCraft.

The maintainer verified DXF scale and units in LightBurn, closed outlines and layers across representative CAD and laser/CAM software, all three DXF output modes, and PDF and EPS import in CAM software.

**PDF sheets** writes one full-size page per sheet to `<prefix>-all-sheets.pdf`. **EPS sheets** writes a separate `<prefix>-sheet-NNN.eps` for each sheet. Both use red outlines, blue holes, and green part labels. Keep PDF printing at actual size to preserve scale. PDF supports stock up to 5,080 mm per side.

For dense meshes, use **Reduce Mesh** in SolidCraft and enter the reduced copy’s name in the plugin. To repair an open or invalid mesh, use **Convert Mesh** with **Repair** if your SolidCraft version offers it, then select the resulting solid. [SolidCraft mesh commands](https://github.com/tangency-labs/solidcraft/blob/main/docs/features.md#mesh)

The spacing for either set cannot be less than the material thickness. Euler rotations are applied about world X, then Y, then Z. Z also turns the section plane frame around its normal. A single enabled direction produces only that slice set.

The plugin writes exports through its approved `exports` folder. Choose the destination folder when SolidCraft asks for the plugin's file-write grant.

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
