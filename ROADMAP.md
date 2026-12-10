# Roadmap

## Available in 0.6.25

The [0.6.25 package](dist/stacked-slice.zip) passed package inspection and all 32 [regression cases](tests/README.md) on SolidCraft CLI 0.59.0 with a 5,000-call ceiling. Earlier maintainer checks verified DXF scale, outlines, layers, and output modes in CAD and CAM software, plus PDF and EPS import in CAM software.

- Step through a single-direction stack in DXF part order. Parts with no projected material overlap in the preceding generated layer are bright red after Run.
- Organize the dialog into Setup, Scaling, two slice directions, Manufacturing, Assembly, and Export.
- Slice solids and meshes into material-thickness slabs with one or two independently configured directions.
- Optionally remove user-picked face(s) and hollow the selected solid inward at a chosen wall thickness before slicing; section profiles preserve the cavity under all slice rotations. Mesh bodies show a prompt to convert to solid first.
- Use the supplied cat-and-slices SVG as the plugin icon (optimized to meet host icon limits).
- Set each active direction by count or spacing and Euler rotation; automatic spacing follows the projected body extent, and the dialog reports the maximum possible count.
- Preview disconnected section islands as separate bodies.
- Transform mesh vertices into world coordinates before prechecking slice intersections; skip empty layers and nudge planes away from mesh vertices/edges (0.6.14).
- Recover failed fitted sections from closed tessellated contours at the same slice plane.
- Report empty and invalid sections; flag potentially thin profiles using a conservative projected bounding-box estimate. Omit numbered slices independently in either active direction.
- Optionally add kerf-compensated round dowel holes to the first slice set when the second set is off. The planner seeks two spaced holes per island and shared indexing locations across neighboring slices; islands that cannot meet those conditions are retained, highlighted, and named in warnings.
- Choose stock-sheet presets and material-thickness profiles, or supply custom values.
- Resize a solid to a target longest dimension or specific X, Y, and Z dimensions.
- Set kerf and signed fit tolerance for round dowel holes. Mesh preparation guidance points to SolidCraft’s Reduce Mesh and Convert Mesh commands.
- Nest profiles using bounding rectangles, with 90-degree rotation, part spacing, and margins. Stock dimensions start at 400 mm and grow to fit the largest part.
- Optionally compact the rectangular layout using exterior contour clearance checks to save sheets.
- Report material utilization from exported cut contours and exclude holes from part area. Include each sheet’s percentage in the DXF guide text.
- Independently enable per-sheet DXFs, one combined model-space DXF with sheets side by side, and a ZIP of per-sheet DXFs.
- Export outlines, openings and dowel holes, and non-cutting guides on separate color-coded layers. Add part labels, assembly identifiers, island suffixes, and a sheet-to-model map in the combined DXF.
- Move generated slice and dowel features into a `Stacked Slice Output` component within the feature tree while preserving world positions.

## Current limits

| Area | Current limitation |
|---|---|
| Interlocking | Half-lap slots between slice directions are not implemented. Dowel holes are a separate option and only work with the second direction disabled. |
| Nesting | Contour nesting uses a bounded search and treats internal holes as occupied. The 2D sheet preview opens in a browser. |
| Assembly | Manual stepping is available in one direction. Two-direction assembly, animation, and broader structural checks remain planned. |
| Construction modes | Radial slicing, curved slicing, folded panels, and angled 3D slices are not implemented. |
| Export | PDF and EPS contain cut paths and part labels. Sliced STL/OBJ export remains planned. |

## Next Planned Feature Timeline

> [!NOTE]
> The completed items below track package manifests and matching implementations. Keep the package, README, and this roadmap in sync for each release.

### Step-by-step implementation checklist for 123D Make parity

Keep the current workflow stable while new algorithms are developed behind separate options. A feature is complete only after its preview, export, and assembly behavior have been checked.

#### Phase 1 — Stabilize slicing and preview

- [x] Create repeatable reference designs for a box, a sloped form, a concave form, and a mesh with small profile gaps.
- [x] Avoid a redundant `sketch.loose_ends.tie` host call when a fitted section profile is already tied (included in 0.6.13).
- [x] Transform mesh prechecks from component-local into world coordinates so moved/scaled components do not pass empty planes to section fitting (0.6.14).
- [x] Reuse coincident slice planes across matching direction sets to avoid duplicate section, sketch, repair, and extrusion host calls (0.6.15).
- [x] Confirm preview cleanup follows SolidCraft's dialog contract: previews run in disposable scratch sessions that are discarded on cancellation or replaced inputs; errors roll back the run. [Host preview contract](https://github.com/tangency-labs/solidcraft/blob/main/docs/plugins.md#preview). Direct CLI `plugin.run` calls with `preview: true` are committed runs and do not test dialog cleanup.
- [x] Validate one and two slice directions across the reference designs at practical counts; maintainer validated both directions for every model, and all 17 regression cases pass under the standard 256-call limit (0.6.15).
- [x] Report empty and invalid sections, flag potentially thin profiles using a conservative bounding-box estimate, and allow individual slices to be omitted by 1-based number or range per direction.

#### Phase 2 — Model and material setup

- [x] Use SolidCraft solid/mesh bodies and allow a body name when a design contains multiple bodies.
- [x] Accept custom sheet dimensions and margins; start at 400 mm minimum and expand the sheet to fit the largest part.
- [x] Apply kerf compensation to dowel-hole diameter.
- [x] Add reusable stock-sheet presets and material-thickness profiles.
- [x] Add final-size controls for uniform and per-axis scaling where SolidCraft's API permits safe body resizing.
- [x] Add general kerf/fit-tolerance controls for future joints, and document where compensation is applied.
- [x] Offer mesh simplification or repair only when supported by SolidCraft, or link to host tools.
- [x] Add an optional first-step hollowing operation that removes picked face(s), shells the selected solid, and preserves hollow section profiles; prompt to convert mesh bodies first (0.6.17).

#### Phase 3 — Slice controls

- [x] Configure count/spacing and Euler rotation independently for two slice sets; the second set is optional. Euler Z rotates the section plane within its normal direction.
- [x] Derive automatic spacing from projected body extent, enforce material-thickness minimum spacing, and report the maximum possible count.
- [x] Preview disconnected section islands as separate bodies and highlight/name islands that cannot satisfy dowel-placement checks.
- [ ] Add a draggable slice-plane gizmo when SolidCraft exposes plugin viewport drag events and lets them update command dialog fields. SolidCraft 0.59.0 and the current public plugin API lack this binding. Use the independent numeric Euler controls and live preview for both slice sets. [SolidCraft plugin API](https://github.com/tangency-labs/solidcraft/blob/main/docs/plugins.md#computed-fields-with-an-optional-dialog-hook)
- [x] Allow users to omit individual slices by 1-based number or range independently for each direction.
- [x] Report empty/invalid sections and flag potentially thin slices using a conservative bounding-box estimate; structural support analysis remains future work.

#### Phase 4 — Nesting and 2D production files

- [x] Pack bounding rectangles on custom sheets with margins, spacing, and 90-degree rotation.
- [x] Grow undersized stock dimensions to fit the largest part plus margins.
- [x] Offer separate per-sheet DXFs, a combined model-space DXF, and a ZIP of per-sheet DXFs as independent options.
- [x] Place cut contours, openings/dowel holes, and non-cutting guides on separate DXF layers.
- [x] Add centered part and assembly labels, island subassembly suffixes, and a combined-DXF sheet-to-model map.
- [x] Report material utilization per sheet and across all exported sheets.
- [x] Implement optional contour-aware nesting with clearance checks and rectangular fallback.
- [x] Add an SVG layout preview with part labels, stock margins, and utilization.
- [x] Verify DXF scale and units in LightBurn (maintainer verified).
- [x] Verify closed outlines, DXF layers, and the remaining output modes in representative CAD and laser/CAM software (maintainer verified).
- [x] Add full-scale vector PDF and EPS output. Confirmed page dimensions and rendering with Poppler and Ghostscript.
- [x] Verify PDF and EPS imports in LightBurn or equivalent CAM software (maintainer verified).

#### Phase 5 — Assembly guidance and diagnostics

- [x] Generate stable identifiers such as `A-1`, `B-1`, and island suffixes such as `A-1.1`.
- [x] Include sheet-to-model mapping and slice-axis direction in the combined DXF.
- [x] Keep islands with unsafe/incomplete dowel layouts and name/highlight them in preview warnings.
- [ ] Add an ordered 3D assembly guide or step preview that builds the model one part at a time. Single-direction stepping shipped in 0.6.25 and was verified on the headless host. Live dialog validation remains pending.
- [ ] Add general structural diagnostics for unsupported stacked pieces and ambiguous assembly beyond dowel checks. The 0.6.25 single-direction check reports parts whose profiles have no material overlap with the preceding generated layer. Wider structural and ambiguous-assembly checks remain open.

#### Phase 6 — Interlocked slices

- [ ] Specify supported slice-set relationships and insertion directions before implementing cuts.
- [ ] Calculate half-lap intersections using material thickness, kerf, and fit tolerance.
- [ ] Reject or flag slots that break outlines, create unmanufacturable slivers, or cannot slide into place.
- [ ] Highlight each slot and mating part in preview; do not generate invalid cuts.
- [ ] Validate on reference designs before exposing slot cutting as an explicit option.

#### Phase 7 — Other 123D Make construction modes

- [ ] Implement radial slices with a configurable axis, rib count, ring spacing, and validated assembly order.
- [ ] Implement curved slices along a controllable path or spine; validate section continuity and manufacturable outlines.
- [ ] Implement folded panels with editable seams, fold lines, and joining tabs.
- [ ] Implement angled 3D slices and validate stock thickness and export geometry.
- [ ] Keep each mode independently selectable and report unsupported or non-manifold input.

#### Phase 8 — Parity and release review

- [ ] Compare implemented modes against 123D Make behavior and document intentional differences or host limitations.
- [ ] Review remaining unit support, material profiles, kerf/tolerance, preview cleanup, assembly steps, and export formats.
- [ ] Confirm responsiveness and host-call use on small, typical, and large reference designs.
- [ ] Update screenshots, installation instructions, known limitations, and the completed checklist for each release.

## Completed

- [x] Package single-direction assembly stepping, bright red overlap warnings after Run, and the regrouped dialog in 0.6.25. Verify the warning fixture and headless preview.

- [x] Add an SVG sheet layout preview and full-scale PDF/EPS cut paths (implemented in 0.6.23).

- [x] Find off-center DXF label positions around concave edges and holes, and rotate labels with their nested parts (included in the 0.6.22 repository package).

- [x] Recover all 30 sections on the scaled, converted cat at 6 mm spacing and thickness (introduced in 0.6.21, included in 0.6.22).

- [x] Add optional contour-aware nesting with clearance checks, rectangular fallback, and sheet-savings reporting (introduced in 0.6.20, included in 0.6.22).

- [x] Report net material utilization in the export result and DXF guides. Exclude cavity regions from hollow DXF part lists so the exported parts match the generated solids (introduced in 0.6.19, included in 0.6.22).

- [x] Add stock and thickness presets, solid final-size controls, dowel fit tolerance, and mesh preparation guidance (introduced in 0.6.18, included in 0.6.22).

- [x] Reuse coincident slice planes across matching direction sets to reduce duplicate geometry work and host calls (0.6.15).
- [x] Preserve hollow cavities in generated slices, including Z-only rotation; guide mesh users to convert to solid; replace icon with supplied SVG-derived artwork (implemented and packaged in 0.6.17).
- [x] Single- and two-direction stacked slicing, preview, and DXF export (0.5.0).
- [x] Optional kerf-compensated, round dowel-hole connections with per-island placement, adjacent-slice indexing, and safety warnings (0.6.6–0.6.13).
- [x] Three independently selectable DXF output modes, DXF layers, part/assembly labels, and combined-DXF sheet mapping (0.6.13).
- [x] 400 mm minimum stock dimensions with automatic fit expansion and 90-degree rectangle packing (0.6.13).
- [x] Per-direction slice omission by 1-based numbers/ranges, plus empty/invalid-section reporting and estimated thin-profile warnings (0.6.13).
- [x] Skip the no-op endpoint-tie command for already-tied section profiles to reduce host calls (0.6.13).


# Original 123D Make goals and current status

Status is noted inline. SolidCraft handles model import; this plugin starts from a selected SolidCraft body.

1. **Model import and mesh preparation**
   - **Host-provided:** Import STL/OBJ using SolidCraft, then select the body in the plugin.
   - **Available:** Scale a solid uniformly or per axis.
   - **Partial:** Face-selected inward hollowing is available before slicing. Mesh simplification, thickening, and shrinkwrapping remain planned, where SolidCraft supports them.

2. **Manufacturing and material settings**
   - **Available:** Stock presets, custom dimensions, margins, part spacing, and automatic minimum fit.
   - **Partial:** Kerf compensation is available for dowel-hole diameter. General joint/slot tolerance compensation is not implemented.

3. **Slicing and construction algorithms**
   - **Complete:** Stacked slices with two independently configured directions.
   - **Planned:** Interlocked half-lap slices, curved slices, radial slices, folded panels, and angled 3D slices.

4. **Slice manipulation and structural analysis**
   - **Partial:** Numeric Euler controls, count/spacing settings, preview, and omission by 1-based slice number/range are available. A draggable viewport gizmo, reordering, and arbitrary individual slice editing are not.
   - **Partial:** Round dowel holes are planned per disconnected island for the first slice set only. Safe placement and neighboring-slice indexing are checked; alternate pin shapes and support while the second direction is enabled are not implemented.
   - **Partial:** Dowel placement failures name and highlight affected islands; empty/invalid sections are reported and potentially thin profiles are flagged by a bounding-box estimate. Single-direction stacks also flag parts with no projected material overlap in the preceding generated layer.
   - **Planned:** Folded-panel seam editing and additional joint types.

5. **2D nesting and assembly visualization**
   - **Partial:** Bounding-rectangle nesting with 90-degree rotation is available. Material-utilization reporting is available. Optional contour-aware packing can reduce sheet count. The SVG preview shows all packed sheets.
   - **Complete:** DXF part labels, assembly identifiers, island suffixes, and a sheet-to-model map in the combined DXF.
   - **Partial:** Manual single-direction assembly steps are available. Animation and two-direction assembly remain planned.

6. **Vector and 3D export**
   - **Complete:** DXF supports separate per-sheet files, one combined model-space file, or a ZIP of per-sheet files, with separate cut, hole, and guide layers. Full-scale vector PDF and EPS exports contain closed cut paths.
