# Plugin regression cases

The JSON files exercise the plugin through `solidcraft-cli plugin test` on scratch designs. The box, sloped prism, curved concave prism, and small-gap mesh are copied from `assets/test_files` so the cases can run independently. `cat_model.sc` was imported from `../assets/test_files/Low_Poly_Cat.stl`; its attribution and CC BY-NC 4.0 terms are documented in [the test-file README](../assets/test_files/README.md).

`box-coincident-sets.json` checks coincident-slice reuse through the output body count. `box-partial-coincident-sets.json` checks partial overlap between differently spaced sets.

The 6 mm cat case uses the existing attributed cat mesh, uniformly scaled 3× and converted to a solid in SolidCraft. It checks that all 30 requested layers are generated.

The hollowing cases cover a box and a curved concave solid, including Z-only and combined slice rotations so cavity profiles remain present.

The regression cases also cover stock presets, uniform and per-axis sizing, fit tolerance, material utilization, and the contour nesting export mode. Contour clearance and interior label placement have focused Rust tests in `src/lib.rs`. The two-sheet vector export and preview-only cases check optional outputs and filenames. The writer test in `src/sheet_export.rs` checks page dimensions, closed paths, and rotated labels in SVG, PDF, and EPS. See the [build instructions](../README.md#build-from-source) and [roadmap](../ROADMAP.md).

Run from the repository root after building:

```powershell
solidcraft-cli plugin test dist\stacked-slice --require-cases
```

`cat_model_moved.sc` shifts the imported cat occurrence to exercise the component-local to world transform used by section prechecks.

The maintainer manually verified closed outlines, DXF layers, and every DXF output mode in representative CAD and laser/CAM software, and verified PDF and EPS import in CAM software.
