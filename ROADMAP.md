# Roadmap

## Available in 0.5.0

- Slice solids and meshes into material-thickness slabs.
- Set count or spacing and Euler direction for each of two independent slice sets.
- Preview the generated slabs in SolidCraft.
- Nest cross-section profiles on user-sized sheets and export DXF files.

## Planned

- Improve profile-aware sheet nesting and layout previews.
- Add assembly labels and a sheet-to-model guide.
- Explore other slicing patterns, including radial and curved slices.
- Revisit interlocking slot cuts only after the two-direction slicing workflow is stable.
- Add pre-slice mesh repair options such as hollowing, thickening, and shrinkwrapping.

## Current scope

Automatic slot cutting is intentionally disabled in 0.5.0. The optional second direction currently creates a separate slice set; it does not notch or interlock the two sets.
