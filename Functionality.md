# Functionality

This guide covers Stacked Slice DXF 0.6.32. For installation and a quick start, see the [README](README.md#download-and-install). For planned work, see the [roadmap](ROADMAP.md#next-planned-feature-timeline).

## Model setup and scaling

In **Setup**, choose a SolidCraft body. When the design contains multiple bodies, enter the intended body’s name. The plugin sections solids and meshes. For dense meshes, use SolidCraft’s **Reduce Mesh** and select the reduced copy. For an open or invalid mesh, try **Convert Mesh** with **Repair** if your host version offers that option. [SolidCraft mesh commands](https://github.com/tangency-labs/solidcraft/blob/main/docs/features.md#mesh)

To hollow a solid, enable **Hollow model before slicing**, pick the faces to remove, and set the inward wall thickness. The resulting section profiles preserve cavity openings. Convert a mesh to a solid before hollowing. Under **Scaling**, choose **Uniform** to set the solid’s longest dimension or **Per axis** to set X, Y, and Z independently. Scaling uses the original bounding-box center and runs after hollowing, so it also changes the wall thickness.

## Slice directions and section recovery

**Stacked** slicing uses one direction. Enable **Interlock with a second slice direction** for two angled sets, perpendicular by default. Each direction has independent count or spacing and Euler controls. Rotations apply about world X, Y, and Z in that order. The Z setting also orients the section plane’s 2D frame.

The plugin derives automatic spacing from the body’s extent along the slice direction and displays the maximum count for the selected stock thickness. Spacing is at least one material thickness. To omit planes, enter 1-based numbers or inclusive ranges in either direction, such as `2,5-7`. Separate pieces on the same plane become separate bodies and receive island suffixes such as `A-1.1`.

Mesh prechecks use world coordinates so moved component instances are sliced in place. The plugin skips planes that miss the surface and nudges planes that coincide with mesh vertices. If section fitting fails, it retries at the same plane using closed contours from the intersecting triangles. It reports empty and invalid sections and estimates thin profiles from their projected bounding boxes.

## Dowels, half-laps, and fit

- **Dowels.** With only one direction active, enable dowel connections in **Setup**. The planner tries to fit two spaced round holes per island and shares indexing locations across neighboring slices where possible. If an island cannot meet those conditions, it remains in the output and is identified in the warnings.
- **Half-laps.** For each mating island pair, the plugin divides the shared material along the intersection line into equal lengths, excluding holes and gaps. It cuts complementary slots from opposite ends to the split. The planner tests both entry orientations and can choose separate entry sides for disconnected bodies. Slots on one body keep a common entry side. A valid slot needs walls at its end, must leave its island connected, and must preserve stock needed by other joints.
- **Kerf and fit.** Enter the full cut width as **Laser kerf** and a signed **Joint fit tolerance** under **Manufacturing**. The programmed dowel diameter or slot width is the nominal dimension plus the fit offset minus the kerf. Positive fit loosens the joint and negative fit tightens it. For perpendicular half-laps, the nominal width equals stock thickness. Oblique crossings need wider slots to clear the mating slice across its thickness.

## Preview and assembly

Enable **Preview** to see how the current inputs slice the design. **Run** creates the **Stacked Slice Output** component, with generated slices, slots, and dowel features in their world positions. Part identifiers correspond to the cutting layouts. Direction 1 uses the `A` prefix and Direction 2 uses `B`.

For a single-direction stack, set **Assembly preview step** to `0` for the whole stack or increase it to reveal one labeled part at a time. Run includes every retained part regardless of the preview step. The first generated layer is the base. For each later layer, the plugin checks whether each part overlaps actual material in any part of the preceding generated layer. The check accounts for openings and skips omitted and empty layers. After Run, affected bodies are bright red. SolidCraft’s viewport tint can obscure warning colors during live preview. [Desktop assembly check](tests/README.md#desktop-assembly-check)

### Interlock checks

For two directions, **Assembly → Interlock checks** reports slice IDs with missing joints, separate assemblies, rejected slots, or thin remaining stock when the live section check is available. Thin-stock warnings measure material at the end of a slot or between slots against a target of one sheet thickness. Dense layouts and hollowed models can require Run for the full check.

Run checks the cut solids for interference beyond the kerf and fit allowance, colors affected bodies red, and reports results in SolidCraft’s Messages panel. The sliced model and enabled editable layout remain available for review. Selected file outputs are withheld while unresolved interlock errors remain unless **Allow export with interlock errors** is checked. Weak-stock warnings alone allow export.

## Stock and nesting

Choose a material-thickness profile and stock-sheet preset or enter custom dimensions. Custom stock width and height start at a minimum of 400 mm. If a part exceeds the available area, the sheet grows to fit it plus margins. Part spacing and edge margins apply during packing.

**Rectangles** packs bounding rectangles at 0° or 90°. **Contours** tries to fit supported exterior profiles more tightly at the same rotations, checking spacing and margins and using rectangles as a fallback. It treats internal holes as occupied and keeps a different layout only when it saves a sheet. The export result reports any savings.

Material utilization divides net part area, with openings and dowel holes deducted, by the full stock area including margins. It appears per sheet and for the full job in the export result and appears on each sheet’s DXF guide. If a sheet contains unclosed cut contours, utilization is reported as unavailable.

## Editable sheets in SolidCraft

**Export → Create editable sheet layout** is enabled by default and works independently of the file format checkboxes.

1. Click **Run**, then expand **Nested Sheet DXF** in the SolidCraft Browser.
2. Open and edit the relevant **Sheet … Cut** sketch. Its matching **Guides** sketch holds labels and other non-cutting annotations.
3. Use SolidCraft’s **Save As DXF** on the cut sketch when it is ready. This saves the current edited sketch geometry.

To create just **Stacked Slice Output**, clear the editable layout checkbox and all file formats. To write files at Run, enable the desired formats and approve write access to the destination `exports` folder. [Editable sheet regression case](tests/box-editable-sheet-dxf.json)

## Export formats

File export options start off and can be selected independently. The filenames use the output prefix set in **Export**.

| Option | Output |
|---|---|
| Separate DXF files | One `<prefix>-sheet-NNN.dxf` per stock sheet. |
| Combined DXF with all sheets | `<prefix>-all-sheets.dxf`, with the sheets laid out side by side in model space and a sheet-to-model map. |
| ZIP of separate DXFs | `<prefix>.zip`, containing the per-sheet DXFs. |
| 2D layout preview (SVG) | `<prefix>-layout.svg`, a browser-viewable layout with sheet margins, part labels, and utilization. Enable only this file option to write just the SVG. |
| PDF sheets | `<prefix>-all-sheets.pdf`, with one full-scale page per sheet. Print at actual size. PDF supports stock up to 5,080 mm per side. |
| EPS sheets | One full-scale `<prefix>-sheet-NNN.eps` per sheet. |

DXF uses red `OUTLINE` for exterior cuts, blue `HOLES` for openings and dowel holes, and `GUIDE` for non-cutting labels and annotations. PDF and EPS use red outlines, blue holes, and green part labels. The maintainer verified DXF scale in LightBurn, closed outlines and layers in representative CAD and CAM software, and PDF and EPS import in CAM software. [Roadmap verification](ROADMAP.md)

## Current limits

- Interlock checks cover connectivity, rejected slots, thin remaining stock, and solid interference. Full insertion-path and structural strength verification remain open. Parallel directions generate no slots.
- Assembly stepping covers single-direction stacks. Interlocked assembly guidance is planned.
- Contour nesting uses a bounded search and can miss tighter layouts. Open the SVG layout preview in a browser.
- Radial slicing around a configurable vertical axis is the next construction mode. Curved slicing, folded panels, angled 3D slices, and sliced STL/OBJ export remain planned. See the [roadmap](ROADMAP.md#next-planned-feature-timeline).
