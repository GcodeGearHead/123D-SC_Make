# Plugin regression cases

The JSON files exercise the plugin through `solidcraft-cli plugin test` on scratch designs. The box, sloped prism, curved concave prism, and small-gap mesh are copied from `assets/test_files` so the cases can run independently. `cat_model.sc` was imported from `../assets/test_files/Low_Poly_Cat.stl`; its attribution and CC BY-NC 4.0 terms are documented in [the test-file README](../assets/test_files/README.md).

`box-coincident-sets.json` checks coincident-slice reuse through the output body count. `box-partial-coincident-sets.json` checks partial overlap between differently spaced sets.

The 6 mm cat case uses the existing attributed cat mesh, uniformly scaled 3× and converted to a solid in SolidCraft. It checks that all 30 requested layers are generated.

The hollowing cases cover a box and a curved concave solid, including Z-only and combined slice rotations so cavity profiles remain present.

The interlocking box cases check perpendicular slot width and removed area, angled grids with multiple joints, and invalid fit settings. The concave cases check 42 half-laps with zero kerf, no remaining interference and an export with weak-wall warnings. The cat cases exercise tilted interlocking, keeping the model and editable layout when errors withhold export, and explicitly accepting those errors to write files. The model-only cases check that Run keeps slices and ignores sheet settings when the layout and file exports are off. The editable-sheet case checks that the default layout creates cut and guide sketches with no files. The hollow-box case checks explicit DXF export with the layout off. Rust tests check independent island splits, gaps in shared material, and rejection of slots that sever stock.

The regression cases also cover stock presets, uniform and per-axis sizing, fit tolerance, material utilization, and the contour nesting export mode. Contour clearance and interior label placement have focused Rust tests in `src/lib.rs`. The two-sheet vector export and preview-only cases check optional outputs and filenames. The writer test in `src/sheet_export.rs` checks page dimensions, closed paths, and rotated labels in SVG, PDF, and EPS. See the [build instructions](../README.md#build-from-source) and [roadmap](../ROADMAP.md).

Run from the repository root after building:

```powershell
'{"max_host_calls":5000}' | Set-Content -Encoding ascii "$env:TEMP/solidcraft-plugin-limits.json"
solidcraft-cli plugin test dist\stacked-slice --require-cases --plugin-limits "$env:TEMP/solidcraft-plugin-limits.json"
```

`cat_model_moved.sc` shifts the imported cat occurrence to exercise the component-local to world transform used by section prechecks.

The maintainer manually verified closed outlines, DXF layers, and every DXF output mode in representative CAD and laser/CAM software, and verified PDF and EPS import in CAM software.

## Desktop assembly check

1. Open [cat_model.sc](cat_model.sc) in SolidCraft. Use one slice direction with **Slice distribution** set to **count**, **Requested slice count** set to **3**, 3 mm material, and the default rotation (X 0°, Y 0°, Z 90°).
2. With live **Preview** on, set **Assembly preview step** to **1** to show the first part. Increase the step to add one part at a time. Set it to **0** for the full stack.
3. Click **Run**. The final two islands, `A-3.1` and `A-3.2`, should be bright red under **Stacked Slice Output**. The preview tint may mask the body colors.

The [host fixture](cat-assembly-warning.json) checks both warning IDs and verifies that a nonzero preview step still exports all six parts. A focused Rust test checks that edge contact and overlap through an opening do not count as material overlap.
