# Instructions for coding agents

This file is the contributor guide for LLM coding agents working on 123D-SC_Make. Keep instructions specific to this SolidCraft plugin; SolidCraft's own repository rules do not automatically apply here.

## Start here

Before changing code, read:

1. `README.md` for installation and build commands, and [Functionality.md](Functionality.md) for behavior and limits.
2. `ROADMAP.md`, especially **Next Planned Feature Timeline**, for the intended feature sequence and acceptance concerns.
3. `plugin.json`, `wit/plugin.wit`, and the relevant parts of `src/lib.rs` to understand the manifest, host interface, and existing implementation.
4. The build scripts in `scripts/` before changing packaging or release behavior.

For SolidCraft API and package rules, use the current official references:

- [SolidCraft agent instructions](https://github.com/tangency-labs/solidcraft/blob/main/AGENTS.md)
- [SolidCraft plugin authoring skill](https://github.com/tangency-labs/solidcraft/blob/main/skills/solidcraft-plugins/SKILL.md)
- [Writing a plugin](https://github.com/tangency-labs/solidcraft/blob/main/docs/book/src/dev/plugins.md)
- [Plugin runtime reference](https://github.com/tangency-labs/solidcraft/blob/main/docs/plugin-runtime.md)
- The WIT and command schemas shipped with the SolidCraft version targeted by this plugin

Use the installed target release's documentation and schemas when they differ from the latest online documentation. Do not guess command names, parameter shapes, permissions, or UI capabilities.

## Current product state

The 0.6.32 package provides live interlock checks under Assembly, measured weak-stock warnings, editable per-sheet DXF sketches by default, opt-in file export with explicit acceptance of unresolved interlock errors, solid interference checks, model-only runs, stacked slicing, balanced two-direction half-lap slots per mating island pair, optional face-selected hollowing, stock and material presets, solid final sizing, dowel kerf and fit tolerance, slice omission, section recovery and diagnostics, optional contour nesting, material-utilization reporting, three DXF output modes, single-direction assembly stepping, and bright red overlap warnings after Run. See [the README](README.md) and [roadmap](ROADMAP.md) for supported features and open work.

Preserve this stable workflow while adding features. Keep experimental algorithms opt-in until their geometry, preview, assembly behavior, and exports have been validated. Do not describe a planned or partially implemented feature as available.

## Hard rules

- Follow the phases in `ROADMAP.md`. Work on one focused item or a small dependency-related group at a time; honor explicit maintainer direction if priorities change.
- Keep the plugin outside the SolidCraft host repository. Use SolidCraft's documented plugin interface and current WIT; do not modify or depend on SolidCraft internals.
- Implement 123D Make parity clean-room. Do not copy Autodesk 123D Make or other products' code, icons, UI text, templates, or proprietary assets. Do not use commercial CAD automation or extract data from commercial CAD.
- Keep manifest command declarations and permissions limited to what the implementation needs. The `exports` write grant must be used only for the user's requested output.
- Optimize host-call use before increasing the manifest budget. Distinguish a plugin `host_calls` budget exhaustion from a host preference ceiling; follow SolidCraft's named error. A manifest/package change changes the package hash and requires the user to review the updated package approval.
- Do not assume the plugin dialog supports custom sliders, drag handles, or viewport gizmos. Check the target SolidCraft release's documented capabilities first; retain numeric controls when a requested custom control is unsupported.
- Preserve metric defaults and independent settings for the two slice sets. A one-direction configuration must continue to generate only that set.
- Use original or openly licensed assets only. Record the source and license for any third-party asset in the repository's attribution documentation; do not add unlicensed assets.
- Do not install a package, run it against a user's design, or publish a release unless the project owner has authorized that action.

## Roadmap work order

Use the roadmap's step-by-step checklist as the project plan. Its dependency order is:

1. Stabilize preview cleanup, geometry diagnostics, and host-call performance.
2. Complete model, scaling, and material setup.
3. Finish stacked-slice controls and per-slice handling.
4. Improve nesting and 2D production exports.
5. Add part identification, assembly guidance, and diagnostics.
6. Reintroduce interlocked slices only after defining insertion constraints and validating fit and cut geometry.
7. Add radial, curved, folded-panel, and 3D-slice construction modes.
8. Run the parity and release review across the supported workflows.

Do not skip a prerequisite just to reach a later feature. If an item depends on SolidCraft host support that does not exist in the target release, record the limitation and keep the fallback behavior usable; do not simulate unsupported UI behavior.

## Work and validation workflow

1. Check the current branch and working tree. Preserve unrelated local changes.
2. Identify the roadmap item, expected user-visible behavior, dependencies, and a concrete acceptance check before editing.
3. Inspect the relevant implementation and current WIT/schema. Make the smallest coherent change and keep the UI, manifest, permissions, documentation, and implementation in sync.
4. Add or update synthetic plugin test cases in `tests/` for changed behavior when the target CLI supports plugin tests. Cover ordinary inputs and important failure cases, including call-budget or geometry failures where relevant.
5. Build from the repository root:

   ```powershell
   powershell -ExecutionPolicy Bypass -File scripts\build.ps1
   '{"max_host_calls":5000}' | Set-Content -Encoding ascii "$env:TEMP/solidcraft-plugin-limits.json"
   solidcraft-cli plugin check dist\stacked-slice.zip --plugin-limits "$env:TEMP/solidcraft-plugin-limits.json"
   ```

   On other platforms, use `scripts/build.sh`. The build requires the Rust `wasm32-unknown-unknown` target and `wasm-tools`.
6. When supported by the target CLI, run `solidcraft-cli plugin test dist\stacked-slice --json --require-cases --plugin-limits "$env:TEMP/solidcraft-plugin-limits.json"` and review each result. For geometry or preview changes, also verify the result in SolidCraft using a suitable reference design when the app is available and the owner has authorized running it.
7. Report exactly what was built and checked, including any unavailable CLI command or unverified SolidCraft preview. Do not claim validation that did not happen.

The build script creates the installable `dist/stacked-slice.zip` and updates the **Available in** heading in `ROADMAP.md` from the packaged manifest version. Keep packaging rules in the build scripts; the archive should contain the manifest, component, and referenced runtime assets, not Rust source or test cases.

## Roadmap and push requirements

Before every push that contains completed feature work, update `ROADMAP.md` in the same branch and push:

- Check a roadmap item only when its implementation is complete and its applicable build, package, and behavior checks have passed. Leave partial, blocked, or unverified work unchecked and explain its status.
- Add a concise entry under **Completed** describing what is now done. Include the release version when it is released; for unreleased work, say that it is implemented but pending release.
- Keep **Available in**, **Next Planned Feature Timeline**, and **Completed** consistent. Do not remove unfinished work from the timeline or mark a feature available before it is in the corresponding distributable package.
- Include the roadmap update with the feature change so contributors can see the same status on the branch or pull request they review.

Use a topic branch and pull request for contributions. Never force-push `main` or overwrite another contributor's work. Before pushing, review the complete diff, run `git diff --check`, build and check the package, and confirm the roadmap status is accurate.
