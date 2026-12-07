<div align="center">

# 123D-SC_Make

**A stacked-slice plugin for SolidCraft**

![123D-SC_Make banner](assets/images/123D-SC_MAKE-Banner.png)

</div>

123D-SC_Make recreates the stacked-slice workflow from Autodesk 123D Make in SolidCraft. It turns a solid or mesh into material-thickness slabs, previews the slices, and exports nested DXF layouts.

## Project status

Version 0.6.17 preserves hollow cavities in generated slices, supports Z-only slice rotation with hollowing, and asks users to convert mesh bodies to solids before hollowing. It also replaces the plugin icon with an optimized version of the supplied SVG. The plugin provides independent stacked-slice sets, optional dowel-hole connections, per-direction slice omission, section diagnostics, transformed-mesh prechecks, coincident-plane reuse, labeled parts, and three DXF output modes. Slot cutting remains disabled. Nesting is still based on bounding rectangles, and there is no 2D sheet preview. Curved and radial slicing, folded panels, and animated assembly guidance remain future work.

See [ROADMAP.md](ROADMAP.md) for planned work.

## Download and install

SolidCraft 0.55.0 or later is required.

1. Download the [Stacked Slice DXF 0.6.17 package](dist/stacked-slice.zip).
2. In SolidCraft, open **Preferences → Plugins → Install plugin**, select the ZIP, and approve the requested `exports` folder write permission.
3. Keep the standard **Max plugin host calls** setting at 256 or higher; the package stays within the default limit.

## What it does

- Slices a selected solid or mesh into material-thickness slabs. The optional second direction has independent count/spacing and Euler rotation settings; the first set defaults to 90° about world Z and the second to 90° about world X.
- Optionally removes one or more picked faces and hollows the selected body inward at a user-set wall thickness before slicing. This is the first section in the plugin dialog.
- Calculates automatic spacing from the body's projected extent and shows the maximum possible slice count. Spacing cannot be less than the material thickness.
- Previews disconnected cross-section islands as separate bodies.
- Transforms mesh vertices from component-local into world coordinates before checking intersections; skips layers that miss the model and nudges planes slightly when they coincide with mesh vertices or edges.
- Reports empty and invalid sections and flags slices whose projected profile span is thinner than the material thickness. Thinness uses a conservative estimate from each generated slab's bounding box and is a warning, not a full structural or manufacturability check. Enter 1-based slice numbers or ranges to omit independently in each active direction, for example `2,5-7`.
- Optionally adds kerf-compensated round dowel holes to the first slice set when the second set is disabled. It plans two spaced holes per island where geometry allows, looks for shared indexing holes across neighboring slices, and keeps and highlights islands that cannot meet those conditions.
- Packs slice profiles using bounding rectangles, permits 90-degree rotation, and observes part spacing and sheet margins. Stock size starts at 400 mm and expands as needed to fit the largest part.
- Independently enables three export modes by default: separate DXFs per sheet, one combined model-space DXF with sheets side by side, and a ZIP of per-sheet DXFs.
- Writes outlines on the red `OUTLINE` layer, openings and dowel holes on the blue `HOLES` layer, and non-cutting labels on `GUIDE`. Labels use assembly identifiers such as `A-1`, `B-1`, and island suffixes such as `A-1.1`; the combined DXF includes a sheet-to-model map.
- Moves generated slice and dowel features into a `Stacked Slice Output` component while preserving their world positions.

**Half-lap slot cutting is not included.** The two directions are sliced independently; they are not automatically notched or interlocked. Dowel holes are a separate option and are available only when the second slice set is disabled.

## Current limits

Nesting uses conservative part bounding rectangles rather than contour-aware packing. The plugin does not preview the 2D sheet layout, report material utilization, or provide animated assembly steps. PDF/EPS and sliced STL/OBJ export, radial/curved slicing, folded panels, and angled 3D slices are not implemented.

![SolidCraft plugin preview](assets/images/App_Preview.png)

## Use the plugin

1. Open a design containing one solid or mesh. If it contains more than one body, enter the body name in the plugin dialog.
2. To hollow the model first, enable **Hollow model before slicing**, pick the face(s) to remove, and set the inward wall thickness. Then set the material thickness and first slice direction. Choose either a requested count or a slice spacing.
3. Optionally enable the second slice direction and set its distribution and Euler rotation independently. In **Omit slices (A)** or **Omit slices (B)**, enter optional 1-based slice numbers/ranges such as `2,5-7` to skip.
4. Preview the slices. Review the returned diagnostics for empty/invalid sections and thin-profile warnings. The preview creates temporary slabs in the design; closing the preview discards them.
5. To export, enter the stock sheet width and height, choose an output mode, and run the plugin.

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
solidcraft-cli plugin check dist\stacked-slice.zip
```

The installable archive is written to `dist/stacked-slice.zip`. The manifest and WIT component format are checked by `solidcraft-cli plugin check` before installation. After a successful build, the build script updates the `Available in` heading in `ROADMAP.md` from the version in the packaged `plugin.json`.

Run the plugin regressions against the package folder after building:

```powershell
solidcraft-cli plugin test dist\stacked-slice --require-cases
```

The cases cover the reported cat angles, both slice sets, the curved concave reference, and coincident-plane reuse. The package requests the CLI's standard 256 host calls.

## License

[LICENSE](LICENSE) for the MIT license.

## Test model attribution

`assets/test_files/Low_Poly_Cat.stl` is a noncommercial test/reference model under CC BY-NC 4.0. See its [attribution and license details](assets/test_files/README.md). It is not covered by the repository's MIT license and is not included in the plugin ZIP.
