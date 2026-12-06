# Roadmap

## Available in 0.6.6

- Slice solids and meshes into material-thickness slabs.
- Set count or spacing and Euler direction for each of two independent slice sets.
- Preview the generated slabs in SolidCraft.
- Nest cross-section profiles on user-sized sheets and export DXF files.
- Optionally add kerf-compensated round dowel holes to the first slice set, with safe-placement checks and warnings.

## Warnings

| :zap:        Risky setup going on here!  |
|:----------------------------|
|Automatic slot cutting is intentionally disabled in 0.6.6. The optional second direction currently creates a separate slice set; it does not notch or interlock the two sets. Dowel holes are a separate optional feature and are available only when the second slice set is off.|

## Next Planned Feature Timeline

> [!NOTE]
> This roadmap lists the work needed from contributors.

- Add pre-slice mesh repair options such as hollowing, thickening, and shrinkwrapping.
- Improve profile-aware sheet nesting and layout previews.
- Extend dowel connections with other profiles, such as triangular, square, or rectangular pins.
- Add assembly labels that should order of stacking to build model and a sheet-to-model guide.
  - The Naming convention should follow assembly steps. Fro example A-1, A-2 etc.
  - If there are sub assemblies with parts that make sense denote it A-1.1, A-1.2 etc
- Explore other slicing patterns, including radial and curved slices.
- Revisit interlocking slot cuts.
  - The slotting needs to initially model 50% slot on each interfacing slice.
  - The slot needs to be aware of top-down laser cutting direction and evaluate the greater cut profile to ensure the angle fitment works.
  - Ensure slots are never thinner than one material thickness.
- Add UI control to click and drag the slice direction instead of angle field inout

### 🎯 Step-by-step implementation checklist for 123D Make parity

Treat each phase as a release gate. Keep the current 0.6.6 workflow stable while new algorithms are developed behind separate options; only enable a feature by default after its preview, export, and assembly behavior have been checked.

#### Phase 1 — Stabilize the slice and preview foundation

- [ ] Create repeatable reference designs for a box, a sloped form, a concave form, and a mesh with small profile gaps.
- [ ] Reduce host calls by batching geometry operations, reusing section/profile results, and avoiding repeated inspection of unchanged geometry.
- [ ] Verify that preview cleanup works after success, cancellation, and errors, and that running a preview repeatedly does not leave duplicate geometry.
- [ ] Confirm one and two independent slice directions work across the reference designs at practical slice counts within the configured host-call budget.
- [ ] Show clear diagnostics for invalid or empty sections and for slices too small to manufacture; let users omit individual problem slices.

#### Phase 2 — Complete model and material setup

- [ ] Use SolidCraft's existing import and body-selection workflows, and clearly identify the selected body and its units in the plugin.
- [ ] Add final-size controls for uniform and per-axis scaling where SolidCraft's API permits changing the selected body's size safely.
- [ ] Add reusable stock-sheet presets alongside custom sheet width, height, material thickness, and edge margin.
- [ ] Add kerf and fit-tolerance settings with documented units and define which operations apply them; preserve zero-compensation behavior for ordinary stacked-slice outlines.
- [ ] If the host exposes suitable mesh tools, offer simplification and repair settings or link to those tools rather than duplicating them in the plugin.

#### Phase 3 — Finish stacked-slice controls

- [ ] Add a viewport slice-plane gizmo when SolidCraft supports draggable plugin controls; keep numeric Euler controls as the precise fallback.
- [ ] Make distribution, direction, spacing/count, and slice inclusion editable independently for each slice set.
- [ ] Preview slice order and identify thin, disconnected, or unsupported parts before export.
- [ ] Verify that a change to one slice set does not alter the other set's direction, spacing, preview, or export.

#### Phase 4 — Improve nesting and 2D production files

- [ ] Improve sheet packing to rotate parts when allowed, account for margins and part spacing, and report sheets used and material utilization.
- [ ] Add a layout preview with per-sheet navigation and clear part identifiers.
- [ ] Add optional part and assembly labels, separating engraving/marking paths from cut paths in export layers.
- [ ] Verify DXF scale, units, closed outlines, layer names, and multi-sheet output in representative CAD and laser/CNC workflows.
- [ ] Add PDF and EPS output only after their line, layer, and scale behavior has equivalent export checks.

#### Phase 5 — Add assembly guidance and diagnostics

- [ ] Generate stable assembly identifiers from slice set and order (for example, A-1 and B-1), including subassembly identifiers when needed.
- [ ] Show a sheet-to-model part map so each exported outline can be matched to its location in the finished model.
- [ ] Add an ordered assembly guide or step preview that builds the model one part at a time and highlights the corresponding 2D part.
- [ ] Detect and explain likely assembly issues, such as unsupported stacked pieces, ambiguous part labels, or interlocking parts that cannot slide into place.

#### Phase 6 — Reintroduce interlocked slices safely

- [ ] Specify the supported slice-set relationship and insertion direction before implementing cuts.
- [ ] Calculate half-lap intersections from both sets and use the material thickness, kerf, and fit tolerance consistently.
- [ ] Reject or flag slots that are too narrow, break an outline, leave an unmanufacturable sliver, or cannot be assembled from the chosen direction.
- [ ] Add preview highlighting for each slot and its mating part; do not generate cut geometry when the fit or insertion test fails.
- [ ] Validate interlocking on the reference designs, then enable it as an explicit option only after preview and exported DXFs match the validated geometry.

#### Phase 7 — Add the other 123D Make construction modes

- [ ] Implement radial slices with configurable axis, rib count, ring spacing, and intersections; preview and validate assembly order.
- [ ] Implement curved slices with a controllable path or spine, then verify spacing, section continuity, and manufacturable outlines along the path.
- [ ] Implement folded panels by generating low-poly panel nets, user-editable seams, fold lines, and selectable joining tabs.
- [ ] Implement 3D slices with chamfered or angled edges, and check that the resulting parts still fit the selected stock thickness and export correctly.
- [ ] Keep each construction mode independently selectable and report unsupported or non-manifold input conditions before generation.

#### Phase 8 — Close the parity and release checklist

- [ ] Compare every implemented mode against the corresponding 123D Make behavior and record any intentional differences or SolidCraft limitations.
- [ ] Verify metric and inch input/output behavior, stock presets, kerf/tolerance, preview cleanup, labels, assembly steps, and all export formats.
- [ ] Confirm the plugin stays responsive and within its host-call budget on small, typical, and large reference designs.
- [ ] Update screenshots, installation steps, known limitations, and the feature checklist for each tagged release.

## Completed

- [x] Single-direction stacked slicing, preview, and DXF export (0.5.0).
- [x] Two independent slice directions (0.5.0).
- [x] Optional round dowel-hole connections on the first slice set, with kerf compensation and safe-placement warnings (0.6.6).


# High Level Goals from Original

1. Model Import & Mesh Preparation

• 3D File Importing. Support for loading standard 3D mesh formats, primarily .STL and .OBJ, as well as a built-in library of basic starter models.
• Physical Scaling. Controls to set the real-world dimensions (height, width, depth) of the final assembled object in millimeters or inches, either uniformly or per axis.
• Mesh Simplification & Optimization. A "Model Complexity" or facet-reduction slider (e.g., Rough vs. Fine) to reduce polygon counts, which is especially critical for calculating flat surfaces in folded paper models.
• Form Modification. Tools to Hollow out the interior of a solid mesh (to save material and weight), Thicken thin walls, or apply a Shrinkwrap effect to close gaps and simplify geometry.

2. Manufacturing & Material Settings

• Stock Sheet Profiles. A preset manager and custom input fields for raw material dimensions (length, width, and exact thickness) to dictate how 2D parts are nested.
• Kerf & Tolerance Compensation. Slot Offset and Tool Diameter settings to widen or narrow interlocking notches. This accounts for material vaporized by a laser beam or removed by a CNC router bit so pieces fit together tightly.

3. Slicing & Construction Algorithms

The core engine of the software requires six distinct algorithms to convert a 3D volume into 2D parts:
• Stacked Slices. Slices the model into parallel, topographical layers based on material thickness that are glued on top of one another.
• Interlocked Slices. Generates two perpendicular grids of intersecting ribs with automated notches that slot together like a 3D puzzle.
• Curve. Slices the model along non-parallel planes that follow a user-defined curved path or spine.
• Radial Slices. Generates interlocking vertical ribs that fan outward from a central axis, paired with horizontal circular rings.
• Folded Panels. Unfolds a low-poly mesh into flat, contiguous 2D nets (papercraft style) with automated fold lines and assembly tabs.
• 3D Slices. A hybrid preview mode that generates stacked slices with chamfered/angled edges to match the original 3D contour rather than stepping sharply.

4. Slice Manipulation & Structural Analysis

• Slice Direction & Distribution. Interactive 3D gizmos to rotate the slicing planes and controls to adjust slice spacing by exact distance or total slice count.
• Individual Slice Editing. Tools to manually select, move, or delete problematic individual slices (such as tiny, fragile slivers at the edges of a model).
• Alignment Dowels. Automated placement of internal registration holes through stacked layers (with customizable shape, diameter, and position) so builders can align pieces using wooden dowels or pins during gluing.
• Seam & Joint Controls (Folded Panels). Tools to manually add or remove cut seams on a 3D mesh to control how panels unfold, alongside selectable Joint Types (e.g., tongue-and-groove, glue tabs, or rivet holes).
• Error Highlighting. Real-time visual diagnostics that color-code structural flaws—such as blue highlights for floating/unsupported stacked pieces and red highlights for interlocking slices that cannot physically slide together or have broken notches.

5. 2D Nesting & Assembly Visualization

• Automated 2D Nesting. A layout engine that packs all generated 2D shapes onto virtual representations of the user's material sheets to minimize waste.
• Part Labeling. Automatic engraving/etching labels (e.g., X-1, Y-4) placed on each 2D part and its corresponding slot so the user knows where each piece goes.
• Interactive Assembly Steps. A step-by-step animated timeline slider that builds the model piece-by-piece in the 3D viewport, highlighting each active part on the 2D sheet simultaneously.

6. Vector & 3D Export

• 2D Vector Export. Exporting nested cutting sheets as .PDF, .EPS, or .DXF files. Exports must separate cut lines and engraving/label lines by color (e.g., blue for outer cuts, red for etched labels) so laser cutters and CNC software can assign different power/speed settings.
• 3D Mesh Export. Exporting the sliced/faceted geometry back out as an .STL or .OBJ file for 3D printing or rendering.
