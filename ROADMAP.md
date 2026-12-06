# High Level 

## ✅ Done

## 📌 To Do

- **Physical Object Scaling.** Define the exact real-world dimensions (length, width, height) of the final physical build, with an option for uniform scaling. [[1](http://uvicmakerlab.github.io/dhsi2016/123dMake.html)]

- **Form Modification.** Include basic mesh-altering tools to make a model viable for fabrication before slicing:
    
    - **Hollow.** Convert a solid mesh into a hollow shell with a specified wall thickness to save material and weight.
    - **Thicken.** Expand thin areas of a mesh so delicate parts do not snap when cut.
    - **Shrinkwrap.** Smooth out fine surface details or close small gaps in complex meshes to make slicing cleaner. [[1](https://www.instructables.com/Laser-Cut-a-3D-object-using-123D-Make/), [2](http://uvicmakerlab.github.io/dhsi2016/123dMake.html)]
    

2. Manufacturing & Material Settings

- **Sheet Size Configuration.** Input the exact length, width, and thickness of the raw material sheets (e.g., cardboard, plywood, acrylic) being used on a laser cutter or CNC router. [[1](https://makerspace.tulane.edu/index.php/AutoDesk_123D_Make), [2](http://uvicmakerlab.github.io/dhsi2016/123dMake.html)]

- **Tool & Kerf Offsets.** Allow users to adjust slot tolerances (notch factor/slot offset) to account for laser kerf or router bit width so interlocking joints fit snugly. [[1](https://www.instructables.com/Laser-Cut-a-3D-object-using-123D-Make/), [2](http://uvicmakerlab.github.io/dhsi2016/123dMake.html)]

- **Margin & Spacing Controls.** Set the minimum distance between cut parts on a sheet and the border margin around the edge of the raw material.

3. Construction Techniques (Slicing Engines)

The core engine of the software must slice the 3D volume using six distinct algorithms: [[1](https://support.epiloglaser.com/laser-machine/fusion-pro/usage-and-operation/software-techniques/laser-3d-model-making-with-123d-make/), [2](http://uvicmakerlab.github.io/dhsi2016/123dMake.html)]

- **Stacked Slices.** Slice the model into parallel layers matching the exact thickness of the chosen material. Include a tool to place virtual **dowels** (alignment holes) running through the layers so parts line up during gluing.

- **Interlocking Slices.** Generate two perpendicular sets of slices (a waffle grid) with automated interlocking notches where the planes intersect.

- **Curve.** Create non-parallel slices that follow a user-defined curved axis rather than straight planes.

- **Radial Slices.** Generate interlocking slices that fan outward from a central axis, combined with horizontal rings.

- **Folded Panels.** Convert the 3D mesh into a low-poly surface and unfold it into flat paper-craft nets with tabs. Include tools to optimize panel layouts, manually add or remove seams, and choose joint types (such as tabs, rivets, or laced joints).

- **3D Slices.** Generate stepped 3D geometry layers for previewing or exporting to a 3D printer rather than a 2D cutter. [[1](https://support.epiloglaser.com/laser-machine/fusion-pro/usage-and-operation/software-techniques/laser-3d-model-making-with-123d-make/), [2](http://uvicmakerlab.github.io/dhsi2016/123dMake.html)]

4. Slice Control & Error Detection

- **Slice Direction & Distribution.** Allow users to rotate the slicing plane to any angle, adjust the slice count per axis, and manually drag individual slices to capture specific model details. [[1](https://bcn3d.com/stacked-slices-building-biggest-draudi-ever-created/), [2](https://www.instructables.com/Laser-Cut-a-3D-object-using-123D-Make/)]

- **Structural & Assembly Validation.** Run automated geometry checks and highlight problematic parts directly in the 3D viewport and 2D sheet layout:
    
    - **Floating Parts.** Flag slices that are disconnected from the main body (highlighted in blue in the original software).
    - **Unbuildable Interlocks.** Flag interlocking pieces whose notches collide or cannot physically slide together during assembly (highlighted in red). [[1](https://www.instructables.com/Laser-Cut-a-3D-object-using-123D-Make/), [2](http://uvicmakerlab.github.io/dhsi2016/123dMake.html)]
    

- **Notch & Relief Customization.** Let users change the angle and relief type (e.g., dog-bone fillets for CNC routers) of interlocking slots. [[1](http://uvicmakerlab.github.io/dhsi2016/123dMake.html)]

5. 2D Nesting & Pattern Generation

- **Automated 2D Nesting.** Pack all generated 2D cross-sections onto virtual material sheets to minimize material waste, automatically adding extra sheets as needed. [[1](https://www.instructables.com/Laser-Cut-a-3D-object-using-123D-Make/)]

- **Part Labeling & Etching.** Automatically stamp every 2D piece with an alphanumeric ID (e.g., `X-1`, `Y-4`) and registration marks. Separate cut lines from etch lines using color-coding (such as blue for vector cutting and red for laser engraving). [[1](https://www.instructables.com/How-to-Slice-Up-a-T-Rex-in-123D-Make/), [2](https://www.instructables.com/Laser-Cut-a-3D-object-using-123D-Make/)]

- **Plan Exporting.** Export the nested 2D layouts into vector and print formats, specifically `.DXF`, `.EPS`, and `.PDF`, with selectable units (millimeters or inches). [[1](https://www.instructables.com/Laser-Cut-a-3D-object-using-123D-Make/), [2](http://uvicmakerlab.github.io/dhsi2016/123dMake.html)]

6. Interactive Assembly Guide

- **Step-by-Step Timeline.** Provide an interactive slider and playback scrubber that builds the 3D model piece by piece on screen.

- **Sheet-to-Model Highlighting.** Display the 2D cut sheets alongside the 3D viewport. Clicking a piece on the virtual cut sheet highlights where it goes in the 3D model, and stepping through the assembly timeline highlights the required piece on its cut sheet. [[1](https://www.instructables.com/Laser-Cut-a-3D-object-using-123D-Make/)]