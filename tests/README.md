# Plugin regression cases

The JSON files exercise the plugin through `solidcraft-cli plugin test` on scratch designs. The box, sloped prism, curved concave prism, and small-gap mesh are copied from `assets/test_files` so the cases can run independently. `cat_model.sc` was imported from `../assets/test_files/Low_Poly_Cat.stl`; its attribution and CC BY-NC 4.0 terms are documented in [the test-file README](../assets/test_files/README.md).

`box-coincident-sets.json` checks coincident-slice reuse through the output body count. `box-partial-coincident-sets.json` checks partial overlap between differently spaced sets.

The hollowing cases cover a box and a curved concave solid, including Z-only and combined slice rotations so cavity profiles remain present.

Run from the repository root after building:

```powershell
solidcraft-cli plugin test dist\stacked-slice --require-cases
```

`cat_model_moved.sc` shifts the imported cat occurrence to exercise the component-local to world transform used by section prechecks.
