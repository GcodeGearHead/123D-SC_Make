<div align="center">

# 123D-SC_Make

**A stacked-slice plugin for SolidCraft**

![123D-SC_Make banner](assets/images/123D-SC_MAKE-Banner.png)

</div>

123D-SC_Make recreates the stacked-slice workflow from Autodesk 123D Make in SolidCraft. It turns a solid or mesh into material-thickness slabs, previews the slices, and exports nested DXF layouts.

## Project status

Version 0.6.6 provides stacked slices, preview, DXF export, and optional round dowel holes for the first slice set. Slot cutting remains disabled. Curved and radial slicing, folded panels, sheet-to-model assembly guidance, and contour-aware nesting are future work.

See [ROADMAP.md](ROADMAP.md) for planned work.

## Download and install

SolidCraft 0.55.0 or later is required.

1. Download the [Stacked Slice DXF 0.6.6 package](dist/stacked-slice.zip).
2. In SolidCraft, open **Preferences → Plugins → Install plugin**, select the ZIP, and approve the requested `exports` folder write permission.
3. Set **Preferences → Plugins → Max plugin host calls** to at least 5,000 before previewing or running it. The CLI's default ceiling is 256.

## What it does

- Slices a selected solid or mesh into symmetric slabs at the chosen material thickness.
- Offers a first slice set and an optional second set. Each has its own count or spacing and its own Euler rotation.
- Optionally adds kerf-compensated round dowel holes to the first slice set when the second set is disabled. It keeps slices with no safe hole location and warns about them.
- Shows the active slice sets in a 3D preview.
- Exports the resulting profiles as individual DXFs, one multi-layout DXF, or a ZIP of per-sheet DXFs.
- Packs profiles onto user-sized sheets with configurable margins and spacing.

**Slot cutting is disabled in this stable release.** The two directions are sliced independently; they are not automatically notched or interlocked.

![SolidCraft plugin preview](assets/images/App_Preview.png)

## Use the plugin

1. Open a design containing one solid or mesh. If it contains more than one body, enter the body name in the plugin dialog.
2. Set the material thickness and first slice direction. Choose either a requested count or a slice spacing.
3. Optionally enable the second slice direction and set its distribution and Euler rotation independently.
4. Preview the slices. The preview creates temporary slabs in the design; closing the preview discards them.
5. To export, enter the stock sheet width and height, choose an output mode, and run the plugin.

The spacing for either set cannot be less than the material thickness. Euler rotations are applied about world X, then Y, then Z to the world Z direction. A single enabled direction produces only that slice set.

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

## License

[LICENSE](LICENSE) for the MIT license.
