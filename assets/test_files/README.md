# Test model attribution

## Generated slicing reference designs

These designs are small, repeatable inputs for checking stacked-slice preview, section cleanup, and geometry behavior. Each JSON file is the SolidCraft command script used to build its matching `.sc` design. The first three also include STEP exports for use in other CAD tools.

| Design | Files | Geometry |
|---|---|---|
| Box | `box_reference.json`, `.sc`, `.step` | Closed 100 × 80 × 60 mm box; volume 480,000 mm³. |
| Sloped prism | `sloped_reference.json`, `.sc`, `.step` | Closed 100 × 80 mm sloped profile extruded 40 mm; volume 240,000 mm³. |
| Concave U prism | `concave_reference.json`, `.sc`, `.step` | 100 × 80 × 40 mm prism with a Ø60 mm semicircular notch open at one side; volume 263,451 mm³. The notch is cut by a cylinder centred on the top edge, giving the concavity a true curved wall. |
| Small profile gap mesh | `mesh_profile_gap.json`, `.sc`, `.obj` | 80 mm cube mesh with one intentionally offset side-face seam. At z = 40 mm the section has a 0.05 mm gap, within the plugin's 0.2 mm endpoint-repair tolerance. The mesh is intentionally open and is not suitable for volume or watertightness checks. |

The solid models were measured after building, and each design contains one body so the plugin can use its default body selection. The sloped prism sketch is fully constrained. The mesh design's single mesh body is named `Mesh_Profile_Gap_Reference`.

To regenerate from the repository root:

```powershell
solidcraft-cli run assets/test_files/box_reference.json --out assets/test_files/box_reference.step --save assets/test_files/box_reference.sc
solidcraft-cli run assets/test_files/sloped_reference.json --out assets/test_files/sloped_reference.step --save assets/test_files/sloped_reference.sc
solidcraft-cli run assets/test_files/concave_reference.json --out assets/test_files/concave_reference.step --save assets/test_files/concave_reference.sc
solidcraft-cli run assets/test_files/mesh_profile_gap.json --script-relative --save assets/test_files/mesh_profile_gap.sc --allow-errors
```

`--allow-errors` is needed for the intentionally open mesh, whose volume is undefined. These test files are excluded from the installable plugin ZIP by the repository build script.

## Cute Low Poly Cat (No Supports)

- **Creator:** Matthias L (@MatthiasL)
- **Source:** [Printables model 594620](https://www.printables.com/model/594620-cute-low-poly-cat-no-supports)
- **License:** [Creative Commons Attribution-NonCommercial 4.0 International (CC BY-NC 4.0)](https://creativecommons.org/licenses/by-nc/4.0/)
- **File:** `Low_Poly_Cat.stl`
- **Changes:** This repository uses the STL as provided by its contributor; no changes have been made to it in this repository.

This test/reference model is not covered by the repository's MIT license. It may be shared under CC BY-NC 4.0 with the required attribution and for noncommercial purposes only. This use does not imply endorsement by the creator.

The model is test data, not a plugin runtime asset, and is excluded from the installable plugin ZIP by the build scripts.

See [LICENSE-CC-BY-NC-4.0.md](LICENSE-CC-BY-NC-4.0.md) for the file-specific license notice.
