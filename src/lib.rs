//! First-pass stacked-slice exporter.
//!
//! It asks SolidCraft to section the selected solid or mesh with exact plane
//! intersections, exports each section as millimetre DXF, then writes the
//! selected DXF outputs into the install-approved `exports` folder. Preview
//! geometry is created on SolidCraft's scratch design and discarded by the
//! host; a successful run keeps generated features in an output component.

wit_bindgen::generate!({ path: "wit", world: "command-dialog-plugin" });

use craft::plugin::types::{FieldFailure, PluginError};
use craft::plugin::{commands, files};
use exports::craft::plugin::entry::Guest;
use serde_json::{Value, json};

#[derive(Clone)]
struct DxfEntity {
    kind: String,
    layer: String,
    pairs: Vec<(i32, String)>,
}

#[derive(Clone)]
struct DxfPart {
    slice: usize,
    label: String,
    entities: Vec<DxfEntity>,
    min_x: f64,
    min_y: f64,
    max_x: f64,
    max_y: f64,
}

#[derive(Clone)]
struct BoundarySegment {
    a: [f64; 2],
    b: [f64; 2],
}

#[derive(Clone)]
struct SliceProfile {
    segments: Vec<BoundarySegment>,
    min_x: f64,
    min_y: f64,
    max_x: f64,
    max_y: f64,
}

struct DowelIsland {
    slice_index: usize,
    slice_number: usize,
    island_number: usize,
    names: Vec<String>,
    profile: SliceProfile,
}
struct DowelPlan {
    center: [f64; 2],
    island_indices: Vec<usize>,
}
struct DowelPlacement {
    plans: Vec<DowelPlan>,
    unconnected_islands: Vec<usize>,
    insufficient_islands: Vec<usize>,
}

#[derive(Clone)]
struct Placement {
    part: DxfPart,
    x: f64,
    y: f64,
    rotate: bool,
}

#[derive(Clone, Default)]
struct PackSheet {
    placements: Vec<Placement>,
    row_x: f64,
    row_y: f64,
    row_h: f64,
}

mod interlock;
mod sheet_export;

struct Plugin;

impl Guest for Plugin {
    fn execute(entry: String, params: String) -> Result<String, PluginError> {
        let params: Value = serde_json::from_str(&params).map_err(|e| invalid("params", e))?;
        match entry.as_str() {
            "stack" => run_stack(&params),
            _ => Err(invalid("entry", format!("unknown entry `{entry}`"))),
        }
    }
}

impl exports::craft::plugin::dialog_provider::Guest for Plugin {
    fn update_fields(entry: String, values: String) -> Result<String, PluginError> {
        if entry != "stack" {
            return Ok("{}".into());
        }
        let Ok(values) = serde_json::from_str::<Value>(&values) else {
            return Ok("{}".into());
        };
        let mut patches = serde_json::Map::new();
        patches.insert(
            "spacing_auto_reference_mm".into(),
            json!({"visible": false}),
        );
        patches.insert(
            "set2_spacing_auto_reference_mm".into(),
            json!({"visible": false}),
        );
        let second_enabled = values
            .get("set2_enabled")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        for key in [
            "set2_distribution",
            "set2_slice_count",
            "set2_spacing_mm",
            "set2_rotation_x_deg",
            "set2_rotation_y_deg",
            "set2_rotation_z_deg",
            "set2_spacing_auto_reference_mm",
        ] {
            patches.insert(key.into(), json!({"visible": second_enabled}));
        }
        patches.insert("omit_slices_b".into(), json!({"visible": second_enabled, "hint": "Optional 1-based slice numbers or ranges, for example 2,5-7."}));
        patches.insert(
            "omit_slices_a".into(),
            json!({"hint": "Optional 1-based slice numbers or ranges, for example 2,5-7."}),
        );
        let dowels_enabled = !second_enabled
            && values
                .get("connect_slices")
                .and_then(Value::as_bool)
                .unwrap_or(false);
        patches.insert("assembly_step".into(), json!({"visible": !second_enabled}));
        patches.insert(
            "assembly_interlock_status".into(),
            json!({"visible": second_enabled, "enabled": false, "hint": "Select a body and set both slice directions to check the planned joints."}),
        );
        patches.insert(
            "accept_interlock_errors".into(),
            json!({"visible": second_enabled}),
        );
        patches.insert("connect_slices".into(), json!({"visible": !second_enabled}));
        patches.insert("rod_diameter_mm".into(), json!({"visible": dowels_enabled, "hint": if dowels_enabled { "Preview keeps every slice; unreachable slices are red and their numbers appear in the warning." } else { "" }}));
        let custom_material = preset(&values, "material_profile") == "Custom";
        let custom_sheet = preset(&values, "sheet_preset") == "Custom";
        patches.insert(
            "material_thickness_mm".into(),
            json!({"visible": custom_material}),
        );
        for field in ["sheet_width_mm", "sheet_height_mm"] {
            patches.insert(field.into(), json!({"visible": custom_sheet}));
        }
        let mode = size_mode(&values);
        patches.insert(
            "size_longest_mm".into(),
            json!({"visible": mode == "Uniform"}),
        );
        for field in SIZE_AXES {
            patches.insert(field.into(), json!({"visible": mode == "Per axis"}));
        }
        let Ok(thickness) = material_thickness(&values) else {
            return Ok(Value::Object(patches).to_string());
        };
        let body_name = values
            .get("body")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty());
        for key in if second_enabled {
            vec!["spacing_mm", "set2_spacing_mm"]
        } else {
            vec!["spacing_mm"]
        } {
            if values
                .get(key)
                .and_then(Value::as_f64)
                .is_some_and(|spacing| spacing < thickness)
            {
                patches.insert(key.into(), json!({"value": thickness}));
            }
        }
        let Ok(design) = run_json(
            "document.inspect",
            json!({
                "bodies": true, "measure": true, "timeline": false
            }),
        ) else {
            return Ok(Value::Object(patches).to_string());
        };
        let Some(bodies) = design.get("bodies").and_then(Value::as_array) else {
            return Ok(Value::Object(patches).to_string());
        };
        let body = if let Some(name) = body_name {
            bodies
                .iter()
                .find(|b| b.get("name").and_then(Value::as_str) == Some(name))
        } else if bodies.len() == 1 {
            bodies.first()
        } else {
            None
        };
        let Some(body) = body else {
            return Ok(Value::Object(patches).to_string());
        };
        if is_mesh_body(body) {
            patches.insert("body".into(), json!({"hint": "In SolidCraft, use Reduce Mesh for a dense mesh, or Convert Mesh with Repair when available. Select the resulting body here."}));
        }
        if values
            .get("hollow_model")
            .and_then(Value::as_bool)
            .unwrap_or(false)
            && is_mesh_body(body)
        {
            patches.insert("hollow_model".into(), json!({"hint": "Hollowing requires a solid body. Convert this mesh to a solid in SolidCraft first."}));
        }
        let Ok((min, max)) = bbox(body) else {
            return Ok(Value::Object(patches).to_string());
        };
        let (min, max) = if let Ok(Some(factors)) = size_factors(&values, body) {
            let half = std::array::from_fn::<_, 3, _>(|axis| {
                (max[axis] - min[axis]) * factors[axis] / 2.0
            });
            let center = bbox_center(min, max);
            (
                std::array::from_fn(|axis| center[axis] - half[axis]),
                std::array::from_fn(|axis| center[axis] + half[axis]),
            )
        } else {
            (min, max)
        };
        let direction1 = euler_direction(
            &values,
            "rotation_x_deg",
            "rotation_y_deg",
            "rotation_z_deg",
        )?;
        let (low1, high1) = projected_bounds(min, max, direction1);
        let max1 = ((high1 - low1) / thickness).floor().max(0.0) as usize;
        update_auto_spacing(
            &mut patches,
            &values,
            "spacing_mm",
            "spacing_auto_reference_mm",
            "slice_count",
            high1 - low1,
            thickness,
        );
        patches.insert(
            "slice_count".into(),
            json!({"hint": format!("Maximum possible: {max1} slices")}),
        );
        if second_enabled {
            let direction2 = euler_direction(
                &values,
                "set2_rotation_x_deg",
                "set2_rotation_y_deg",
                "set2_rotation_z_deg",
            )?;
            let (low2, high2) = projected_bounds(min, max, direction2);
            let max2 = ((high2 - low2) / thickness).floor().max(0.0) as usize;
            update_auto_spacing(
                &mut patches,
                &values,
                "set2_spacing_mm",
                "set2_spacing_auto_reference_mm",
                "set2_slice_count",
                high2 - low2,
                thickness,
            );
            patches.insert(
                "set2_slice_count".into(),
                json!({"hint": format!("Maximum possible: {max2} slices")}),
            );
            let mut effective_values = values.clone();
            for key in ["spacing_mm", "set2_spacing_mm"] {
                if let Some(spacing) = patches.get(key).and_then(|patch| patch.get("value")) {
                    effective_values[key] = spacing.clone();
                }
            }
            let hint = interlock::dialog_checks(&effective_values, body, [min, max], thickness)
                .unwrap_or_else(|| "Live section checks are unavailable at these settings. Run checks the cut solids and keeps the model for review.".into());
            patches.insert(
                "assembly_interlock_status".into(),
                json!({"enabled": false, "hint": hint}),
            );
        }
        Ok(Value::Object(patches).to_string())
    }
}

fn update_auto_spacing(
    patches: &mut serde_json::Map<String, Value>,
    values: &Value,
    spacing_key: &str,
    reference_key: &str,
    count_key: &str,
    extent: f64,
    thickness: f64,
) {
    let spacing = values
        .get(spacing_key)
        .and_then(Value::as_f64)
        .unwrap_or(3.0);
    let reference = values
        .get(reference_key)
        .and_then(Value::as_f64)
        .unwrap_or(-1.0);
    let initial_default = 3.0_f64.max(thickness);
    let automatic = (reference >= 0.0 && (spacing - reference).abs() <= 1e-8)
        || (reference == -1.0 && (spacing - initial_default).abs() <= 1e-8);
    if automatic {
        let count = values
            .get(count_key)
            .and_then(Value::as_u64)
            .unwrap_or(20)
            .max(1) as f64;
        let next = (extent / count).max(thickness);
        patches.insert(spacing_key.into(), json!({"value": next}));
        patches.insert(
            reference_key.into(),
            json!({"value": next, "visible": false}),
        );
    } else {
        if spacing < thickness {
            patches.insert(spacing_key.into(), json!({"value": thickness}));
        }
        patches.insert(reference_key.into(), json!({"value": -2, "visible": false}));
    }
}

#[derive(Clone)]
struct SliceIsland {
    names: Vec<String>,
    profile: DxfPart,
}
#[derive(Clone)]
struct SliceBody {
    slice_number: usize,
    offset_mm: f64,
    plane_offset_mm: f64,
    profile: Option<DxfPart>,
    islands: Vec<SliceIsland>,
    body_names: Vec<String>,
}
struct MeshGeometry {
    positions: Vec<[f64; 3]>,
    triangles: Vec<[usize; 3]>,
    tolerance: f64,
}
#[derive(Clone)]
struct SliceDiagnostic {
    set: char,
    slice_number: usize,
    offset_mm: f64,
    kind: &'static str,
    detail: String,
}

fn preset<'a>(params: &'a Value, field: &str) -> &'a str {
    params
        .get(field)
        .and_then(Value::as_str)
        .unwrap_or("Custom")
}

fn material_thickness(params: &Value) -> Result<f64, PluginError> {
    match preset(params, "material_profile") {
        "Custom" => positive(params, "material_thickness_mm", 3.0),
        "3 mm" => Ok(3.0),
        "6 mm" => Ok(6.0),
        "9 mm" => Ok(9.0),
        "12 mm" => Ok(12.0),
        "18 mm" => Ok(18.0),
        _ => Err(invalid("material_profile", "unknown thickness profile")),
    }
}

fn stock_sheet_size(params: &Value) -> Result<(f64, f64), PluginError> {
    match preset(params, "sheet_preset") {
        "Custom" => Ok((
            positive(params, "sheet_width_mm", 400.0)?.max(400.0),
            positive(params, "sheet_height_mm", 400.0)?.max(400.0),
        )),
        "400 × 400 mm" => Ok((400.0, 400.0)),
        "600 × 400 mm" => Ok((600.0, 400.0)),
        "600 × 600 mm" => Ok((600.0, 600.0)),
        "1220 × 2440 mm" => Ok((1220.0, 2440.0)),
        _ => Err(invalid("sheet_preset", "unknown stock sheet preset")),
    }
}

const SIZE_AXES: [&str; 3] = ["size_x_mm", "size_y_mm", "size_z_mm"];

fn size_mode(params: &Value) -> &str {
    params
        .get("size_mode")
        .and_then(Value::as_str)
        .unwrap_or("Original")
}

fn bbox_center(min: [f64; 3], max: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|axis| min[axis] * 0.5 + max[axis] * 0.5)
}

fn size_factors(params: &Value, body: &Value) -> Result<Option<[f64; 3]>, PluginError> {
    let mode = size_mode(params);
    if mode == "Original" {
        return Ok(None);
    }
    if is_mesh_body(body) {
        return Err(invalid(
            "size_mode",
            "Convert the mesh to a solid in SolidCraft before resizing.",
        ));
    }
    let (min, max) = bbox(body)?;
    let extents = std::array::from_fn::<_, 3, _>(|axis| max[axis] - min[axis]);
    let factors = match mode {
        "Uniform" => {
            let longest = extents.into_iter().fold(0.0, f64::max);
            [positive(params, "size_longest_mm", 100.0)? / longest; 3]
        }
        "Per axis" => [
            positive(params, SIZE_AXES[0], 100.0)? / extents[0],
            positive(params, SIZE_AXES[1], 100.0)? / extents[1],
            positive(params, SIZE_AXES[2], 100.0)? / extents[2],
        ],
        _ => return Err(invalid("size_mode", "unknown model sizing mode")),
    };
    if factors
        .iter()
        .any(|factor| !factor.is_finite() || *factor <= 0.0)
    {
        return Err(invalid(
            "size_mode",
            "body bounds and target sizes must produce finite positive scale factors",
        ));
    }
    Ok(Some(factors))
}

fn run_stack(params: &Value) -> Result<String, PluginError> {
    let mut created = Vec::new();
    let result = run_stack_work(params, &mut created);
    if result.is_err() && !created.is_empty() {
        let _ = delete_bodies(&created);
    }
    result
}

fn run_stack_work(params: &Value, created: &mut Vec<String>) -> Result<String, PluginError> {
    let preview = run_json("plugin.preview", json!({}))?
        .get("preview")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let thickness = material_thickness(params)?;
    let second_enabled = params
        .get("set2_enabled")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let connect_slices = !second_enabled
        && params
            .get("connect_slices")
            .and_then(Value::as_bool)
            .unwrap_or(false);
    let rod_diameter = if connect_slices {
        positive(params, "rod_diameter_mm", 3.0)?
    } else {
        3.0
    };
    let kerf = nonnegative(params, "kerf_mm", 0.05)?;
    let fit_tolerance = number(params, "fit_tolerance_mm", 0.0)?;
    let hole_diameter = rod_diameter + fit_tolerance - kerf;
    if connect_slices && (!hole_diameter.is_finite() || hole_diameter <= 0.0) {
        return Err(invalid(
            "fit_tolerance_mm",
            "dowel diameter plus fit tolerance minus kerf must be finite and greater than zero",
        ));
    }
    let direction1 = slice_direction(params)?;
    let direction2 = if second_enabled {
        Some(slice_direction_2(params)?)
    } else {
        None
    };
    let prefix = safe_prefix(
        params
            .get("file_prefix")
            .and_then(Value::as_str)
            .unwrap_or("slice"),
    );

    let design = run_json(
        "document.inspect",
        json!({"bodies": true, "measure": true, "timeline": false}),
    )?;
    let bodies = design
        .get("bodies")
        .and_then(Value::as_array)
        .ok_or_else(|| invalid("body", "SolidCraft did not return body bounds"))?;
    let requested_body = params
        .get("body")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty());
    let body = if let Some(name) = requested_body {
        bodies
            .iter()
            .find(|b| b.get("name").and_then(Value::as_str) == Some(name))
            .ok_or_else(|| invalid("body", format!("body `{name}` was not found")))?
    } else if bodies.len() == 1 {
        &bodies[0]
    } else {
        return Err(invalid(
            "body",
            "enter the body name; this design has more than one body",
        ));
    };
    let body_name = body
        .get("name")
        .and_then(Value::as_str)
        .ok_or_else(|| invalid("body", "body has no name"))?;
    let body_name = body_name.to_string();
    let scale = size_factors(params, body)?;
    let hollowed = params
        .get("hollow_model")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if hollowed {
        if is_mesh_body(body) {
            return Err(invalid(
                "hollow_model",
                "Hollowing requires a solid body. Convert this mesh to a solid in SolidCraft, then run the plugin again.",
            ));
        }
        let faces = params
            .get("open_faces")
            .and_then(Value::as_array)
            .filter(|faces| !faces.is_empty())
            .ok_or_else(|| invalid("open_faces", "pick at least one face to remove"))?;
        let mut face_points = Vec::with_capacity(faces.len());
        for face in faces {
            let selected_body = face
                .get("body")
                .and_then(Value::as_str)
                .ok_or_else(|| invalid("open_faces", "a picked face is missing its body"))?;
            if selected_body != body_name {
                return Err(invalid(
                    "open_faces",
                    "pick faces from the body selected for slicing",
                ));
            }
            let point = face
                .get("point")
                .and_then(Value::as_array)
                .filter(|point| {
                    point.len() == 3
                        && point
                            .iter()
                            .all(|coordinate| coordinate.as_f64().is_some_and(f64::is_finite))
                })
                .ok_or_else(|| invalid("open_faces", "a picked face is missing its world point"))?;
            face_points.push(Value::Array(point.clone()));
        }
        let shell_thickness = positive(params, "shell_thickness_mm", 2.0)?;
        run_json(
            "solid.shell",
            json!({
                "faces": face_points,
                "thickness": shell_thickness,
                "direction": "inside",
                "name": "Hollow model"
            }),
        )?;
    }
    let expected_size = if let Some(factors) = scale {
        let (min, max) = bbox(body)?;
        let mut scale_params = json!({
            "bodies": [&body_name],
            "origin": bbox_center(min, max),
            "name": "Scale model to final size"
        });
        if size_mode(params) == "Uniform" {
            scale_params["factor"] = json!(factors[0]);
        } else {
            scale_params["factors"] = json!(factors);
        }
        run_json("solid.scale", scale_params)?;
        Some(std::array::from_fn::<_, 3, _>(|axis| {
            (max[axis] - min[axis]) * factors[axis]
        }))
    } else {
        None
    };
    let design = if hollowed || scale.is_some() {
        run_json(
            "document.inspect",
            json!({"bodies": true, "measure": true, "timeline": false}),
        )?
    } else {
        design
    };
    let bodies = design
        .get("bodies")
        .and_then(Value::as_array)
        .ok_or_else(|| invalid("body", "SolidCraft did not return prepared body bounds"))?;
    let body = bodies
        .iter()
        .find(|body| body.get("name").and_then(Value::as_str) == Some(&body_name))
        .ok_or_else(|| {
            invalid(
                "body",
                format!("body `{body_name}` was not found after model preparation"),
            )
        })?;
    let (min, max) = bbox(body)?;
    let model_size = std::array::from_fn::<_, 3, _>(|axis| max[axis] - min[axis]);
    if let Some(expected) = expected_size {
        if model_size.iter().zip(expected).any(|(actual, target)| {
            !actual.is_finite() || (actual - target).abs() > 1e-6 * target.max(1.0)
        }) {
            return Err(invalid(
                "size_mode",
                "SolidCraft did not produce the requested world dimensions for this body",
            ));
        }
    }
    let mesh_value = run_json("model.mesh", json!({"body":&body_name,"tolerance":0.05}))?;
    let components = run_json("component.list", json!({"bodies":true,"compact":false}))?;
    let mesh = mesh_geometry(&mesh_value, &components, min, max)?;
    let slice_center = bbox_center(min, max);
    let (slice_axis_low, slice_axis_high) = projected_bounds(min, max, direction1);
    let (positions1, effective1) = slice_positions(
        params,
        min,
        max,
        direction1,
        "distribution",
        "spacing_mm",
        "slice_count",
        thickness,
    )?;
    let (positions2, effective2) = if let Some(direction2) = direction2 {
        let (positions, effective) = slice_positions(
            params,
            min,
            max,
            direction2,
            "set2_distribution",
            "set2_spacing_mm",
            "set2_slice_count",
            thickness,
        )?;
        (positions, effective)
    } else {
        (Vec::new(), None)
    };
    let omitted1 = parse_slice_omissions(params, "omit_slices_a", positions1.len())?;
    let omitted2 = if second_enabled {
        parse_slice_omissions(params, "omit_slices_b", positions2.len())?
    } else {
        std::collections::HashSet::new()
    };
    let axes1 = plane_axes(direction1, number(params, "rotation_z_deg", 90.0)?);
    let axes2 = if let Some(direction) = direction2 {
        plane_axes(direction, number(params, "set2_rotation_z_deg", 0.0)?)
    } else {
        axes1
    };
    let mut sketches = Vec::new();
    let mut generated_features = Vec::new();
    let mut slice_diagnostics = Vec::new();
    let family1 = interlock::Family {
        normal: direction1,
        axes: axes1,
    };
    let family2 = direction2.map(|normal| interlock::Family {
        normal,
        axes: axes2,
    });
    let joint_geometry = match family2 {
        Some(family) => {
            interlock::JointGeometry::new(family1, family, thickness, kerf, fit_tolerance)?
        }
        None => None,
    };
    let create_editable_layout = params
        .get("create_editable_layout")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let export_individual = params
        .get("export_individual")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let export_combined = params
        .get("export_combined")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let export_zip = params
        .get("export_zip")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let export_preview_svg = params
        .get("export_preview_svg")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let export_pdf = params
        .get("export_pdf")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let export_eps = params
        .get("export_eps")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let exports_requested = [
        export_individual,
        export_combined,
        export_zip,
        export_preview_svg,
        export_pdf,
        export_eps,
    ]
    .into_iter()
    .any(|enabled| enabled);
    let layout_requested = create_editable_layout || exports_requested;
    let capture_layout = !preview && layout_requested;
    let capture_profiles = capture_layout || !second_enabled || joint_geometry.is_some();
    let mut set1 = create_slice_set(
        &body_name,
        &mesh,
        1,
        direction1,
        axes1,
        &positions1,
        thickness,
        capture_profiles,
        hollowed,
        &omitted1,
        created,
        &mut sketches,
        &mut generated_features,
        &mut slice_diagnostics,
        None,
    )?;
    let mut set2 = if let Some(direction2) = direction2 {
        // When both sets use the same oriented planes and stock thickness, a
        // coincident slice is the same solid and section profile. Reuse that
        // result instead of spending several host calls on duplicate geometry.
        let reusable = (direction1 == direction2 && axes1 == axes2).then_some(set1.as_slice());
        create_slice_set(
            &body_name,
            &mesh,
            2,
            direction2,
            axes2,
            &positions2,
            thickness,
            capture_profiles,
            hollowed,
            &omitted2,
            created,
            &mut sketches,
            &mut generated_features,
            &mut slice_diagnostics,
            reusable,
        )?
    } else {
        Vec::new()
    };
    if !set1.is_empty() || !set2.is_empty() {
        diagnose_thin_slices(
            &set1,
            &set2,
            axes1,
            axes2,
            thickness,
            &mut slice_diagnostics,
        )?;
    }
    if set1.is_empty() && set2.is_empty() {
        let warning = slice_diagnostic_summary(&slice_diagnostics);
        if preview {
            return Ok(json!({"preview": true, "body": body_name, "slice_sets": [0, 0], "planned_slices": [positions1.len(), positions2.len()], "slice_diagnostics": slice_diagnostics_json(&slice_diagnostics), "warning": warning}).to_string());
        }
        return Err(PluginError::Unsupported(if warning.is_empty() {
            "No slices were generated.".into()
        } else {
            format!("No slices were generated. {warning}")
        }));
    }
    let mut interlock_warning = String::new();
    let mut interlock_errors = false;
    let interlocking = if let (Some(geometry), Some(family2)) = (&joint_geometry, family2) {
        let report = interlock::cut_slots(
            [&mut set1, &mut set2],
            [family1, family2],
            geometry,
            thickness,
            capture_layout,
            created,
            &mut sketches,
            &mut generated_features,
        )?;
        let unjoined = report
            .unjoined
            .iter()
            .map(|(label, _)| label)
            .collect::<Vec<_>>();
        let mut bodies = report
            .unjoined
            .iter()
            .flat_map(|(_, names)| names.iter())
            .cloned()
            .collect::<Vec<_>>();
        bodies.sort_unstable();
        bodies.dedup();
        interlock_errors = report.has_errors();
        let notice = [
            (!report.disconnected.is_empty()).then(|| {
                let parts = report.disconnected.iter().map(|(part, _)| part.as_str()).take(12).collect::<Vec<_>>().join(", ");
                format!("{} part(s) form separate assemblies: {parts}.", report.disconnected.len())
            }),
            (!unjoined.is_empty()).then(|| {
                let shown = unjoined
                    .iter()
                    .take(12)
                    .map(|name| name.as_str())
                    .collect::<Vec<_>>()
                    .join(", ");
                let extra = unjoined.len().saturating_sub(12);
                let rest = if extra == 0 {
                    String::new()
                } else {
                    format!(" and {extra} more")
                };
                format!(
                    "No verified half-lap joint for {} part(s): {shown}{rest}.",
                    unjoined.len()
                )
            }),
            report.rejected.first().map(|crossing| {
                let name = |set: usize| {
                    crossing["bodies"][set][0]
                        .as_str()
                        .unwrap_or("unknown part")
                };
                let reason = crossing["reason"].as_str().unwrap_or("unknown reason");
                format!(
                    "{} unverified crossing(s). First: {} with {} ({reason}).",
                    report.rejected.len(),
                    name(0),
                    name(1)
                )
            }),
            report.interferences.first().map(|overlap| {
                let a = overlap["bodies"][0][0].as_str().unwrap_or("unknown part");
                let b = overlap["bodies"][1][0].as_str().unwrap_or("unknown part");
                let volume = overlap["volume_mm3"].as_f64().unwrap_or(0.0);
                format!(
                    "{} solid interference(s). Largest: {a} with {b} ({volume:.1} mm³).",
                    report.interferences.len()
                )
            }),
            report.weak_parts.first().map(|web| {
                let part = web["part"].as_str().unwrap_or("unknown part");
                let reason = web["reason"].as_str().unwrap_or("thin stock");
                let width = web["width_mm"].as_f64().unwrap_or(0.0);
                let minimum = web["minimum_mm"].as_f64().unwrap_or(thickness);
                format!("{} weak stock warning(s). First: {part}, {reason} ({width:.2} mm, target {minimum:.2} mm).", report.weak_parts.len())
            }),
            (report.unchecked_crossings > 0).then(|| {
                format!(
                    "{} crossing(s) could not be checked for solid interference.",
                    report.unchecked_crossings
                )
            }),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" ");
        if !notice.is_empty() {
            interlock_warning = format!("{notice} Review the affected parts before fabrication.");
        }
        let surviving: std::collections::HashSet<_> = set1
            .iter()
            .chain(&set2)
            .flat_map(|slice| slice.body_names.iter().map(String::as_str))
            .collect();
        let mut warning_bodies = bodies.clone();
        warning_bodies.extend(report.unchecked_bodies);
        warning_bodies.extend(report.disconnected.iter().map(|(_, body)| body.clone()));
        warning_bodies.extend(
            report
                .weak_parts
                .iter()
                .filter_map(|web| web["body"].as_str().map(str::to_string)),
        );
        warning_bodies.extend(
            report
                .rejected
                .iter()
                .chain(&report.interferences)
                .flat_map(|crossing| {
                    crossing["bodies"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .flat_map(|set| set.as_array().into_iter().flatten())
                        .filter_map(Value::as_str)
                        .filter(|name| surviving.contains(name))
                        .map(str::to_string)
                }),
        );
        warning_bodies.sort_unstable();
        warning_bodies.dedup();
        highlight_interlock_warnings(&warning_bodies)?;
        Some(json!({
            "joints": report.joints,
            "rejected_joints": report.rejected.len(),
            "rejected_crossings": report.rejected,
            "unjoined_parts": unjoined,
            "unjoined_bodies": bodies,
            "warning_bodies": warning_bodies,
            "interferences": report.interferences,
            "disconnected_parts": report.disconnected.iter().map(|(part, _)| part).collect::<Vec<_>>(),
            "weak_parts": report.weak_parts,
            "has_errors": interlock_errors,
            "unchecked_crossings": report.unchecked_crossings,
            "slot_width_mm": geometry.width,
            "warning": (!interlock_warning.is_empty()).then_some(&interlock_warning),
        }))
    } else if second_enabled {
        interlock_errors = true;
        interlock_warning = "Parallel slice directions produce no interlocking slots. Change the angle of Slice Direction 2.".into();
        let mut warning_bodies = set1
            .iter()
            .chain(&set2)
            .flat_map(|slice| slice.body_names.iter().cloned())
            .collect::<Vec<_>>();
        warning_bodies.sort_unstable();
        warning_bodies.dedup();
        highlight_interlock_warnings(&warning_bodies)?;
        Some(
            json!({"joints": 0, "has_errors": true, "warning_bodies": warning_bodies, "warning": interlock_warning}),
        )
    } else {
        None
    };
    if !interlock_warning.is_empty() {
        craft::plugin::log::log(craft::plugin::log::Level::Warn, &interlock_warning);
    }
    let unsupported_islands = if second_enabled {
        Vec::new()
    } else {
        unsupported_assembly_islands(&set1)
    };
    let dowel_center = [dot(slice_center, axes1.0), dot(slice_center, axes1.1)];
    let dowel_islands = if connect_slices {
        flatten_dowel_islands(&set1)?
    } else {
        Vec::new()
    };
    let dowel_placement = if connect_slices {
        plan_dowels(
            &dowel_islands,
            &set1,
            thickness,
            hole_diameter,
            dowel_center,
        )?
    } else {
        DowelPlacement {
            plans: Vec::new(),
            unconnected_islands: Vec::new(),
            insufficient_islands: Vec::new(),
        }
    };
    if connect_slices {
        cut_dowel_holes(
            &dowel_placement.plans,
            &dowel_islands,
            direction1,
            axes1,
            slice_axis_low,
            slice_axis_high,
            hole_diameter,
            &mut sketches,
            &mut generated_features,
        )?;
    }
    let warning_islands: Vec<usize> = dowel_placement
        .unconnected_islands
        .iter()
        .chain(dowel_placement.insufficient_islands.iter())
        .copied()
        .collect();
    let mut disconnected_names: Vec<String> = warning_islands
        .iter()
        .filter_map(|i| dowel_islands.get(*i))
        .flat_map(|island| island.names.clone())
        .collect();
    disconnected_names.sort();
    disconnected_names.dedup();
    if preview && !disconnected_names.is_empty() {
        run_json(
            "appearance.assign",
            json!({"bodies":disconnected_names,"color":"#ff3030","name":"Dowel indexing warning"}),
        )?;
    }

    if !unsupported_islands.is_empty() {
        let labels: std::collections::HashSet<_> = unsupported_islands.iter().collect();
        let mut bodies = Vec::new();
        for slice in &set1 {
            for (index, island) in slice.islands.iter().enumerate() {
                if labels.contains(&slice_part_label('A', slice, index)) {
                    bodies.extend(island.names.iter().cloned());
                }
            }
        }
        bodies.sort();
        bodies.dedup();
        if !bodies.is_empty() {
            run_json(
                "appearance.assign",
                json!({"bodies":bodies,"color":"#ff0000","name":"Assembly warning: no overlap with preceding layer"}),
            )?;
        }
    }

    if preview {
        let mut hidden_bodies = vec![body_name.clone()];
        let assembly = if second_enabled {
            None
        } else {
            let step = integer(params, "assembly_step", 0)?;
            let parts: Vec<_> =
                set1.iter()
                    .flat_map(|slice| {
                        slice.islands.iter().enumerate().map(|(index, island)| {
                            (slice_part_label('A', slice, index), &island.names)
                        })
                    })
                    .collect();
            let visible = if step == 0 {
                parts.len()
            } else {
                step.min(parts.len())
            };
            let visible_bodies: std::collections::HashSet<_> = parts[..visible]
                .iter()
                .flat_map(|(_, names)| names.iter())
                .collect();
            hidden_bodies.extend(
                parts[visible..]
                    .iter()
                    .flat_map(|(_, names)| names.iter())
                    .filter(|name| !visible_bodies.contains(*name))
                    .cloned(),
            );
            hidden_bodies.sort();
            hidden_bodies.dedup();
            Some(json!({
                "visible_parts": parts[..visible].iter().map(|(label, _)| label).collect::<Vec<_>>(),
                "total_parts": parts.len(),
            }))
        };
        run_json(
            "browser.visibility",
            json!({"visible": false, "items": hidden_bodies}),
        )?;
        if !sketches.is_empty() {
            run_json(
                "browser.visibility",
                json!({"visible": false, "items": sketches}),
            )?;
        }
        commands::run("view.fit", "{}")?;
        return Ok(json!({"preview": true, "assembly": assembly, "interlocking": interlocking, "body": body_name, "slice_sets": [set1.len(), set2.len()], "planned_slices": [positions1.len(), positions2.len()], "dowel_holes": dowel_placement.plans.len(), "dowel_diameter_mm": if connect_slices {Some(rod_diameter)} else {None}, "kerf_mm": (connect_slices || joint_geometry.is_some()).then_some(kerf), "fit_tolerance_mm": fit_tolerance, "dowel_cut_diameter_mm": connect_slices.then_some(hole_diameter), "unconnected_slices": unconnected_slice_numbers(&dowel_placement.unconnected_islands,&dowel_islands), "unconnected_islands": island_labels(&dowel_placement.unconnected_islands,&dowel_islands), "insufficient_hole_islands": island_labels(&dowel_placement.insufficient_islands,&dowel_islands), "slice_diagnostics": slice_diagnostics_json(&slice_diagnostics), "unsupported_assembly_islands": unsupported_islands, "warning": combined_warning(&slice_diagnostics, &dowel_placement, &dowel_islands, &unsupported_islands, &interlock_warning)}).to_string());
    }

    let export_blocked = exports_requested
        && interlock_errors
        && !params["accept_interlock_errors"].as_bool().unwrap_or(false);
    let export_block_reason = "Files withheld. Resolve the interlock errors or enable Allow export with interlock errors under Assembly.";
    if export_blocked {
        craft::plugin::log::log(craft::plugin::log::Level::Warn, export_block_reason);
    }
    let Value::Object(mut run_result) = json!({
        "body": body_name, "directions": [direction1, direction2], "distributions": [params.get("distribution"), if second_enabled { params.get("set2_distribution") } else { None }],
        "effective_spacing_mm": [effective1,effective2], "material_thickness_mm": thickness,
        "model_size_mm": model_size,
        "slice_sets": [set1.len(),set2.len()], "planned_slices": [positions1.len(),positions2.len()],
        "dowel_diameter_mm": if connect_slices { Some(rod_diameter) } else { None }, "kerf_mm": (connect_slices || joint_geometry.is_some()).then_some(kerf), "fit_tolerance_mm": fit_tolerance, "dowel_cut_diameter_mm": connect_slices.then_some(hole_diameter), "dowel_holes": dowel_placement.plans.len(),
        "unconnected_slices": unconnected_slice_numbers(&dowel_placement.unconnected_islands,&dowel_islands), "unconnected_islands": island_labels(&dowel_placement.unconnected_islands,&dowel_islands), "insufficient_hole_islands": island_labels(&dowel_placement.insufficient_islands,&dowel_islands), "slice_diagnostics": slice_diagnostics_json(&slice_diagnostics), "unsupported_assembly_islands": unsupported_islands, "warning": combined_warning(&slice_diagnostics, &dowel_placement, &dowel_islands, &unsupported_islands, &interlock_warning),
        "interlocking": interlocking
    }) else {
        unreachable!()
    };
    run_result.insert("component".into(), json!(OUTPUT_COMPONENT));
    run_result.insert("export_formats".into(), json!({"individual": !export_blocked && export_individual, "combined": !export_blocked && export_combined, "zip": !export_blocked && export_zip, "preview_svg": !export_blocked && export_preview_svg, "pdf": !export_blocked && export_pdf, "eps": !export_blocked && export_eps}));
    if export_blocked {
        run_result.insert("export_blocked".into(), json!(export_block_reason));
    }
    if !create_editable_layout && (!exports_requested || export_blocked) {
        finish_slices(generated_features, sketches, created)?;
        run_result.extend([
            ("sections_written".into(), json!(0)),
            ("sheets".into(), json!(0)),
            ("files".into(), json!([])),
            ("output".into(), json!("slice model only")),
        ]);
        return Ok(Value::Object(run_result).to_string());
    }

    let (requested_sheet_width, requested_sheet_height) = stock_sheet_size(params)?;
    let margin = nonnegative(params, "sheet_margin_mm", 5.0)?;
    let part_spacing = nonnegative(params, "part_spacing_mm", 1.0)?;
    let usable_width = requested_sheet_width - 2.0 * margin;
    let usable_height = requested_sheet_height - 2.0 * margin;
    if usable_width <= 0.0 || usable_height <= 0.0 {
        return Err(invalid(
            "sheet_margin_mm",
            "the sheet margins leave no usable stock area",
        ));
    }

    let mut parts = Vec::new();
    let mut skipped = 0usize;
    for (set_slices, set_index) in [(&set1, 'A'), (&set2, 'B')] {
        for (slice_index, slice) in set_slices.iter().enumerate() {
            if slice.profile.is_none() {
                return Err(PluginError::Unsupported(format!(
                    "Section geometry for {}-{} was not captured",
                    set_index, slice.slice_number
                )));
            }
            if slice.islands.is_empty() {
                skipped += 1;
                continue;
            }
            for (island_index, island) in slice.islands.iter().enumerate() {
                let mut part = island.profile.clone();
                part.slice = slice.slice_number;
                part.label = slice_part_label(set_index, slice, island_index);
                if part.entities.is_empty() {
                    skipped += 1;
                    continue;
                }
                if connect_slices && set_index == 'A' {
                    for plan in &dowel_placement.plans {
                        if plan.island_indices.iter().any(|i| {
                            dowel_islands[*i].slice_index == slice_index
                                && dowel_islands[*i].island_number == island_index + 1
                        }) {
                            part.entities
                                .push(circle_entity(plan.center, hole_diameter));
                        }
                    }
                }
                let label_profile = profile_segments(&part)?;
                let (label_center, label_height) =
                    if let Some(label) = interior_label(&part.label, &label_profile) {
                        label
                    } else {
                        let label_width = label_width_mm(&part.label, MIN_LABEL_HEIGHT);
                        let center = [
                            part.max_x + 2.0 + label_width / 2.0,
                            part.min_y - 2.0 - MIN_LABEL_HEIGHT / 2.0,
                        ];
                        part.max_x = center[0] + label_width / 2.0;
                        part.min_y = center[1] - MIN_LABEL_HEIGHT / 2.0;
                        (center, MIN_LABEL_HEIGHT)
                    };
                part.entities
                    .push(text_entity(&part.label, label_center, label_height));
                parts.push(part);
            }
        }
    }
    if parts.is_empty() {
        return Err(PluginError::Unsupported(
            "no non-empty section profiles were found".into(),
        ));
    }
    // Keep at least one full slice on a sheet in its authored orientation,
    // with the requested edge margin on both sides.
    let min_slice_width = parts.iter().map(part_width).fold(0.0_f64, f64::max) + 2.0 * margin;
    let min_slice_height = parts.iter().map(part_height).fold(0.0_f64, f64::max) + 2.0 * margin;
    let sheet_width = requested_sheet_width.max(min_slice_width).max(400.0);
    let sheet_height = requested_sheet_height.max(min_slice_height).max(400.0);
    let usable_width = sheet_width - 2.0 * margin;
    let usable_height = sheet_height - 2.0 * margin;
    let nesting_method = params
        .get("nesting_method")
        .and_then(Value::as_str)
        .unwrap_or("rectangles");
    let mut sheets = pack_parts(parts, usable_width, usable_height, margin, part_spacing)?;
    let rectangle_sheet_count = sheets.len();
    match nesting_method {
        "rectangles" => {}
        "contours" => compact_sheets(
            &mut sheets,
            usable_width,
            usable_height,
            margin,
            part_spacing,
        ),
        _ => return Err(invalid("nesting_method", "unknown nesting method")),
    }
    let stock_area = sheet_width * sheet_height;
    let sheet_usage: Vec<_> = sheets
        .iter()
        .map(|sheet| {
            sheet.placements.iter().try_fold(0.0, |area, placement| {
                Some(area + part_material_area(&placement.part)?)
            })
        })
        .collect();
    let total_area = sheet_usage.iter().copied().sum::<Option<f64>>();
    let total_stock_area = stock_area * sheets.len() as f64;
    let individual_files = || {
        sheets
            .iter()
            .enumerate()
            .map(|(i, s)| {
                (
                    format!("{prefix}-sheet-{:03}.dxf", i + 1),
                    single_sheet_dxf(
                        s,
                        i + 1,
                        sheets.len(),
                        utilization_percent(sheet_usage[i], stock_area),
                        SheetDxfContent::All,
                    )
                    .into_bytes(),
                )
            })
            .collect::<Vec<_>>()
    };
    let mut outputs = Vec::new();
    if !export_blocked && export_individual {
        outputs.extend(individual_files());
    }
    if !export_blocked && export_combined {
        outputs.push((
            format!("{prefix}-all-sheets.dxf"),
            multi_layout_dxf(
                &sheets,
                sheet_width,
                sheet_height,
                direction1,
                direction2,
                second_enabled,
                &sheet_usage,
            ),
        ));
    }
    if !export_blocked && export_zip {
        outputs.push((format!("{prefix}.zip"), zip_store(&individual_files())));
    }
    if !export_blocked && (export_preview_svg || export_pdf || export_eps) {
        let layout = sheet_export::Layout::new(&sheets, sheet_width, sheet_height)?;
        if export_preview_svg {
            outputs.push((
                format!("{prefix}-layout.svg"),
                layout.svg(margin, &sheet_usage),
            ));
        }
        if export_pdf {
            outputs.push((format!("{prefix}-all-sheets.pdf"), layout.pdf()?));
        }
        if export_eps {
            outputs.extend(
                layout
                    .eps()
                    .enumerate()
                    .map(|(i, bytes)| (format!("{prefix}-sheet-{:03}.eps", i + 1), bytes)),
            );
        }
    }
    finish_slices(generated_features, sketches, created)?;
    let nested_layout = if create_editable_layout {
        Some(create_nested_sheet_layout(
            &sheets,
            &sheet_usage,
            stock_area,
            sheet_width,
            min,
            max,
        )?)
    } else {
        None
    };
    for (name, bytes) in &outputs {
        files::write_file("exports", name, bytes.as_slice())?;
    }
    let Value::Object(export_result) = json!({
        "sections_written": parts_count(&sheets), "sheets": sheets.len(), "sheet_size_mm": [sheet_width,sheet_height],
        "nested_layout": nested_layout,
        "nesting_method": nesting_method,
        "nesting_sheets_saved": rectangle_sheet_count - sheets.len(),
        "material_utilization": {
            "part_area_mm2": total_area,
            "stock_area_mm2": total_stock_area,
            "percent": utilization_percent(total_area, total_stock_area),
            "per_sheet": sheet_usage.iter().enumerate().map(|(i, area)| json!({
                "sheet": i + 1,
                "part_area_mm2": area,
                "stock_area_mm2": stock_area,
                "percent": utilization_percent(*area, stock_area)
            })).collect::<Vec<_>>(),
        },
        "empty_sections_skipped": slice_diagnostics.iter().filter(|d| d.kind == "empty").count() + skipped, "files": outputs.iter().map(|(name,_)| name).collect::<Vec<_>>(),
        "output": "independent cross-section slices nested on user-sized stock sheets"
    }) else {
        unreachable!()
    };
    run_result.extend(export_result);
    Ok(Value::Object(run_result).to_string())
}

const OUTPUT_COMPONENT: &str = "Stacked Slice Output";

fn finish_slices(
    generated_features: Vec<String>,
    sketches: Vec<String>,
    created: &mut Vec<String>,
) -> Result<(), PluginError> {
    let component = run_json(
        "component.create",
        json!({"name":OUTPUT_COMPONENT,"activate":false}),
    )?;
    let mut features = generated_features;
    features.extend(sketches.iter().cloned());
    if !features.is_empty() {
        run_json(
            "component.move_features",
            json!({"features":features,"component":component["component"]}),
        )?;
    }
    created.clear();
    Ok(())
}

const INTERLOCK_WARNING_APPEARANCE: &str = "Interlock warning";

fn highlight_interlock_warnings(bodies: &[String]) -> Result<(), PluginError> {
    if !bodies.is_empty() {
        run_json(
            "appearance.assign",
            json!({"bodies":bodies,"color":"#ff0000","name":INTERLOCK_WARNING_APPEARANCE}),
        )?;
    }
    Ok(())
}

fn slice_positions(
    params: &Value,
    min: [f64; 3],
    max: [f64; 3],
    direction: [f64; 3],
    distribution_key: &str,
    spacing_key: &str,
    count_key: &str,
    thickness: f64,
) -> Result<(Vec<f64>, Option<f64>), PluginError> {
    let (low, high) = projected_bounds(min, max, direction);
    let extent = high - low;
    if !extent.is_finite() || extent < thickness {
        return Err(invalid(
            "material_thickness_mm",
            format!("the model is shorter than one full material layer along {distribution_key}"),
        ));
    }
    match params
        .get(distribution_key)
        .and_then(Value::as_str)
        .unwrap_or("spacing")
    {
        "spacing" => {
            let spacing = positive(params, spacing_key, 3.0)?.max(thickness);
            let n = ((extent - thickness) / spacing).floor() as usize + 1;
            let occupied = thickness + spacing * n.saturating_sub(1) as f64;
            let first = low + (extent - occupied) / 2.0 + thickness / 2.0;
            Ok((evenly_from(first, spacing, n), Some(spacing)))
        }
        "count" => {
            let requested = integer(params, count_key, 20)?;
            if requested == 0 {
                return Err(invalid(count_key, "choose at least one slice"));
            }
            let fit = (extent / thickness).floor().max(1.0) as usize;
            let n = requested.min(fit);
            if n == 1 {
                Ok((vec![(low + high) / 2.0], None))
            } else {
                let pitch = (extent - thickness) / (n - 1) as f64;
                Ok((evenly_from(low + thickness / 2.0, pitch, n), Some(pitch)))
            }
        }
        _ => Err(invalid(distribution_key, "choose `spacing` or `count`")),
    }
}

fn mesh_geometry(
    value: &Value,
    component_tree: &Value,
    bbox_min: [f64; 3],
    bbox_max: [f64; 3],
) -> Result<MeshGeometry, PluginError> {
    let positions = value
        .get("positions")
        .and_then(Value::as_array)
        .ok_or_else(|| {
            invalid(
                "body",
                "SolidCraft did not return mesh vertices for section checks",
            )
        })?;
    let triangles = value
        .get("triangles")
        .and_then(Value::as_array)
        .ok_or_else(|| {
            invalid(
                "body",
                "SolidCraft did not return mesh triangles for section checks",
            )
        })?;
    let mut positions = positions
        .iter()
        .map(|p| vec3(p))
        .collect::<Result<Vec<_>, _>>()?;
    let triangles = triangles
        .iter()
        .map(|tri| {
            let a = tri.as_array().ok_or_else(|| {
                invalid("body", "mesh triangle must contain three vertex indices")
            })?;
            if a.len() != 3 {
                return Err(invalid(
                    "body",
                    "mesh triangle must contain three vertex indices",
                ));
            }
            let mut ids = [0usize; 3];
            for (i, value) in a.iter().enumerate() {
                ids[i] = value
                    .as_u64()
                    .ok_or_else(|| invalid("body", "mesh triangle has an invalid vertex index"))?
                    as usize;
                if ids[i] >= positions.len() {
                    return Err(invalid("body", "mesh triangle refers to a missing vertex"));
                }
            }
            Ok(ids)
        })
        .collect::<Result<Vec<_>, PluginError>>()?;
    if positions.is_empty() || triangles.is_empty() {
        return Err(invalid(
            "body",
            "the selected body has no mesh triangles to section",
        ));
    }
    let component = value
        .get("component")
        .and_then(Value::as_u64)
        .ok_or_else(|| invalid("body", "SolidCraft did not identify the mesh component"))?;
    let transforms = component_world_transforms(component_tree, component)?;
    let transform = transforms
        .into_iter()
        .min_by(|a, b| {
            let score = |m: &[[f64; 4]; 4]| {
                let (lo, hi) = transformed_mesh_bounds(&positions, m);
                (0..3)
                    .map(|i| (lo[i] - bbox_min[i]).abs() + (hi[i] - bbox_max[i]).abs())
                    .sum::<f64>()
            };
            score(a).total_cmp(&score(b))
        })
        .unwrap_or(identity_matrix());
    for point in &mut positions {
        *point = transform_point(&transform, *point);
    }
    Ok(MeshGeometry {
        positions,
        triangles,
        tolerance: 0.05,
    })
}

type Matrix4 = [[f64; 4]; 4]; // column-major, matching component.list's transform

fn component_world_transforms(tree: &Value, target: u64) -> Result<Vec<Matrix4>, PluginError> {
    let components = tree
        .get("components")
        .and_then(Value::as_array)
        .ok_or_else(|| invalid("body", "SolidCraft did not return component placements"))?;
    let mut output = Vec::new();
    fn walk(
        components: &[Value],
        current: u64,
        target: u64,
        world: Matrix4,
        path: &mut Vec<u64>,
        output: &mut Vec<Matrix4>,
    ) {
        if current == target {
            output.push(world);
        }
        if path.contains(&current) {
            return;
        }
        path.push(current);
        if let Some(component) = components
            .iter()
            .find(|c| c.get("id").and_then(Value::as_u64) == Some(current))
        {
            if let Some(children) = component.get("children").and_then(Value::as_array) {
                for child in children {
                    let Some(id) = child.get("component").and_then(Value::as_u64) else {
                        continue;
                    };
                    let Some(local) = child.get("transform").and_then(matrix4) else {
                        continue;
                    };
                    walk(
                        components,
                        id,
                        target,
                        multiply_matrix(&world, &local),
                        path,
                        output,
                    );
                }
            }
        }
        path.pop();
    }
    walk(
        components,
        0,
        target,
        identity_matrix(),
        &mut Vec::new(),
        &mut output,
    );
    if output.is_empty() {
        return Err(invalid(
            "body",
            format!("mesh component {target} has no placement in the design"),
        ));
    }
    Ok(output)
}

fn matrix4(value: &Value) -> Option<Matrix4> {
    let columns = value.as_array()?;
    if columns.len() != 4 {
        return None;
    }
    let mut out = [[0.0; 4]; 4];
    for (column, c) in columns.iter().enumerate() {
        let values = c.as_array()?;
        if values.len() != 4 {
            return None;
        }
        for (row, v) in values.iter().enumerate() {
            out[column][row] = v.as_f64()?;
        }
    }
    Some(out)
}

fn identity_matrix() -> Matrix4 {
    [
        [1.0, 0.0, 0.0, 0.0],
        [0.0, 1.0, 0.0, 0.0],
        [0.0, 0.0, 1.0, 0.0],
        [0.0, 0.0, 0.0, 1.0],
    ]
}

fn multiply_matrix(a: &Matrix4, b: &Matrix4) -> Matrix4 {
    let mut out = [[0.0; 4]; 4];
    for col in 0..4 {
        for row in 0..4 {
            out[col][row] = (0..4).map(|k| a[k][row] * b[col][k]).sum();
        }
    }
    out
}

fn transform_point(matrix: &Matrix4, point: [f64; 3]) -> [f64; 3] {
    let p = [point[0], point[1], point[2], 1.0];
    let mut out = [0.0; 3];
    for row in 0..3 {
        out[row] = (0..4).map(|col| matrix[col][row] * p[col]).sum();
    }
    out
}

fn transformed_mesh_bounds(points: &[[f64; 3]], matrix: &Matrix4) -> ([f64; 3], [f64; 3]) {
    let mut min = [f64::INFINITY; 3];
    let mut max = [f64::NEG_INFINITY; 3];
    for point in points {
        let p = transform_point(matrix, *point);
        for i in 0..3 {
            min[i] = min[i].min(p[i]);
            max[i] = max[i].max(p[i]);
        }
    }
    (min, max)
}

// Host section fitting refuses a plane that misses the mesh. Check triangle
// crossings first so empty layers never invoke a failing command and abort the
// whole plugin transaction. A tiny offset avoids planes coincident with mesh
// vertices and edges, where otherwise-valid sections can be numerically
// degenerate.
fn avoid_mesh_vertex_plane(mesh: &MeshGeometry, normal: [f64; 3], offset: f64) -> f64 {
    let epsilon = (mesh.tolerance * 1e-4).max(1e-6);
    let touches_vertex = mesh
        .positions
        .iter()
        .any(|point| (dot(*point, normal) - offset).abs() <= epsilon);
    if mesh_plane_crosses_triangles(mesh, normal, offset) && !touches_vertex {
        return offset;
    }
    for step in 1..=16 {
        let delta = epsilon * step as f64;
        for candidate in [offset + delta, offset - delta] {
            let touches_vertex = mesh
                .positions
                .iter()
                .any(|point| (dot(*point, normal) - candidate).abs() <= epsilon);
            if !touches_vertex && mesh_plane_crosses_triangles(mesh, normal, candidate) {
                return candidate;
            }
        }
    }
    offset
}

fn mesh_plane_crosses_triangles(mesh: &MeshGeometry, normal: [f64; 3], offset: f64) -> bool {
    let epsilon = (mesh.tolerance * 1e-6).max(1e-7);
    mesh.triangles.iter().any(|tri| {
        let mut low = f64::INFINITY;
        let mut high = f64::NEG_INFINITY;
        for index in tri {
            let d = dot(mesh.positions[*index], normal) - offset;
            low = low.min(d);
            high = high.max(d);
        }
        low < -epsilon && high > epsilon
    })
}

// Stitch triangle-plane intersections without bridging open or branched contours.
fn mesh_section_loops(
    mesh: &MeshGeometry,
    normal: [f64; 3],
    axes: ([f64; 3], [f64; 3]),
    offset: f64,
) -> Option<Vec<Vec<[f64; 2]>>> {
    const JOIN_MM: f64 = 1e-5;
    let distances: Vec<_> = mesh
        .positions
        .iter()
        .map(|&point| dot(point, normal) - offset)
        .collect();
    let mut points = Vec::<[f64; 2]>::new();
    let mut neighbors = Vec::<Vec<usize>>::new();
    let mut cells = std::collections::BTreeMap::<(i64, i64), Vec<usize>>::new();
    for triangle in &mesh.triangles {
        let distances = triangle.map(|index| distances[index]);
        if distances.iter().all(|d| *d >= 0.0) || distances.iter().all(|d| *d <= 0.0) {
            continue;
        }
        let mut edge = Vec::with_capacity(2);
        for i in 0..3 {
            let j = (i + 1) % 3;
            if (distances[i] < 0.0) == (distances[j] < 0.0) {
                continue;
            }
            let a = mesh.positions[triangle[i]];
            let b = mesh.positions[triangle[j]];
            let fraction = distances[i] / (distances[i] - distances[j]);
            let world = std::array::from_fn(|axis| a[axis] + fraction * (b[axis] - a[axis]));
            let point = [dot(world, axes.0), dot(world, axes.1)];
            let x = (point[0] / JOIN_MM).floor() as i64;
            let y = (point[1] / JOIN_MM).floor() as i64;
            let existing = (-1..=1)
                .flat_map(|dx| (-1..=1).map(move |dy| (x.saturating_add(dx), y.saturating_add(dy))))
                .filter_map(|cell| cells.get(&cell))
                .flatten()
                .copied()
                .find(|&index| distance2(points[index], point) <= JOIN_MM * JOIN_MM);
            let index = existing.unwrap_or_else(|| {
                let index = points.len();
                points.push(point);
                neighbors.push(Vec::with_capacity(2));
                cells.entry((x, y)).or_default().push(index);
                index
            });
            edge.push(index);
        }
        let [a, b] = edge.as_slice() else { return None };
        if a != b && !neighbors[*a].contains(b) {
            neighbors[*a].push(*b);
            neighbors[*b].push(*a);
        }
    }
    if neighbors
        .iter()
        .any(|links| !links.is_empty() && links.len() != 2)
    {
        return None;
    }
    let mut loops = Vec::new();
    let mut visited = vec![false; points.len()];
    for start in 0..points.len() {
        if visited[start] || neighbors[start].is_empty() {
            continue;
        }
        let mut contour = vec![points[start]];
        visited[start] = true;
        let (mut previous, mut next) = (start, neighbors[start][0]);
        while next != start {
            if visited[next] {
                return None;
            }
            visited[next] = true;
            contour.push(points[next]);
            let links = &neighbors[next];
            (previous, next) = (
                next,
                if links[0] == previous {
                    links[1]
                } else {
                    links[0]
                },
            );
        }
        if contour.len() < 3 {
            return None;
        }
        loops.push(contour);
    }
    (!loops.is_empty()).then_some(loops)
}

fn parse_slice_omissions(
    params: &Value,
    key: &str,
    count: usize,
) -> Result<std::collections::HashSet<usize>, PluginError> {
    let Some(value) = params.get(key) else {
        return Ok(std::collections::HashSet::new());
    };
    let Some(text) = value.as_str() else {
        return Err(invalid(
            key,
            "enter slice numbers as a comma-separated list, such as `2,5-7`",
        ));
    };
    let mut omitted = std::collections::HashSet::new();
    if text.trim().is_empty() {
        return Ok(omitted);
    }
    for token in text.split(',') {
        let token = token.trim();
        if token.is_empty() {
            return Err(invalid(
                key,
                "empty entries are not valid; use numbers or ranges such as `2,5-7`",
            ));
        }
        let (first, last) = if let Some((a, b)) = token.split_once('-') {
            let first = a
                .trim()
                .parse::<usize>()
                .map_err(|_| invalid(key, format!("`{token}` is not a valid slice range")))?;
            let last = b
                .trim()
                .parse::<usize>()
                .map_err(|_| invalid(key, format!("`{token}` is not a valid slice range")))?;
            (first, last)
        } else {
            let n = token
                .parse::<usize>()
                .map_err(|_| invalid(key, format!("`{token}` is not a valid slice number")))?;
            (n, n)
        };
        if first == 0 || last == 0 || first > last || last > count {
            return Err(invalid(
                key,
                format!("`{token}` must be an ascending range within 1-{count}"),
            ));
        }
        omitted.extend(first..=last);
    }
    Ok(omitted)
}

fn slice_diagnostics_json(diagnostics: &[SliceDiagnostic]) -> Vec<Value> {
    diagnostics.iter().map(|d|json!({"set":d.set.to_string(),"slice":d.slice_number,"offset_mm":d.offset_mm,"kind":d.kind,"detail":d.detail})).collect()
}

fn slice_diagnostic_summary(diagnostics: &[SliceDiagnostic]) -> String {
    let reportable: Vec<&SliceDiagnostic> =
        diagnostics.iter().filter(|d| d.kind != "omitted").collect();
    let omitted = diagnostics.iter().filter(|d| d.kind == "omitted").count();
    if reportable.is_empty() && omitted == 0 {
        return String::new();
    }
    let empty = reportable.iter().filter(|d| d.kind == "empty").count();
    let invalid = reportable.iter().filter(|d| d.kind == "invalid").count();
    let thin = reportable.iter().filter(|d| d.kind == "thin").count();
    let mut counts = Vec::new();
    if empty > 0 {
        counts.push(format!("{empty} empty section(s) skipped"));
    }
    if invalid > 0 {
        counts.push(format!("{invalid} invalid section(s) skipped"));
    }
    if thin > 0 {
        counts.push(format!("{thin} thin profile(s) flagged"));
    }
    if omitted > 0 {
        counts.push(format!("{omitted} slice(s) omitted by request"));
    }
    if reportable.is_empty() {
        return format!("Slice diagnostics: {}.", counts.join(", "));
    }
    let details = reportable
        .iter()
        .take(6)
        .map(|d| {
            format!(
                "{}-{} {} at {:.3} mm: {}",
                d.set, d.slice_number, d.kind, d.offset_mm, d.detail
            )
        })
        .collect::<Vec<_>>()
        .join("; ");
    let remaining = reportable.len().saturating_sub(6);
    format!(
        "Slice diagnostics: {}. {}{}",
        counts.join(", "),
        details,
        if remaining > 0 {
            format!("; and {remaining} more")
        } else {
            String::new()
        }
    )
}

fn combined_warning(
    diagnostics: &[SliceDiagnostic],
    dowels: &DowelPlacement,
    islands: &[DowelIsland],
    unsupported: &[String],
    interlock: &str,
) -> String {
    [
        slice_diagnostic_summary(diagnostics),
        dowel_warning(dowels, islands),
        interlock.to_string(),
        if unsupported.is_empty() {
            String::new()
        } else {
            format!(
                "No material overlap with the preceding assembly layer: {}.",
                unsupported.join(", ")
            )
        },
    ]
    .into_iter()
    .filter(|s| !s.is_empty())
    .collect::<Vec<_>>()
    .join(" ")
}

fn slice_part_label(set: char, slice: &SliceBody, island_index: usize) -> String {
    let number = slice.slice_number;
    if slice.islands.len() > 1 {
        format!("{set}-{number}.{}", island_index + 1)
    } else {
        format!("{set}-{number}")
    }
}

fn unsupported_assembly_islands(slices: &[SliceBody]) -> Vec<String> {
    let mut unsupported = Vec::new();
    let mut preceding: Vec<Option<SliceProfile>> = Vec::new();
    for slice in slices {
        let profiles: Vec<_> = slice
            .islands
            .iter()
            .map(|island| profile_segments(&island.profile).ok())
            .collect();
        if !preceding.is_empty() && preceding.iter().all(Option::is_some) {
            for (index, profile) in profiles.iter().enumerate() {
                if let Some(profile) = profile {
                    if !preceding
                        .iter()
                        .flatten()
                        .any(|other| profiles_overlap(profile, other))
                    {
                        unsupported.push(slice_part_label('A', slice, index));
                    }
                }
            }
        }
        preceding = profiles;
    }
    unsupported
}

fn profiles_overlap(a: &SliceProfile, b: &SliceProfile) -> bool {
    let low = a.min_y.max(b.min_y);
    let high = a.max_y.min(b.max_y);
    if low >= high || a.min_x.max(b.min_x) >= a.max_x.min(b.max_x) {
        return false;
    }

    fn crossings(profile: &SliceProfile, y: f64) -> Vec<f64> {
        let mut xs = Vec::new();
        for edge in &profile.segments {
            if (edge.a[1] > y) != (edge.b[1] > y) {
                let t = (y - edge.a[1]) / (edge.b[1] - edge.a[1]);
                xs.push(edge.a[0] + t * (edge.b[0] - edge.a[0]));
            }
        }
        xs.sort_unstable_by(f64::total_cmp);
        xs
    }

    let overlap_at = |y| {
        let a = crossings(a, y);
        let b = crossings(b, y);
        let mut a = a.chunks_exact(2).peekable();
        let mut b = b.chunks_exact(2).peekable();
        while let (Some(left), Some(right)) = (a.peek(), b.peek()) {
            if left[0].max(right[0]) < left[1].min(right[1]) {
                return true;
            }
            if left[1] < right[1] {
                a.next();
            } else {
                b.next();
            }
        }
        false
    };

    let mut levels = vec![low, high];
    levels.extend(
        a.segments
            .iter()
            .chain(&b.segments)
            .flat_map(|edge| [edge.a[1], edge.b[1]])
            .filter(|y| low < *y && *y < high),
    );
    levels.sort_unstable_by(f64::total_cmp);
    levels.dedup();
    if levels
        .windows(2)
        .any(|ys| overlap_at((ys[0] + ys[1]) / 2.0))
    {
        return true;
    }

    // A strict boundary crossing can create overlap between sampled scanlines.
    a.segments.iter().any(|left| {
        b.segments.iter().any(|right| {
            let c = orientation(left.a, left.b, right.a);
            let d = orientation(left.a, left.b, right.b);
            let a = orientation(right.a, right.b, left.a);
            let b = orientation(right.a, right.b, left.b);
            c * d < 0.0 && a * b < 0.0
        })
    })
}

fn diagnose_thin_slices(
    set1: &[SliceBody],
    set2: &[SliceBody],
    axes1: ([f64; 3], [f64; 3]),
    axes2: ([f64; 3], [f64; 3]),
    thickness: f64,
    diagnostics: &mut Vec<SliceDiagnostic>,
) -> Result<(), PluginError> {
    let design = run_json(
        "document.inspect",
        json!({"bodies":true,"measure":true,"timeline":false}),
    )?;
    let bodies = design
        .get("bodies")
        .and_then(Value::as_array)
        .ok_or_else(|| {
            invalid(
                "body",
                "SolidCraft did not return generated slice bounds for diagnostics",
            )
        })?;
    for (slices, axes, set_label) in [(set1, axes1, 'A'), (set2, axes2, 'B')] {
        for slice in slices {
            let mut min_width = f64::INFINITY;
            for name in &slice.body_names {
                let Some(body) = bodies
                    .iter()
                    .find(|b| b.get("name").and_then(Value::as_str) == Some(name))
                else {
                    continue;
                };
                let Ok((min, max)) = bbox(body) else { continue };
                let (width, height) = projected_box_spans(min, max, axes);
                min_width = min_width.min(width.min(height));
            }
            if min_width.is_finite() && min_width + 1e-6 < thickness {
                diagnostics.push(SliceDiagnostic{set:set_label,slice_number:slice.slice_number,offset_mm:slice.offset_mm,kind:"thin",detail:format!("minimum projected profile span is {:.3} mm, below the {:.3} mm material thickness (bounding-box estimate)",min_width,thickness)});
            }
        }
    }
    Ok(())
}

fn projected_box_spans(min: [f64; 3], max: [f64; 3], axes: ([f64; 3], [f64; 3])) -> (f64, f64) {
    let mut low = [f64::INFINITY; 2];
    let mut high = [f64::NEG_INFINITY; 2];
    for x in [min[0], max[0]] {
        for y in [min[1], max[1]] {
            for z in [min[2], max[2]] {
                let p = [x, y, z];
                for (i, axis) in [axes.0, axes.1].iter().enumerate() {
                    let v = dot(p, *axis);
                    low[i] = low[i].min(v);
                    high[i] = high[i].max(v);
                }
            }
        }
    }
    (high[0] - low[0], high[1] - low[1])
}

fn create_slice_set(
    source: &str,
    mesh: &MeshGeometry,
    set: usize,
    normal: [f64; 3],
    axes: ([f64; 3], [f64; 3]),
    positions: &[f64],
    thickness: f64,
    capture: bool,
    hollowed: bool,
    omitted: &std::collections::HashSet<usize>,
    created: &mut Vec<String>,
    sketches: &mut Vec<String>,
    generated_features: &mut Vec<String>,
    diagnostics: &mut Vec<SliceDiagnostic>,
    reusable: Option<&[SliceBody]>,
) -> Result<Vec<SliceBody>, PluginError> {
    let mut slices = Vec::new();
    for (i, offset) in positions.iter().enumerate() {
        let slice_number = i + 1;
        let set_label = if set == 1 { 'A' } else { 'B' };
        if omitted.contains(&slice_number) {
            diagnostics.push(SliceDiagnostic {
                set: set_label,
                slice_number,
                offset_mm: *offset,
                kind: "omitted",
                detail: "Omitted by request.".into(),
            });
            continue;
        }
        let name = format!("Stack Set {set} Slice {:03}", i + 1);
        if let Some(existing) =
            reusable.and_then(|slices| slices.iter().find(|slice| slice.offset_mm == *offset))
        {
            let mut reused = existing.clone();
            reused.slice_number = slice_number;
            slices.push(reused);
            continue;
        }
        let safe_offset = avoid_mesh_vertex_plane(mesh, normal, *offset);
        if !mesh_plane_crosses_triangles(mesh, normal, safe_offset) {
            diagnostics.push(SliceDiagnostic {
                set: set_label,
                slice_number,
                offset_mm: *offset,
                kind: "empty",
                detail:
                    "The requested layer does not cross the model surface; empty slice skipped."
                        .into(),
            });
            continue;
        }
        let mut result = create_slice(
            source,
            normal,
            axes,
            safe_offset,
            thickness,
            &name,
            capture,
            hollowed,
            slice_number,
            created,
            sketches,
            generated_features,
            None,
        );
        if matches!(&result, Ok(None)) || result.as_ref().is_err_and(is_invalid_section_error) {
            if let Some(loops) = mesh_section_loops(mesh, normal, axes, safe_offset) {
                result = create_slice(
                    source,
                    normal,
                    axes,
                    safe_offset,
                    thickness,
                    &name,
                    capture,
                    hollowed,
                    slice_number,
                    created,
                    sketches,
                    generated_features,
                    Some(&loops),
                );
            }
        }
        match result {
            Ok(Some((profile, islands, body_names))) => slices.push(SliceBody {
                slice_number,
                offset_mm: *offset,
                plane_offset_mm: safe_offset,
                profile,
                islands,
                body_names,
            }),
            Ok(None) => diagnostics.push(SliceDiagnostic {
                set: set_label,
                slice_number,
                offset_mm: *offset,
                kind: "empty",
                detail: "The section plane produced no closed profile; slice skipped.".into(),
            }),
            Err(error) if is_invalid_section_error(&error) => diagnostics.push(SliceDiagnostic {
                set: set_label,
                slice_number,
                offset_mm: *offset,
                kind: "invalid",
                detail: plugin_error_message(&error),
            }),
            Err(error) => return Err(error),
        }
    }
    Ok(slices)
}

fn create_slice(
    source: &str,
    normal: [f64; 3],
    axes: ([f64; 3], [f64; 3]),
    offset: f64,
    thickness: f64,
    name: &str,
    capture: bool,
    hollowed: bool,
    index: usize,
    created: &mut Vec<String>,
    sketches: &mut Vec<String>,
    generated_features: &mut Vec<String>,
    mesh_loops: Option<&[Vec<[f64; 2]>]>,
) -> Result<Option<(Option<DxfPart>, Vec<SliceIsland>, Vec<String>)>, PluginError> {
    let origin = [normal[0] * offset, normal[1] * offset, normal[2] * offset];
    let profile = format!("{name} Profile");
    run_json(
        "sketch.create",
        json!({"plane":{"origin":origin,"x_dir":axes.0,"y_dir":axes.1},"name":profile}),
    )?;
    if let Some(loops) = mesh_loops {
        for points in loops {
            if let Err(error) = run_json(
                "sketch.line",
                json!({"points": points, "closed": true, "infer": false}),
            ) {
                let _ = commands::run("sketch.cancel", "{}");
                return Err(error);
            }
        }
    } else {
        let fitted = match run_json("sketch.fit_curves_to_section", json!({"body":source})) {
            Ok(v) => v,
            Err(e) if is_empty_section_error(&e) => {
                let _ = commands::run("sketch.cancel", "{}");
                return Ok(None);
            }
            Err(e) => {
                let _ = commands::run("sketch.cancel", "{}");
                return Err(e);
            }
        };
        if fitted
            .pointer("/created/curves")
            .and_then(Value::as_array)
            .map(Vec::len)
            .unwrap_or(0)
            == 0
        {
            let _ = commands::run("sketch.cancel", "{}");
            return Ok(None);
        }
        if let Err(e) = repair_section_profile(&profile) {
            let _ = commands::run("sketch.cancel", "{}");
            return Err(e);
        }
    }
    let detail = if capture || hollowed {
        match run_json("sketch.inspect", json!({"sketch":profile})) {
            Ok(detail) => Some(detail),
            Err(e) => {
                let _ = commands::run("sketch.cancel", "{}");
                return Err(e);
            }
        }
    } else {
        None
    };
    let material_profiles = if hollowed {
        match detail
            .as_ref()
            .ok_or_else(|| invalid("section", "SolidCraft returned no section profile details"))
            .and_then(material_profile_indices)
        {
            Ok(indices) => Some(indices),
            Err(e) => {
                let _ = commands::run("sketch.cancel", "{}");
                return Err(e);
            }
        }
    } else {
        None
    };
    let (section, island_parts) = if capture {
        match sketch_profile_parts(
            detail.as_ref().unwrap(),
            index,
            material_profiles.as_deref(),
        ) {
            Ok(parts) => parts,
            Err(e) => {
                let _ = commands::run("sketch.cancel", "{}");
                return Err(e);
            }
        }
    } else {
        (None, Vec::new())
    };
    let extrusion_profiles =
        material_profiles.map_or_else(|| json!("all"), |indices| json!(indices));
    let mut extrude_params = json!({"sketch":profile,"profiles":extrusion_profiles,"distance":thickness,"direction":"symmetric","operation":"new","name":name,"body_name":name});
    if hollowed {
        extrude_params["exact_regions"] = json!(true);
    }
    let extruded = match run_json("solid.extrude", extrude_params) {
        Ok(v) => v,
        Err(e) => {
            let _ = commands::run("sketch.cancel", "{}");
            return Err(e);
        }
    };
    let mut body_names: Vec<String> = extruded
        .get("created_bodies")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_string)
        .collect();
    if body_names.is_empty() {
        body_names.push(name.to_string());
    }
    let islands: Vec<SliceIsland> = if island_parts.len() == body_names.len() {
        island_parts
            .into_iter()
            .zip(body_names.iter())
            .map(|(profile, body)| SliceIsland {
                names: vec![body.clone()],
                profile,
            })
            .collect()
    } else if !island_parts.is_empty() {
        island_parts
            .into_iter()
            .map(|profile| SliceIsland {
                names: body_names.clone(),
                profile,
            })
            .collect()
    } else {
        section
            .clone()
            .map(|profile| {
                vec![SliceIsland {
                    names: body_names.clone(),
                    profile,
                }]
            })
            .unwrap_or_default()
    };
    created.extend(body_names.iter().cloned());
    sketches.push(profile);
    generated_features.push(name.to_string());
    Ok(Some((section, islands, body_names)))
}

fn is_empty_section_error(error: &PluginError) -> bool {
    let message = match error {
        PluginError::CommandFailed(failure) => format!("{} {}", failure.command, failure.reason),
        PluginError::InvalidInput(failure) | PluginError::InvalidManifest(failure) => {
            format!("{} {}", failure.field, failure.reason)
        }
        PluginError::Unsupported(message)
        | PluginError::PermissionDenied(message)
        | PluginError::LimitExceeded(message)
        | PluginError::Trap(message) => message.clone(),
        PluginError::Cancelled => return false,
    };
    let message = message.to_ascii_lowercase();
    message.contains("projects to nothing") || message.contains("project to nothing")
}

fn is_invalid_section_error(error: &PluginError) -> bool {
    match error {
        PluginError::InvalidInput(failure) => {
            failure.field.eq_ignore_ascii_case("section")
                || (failure.field.eq_ignore_ascii_case("sketch")
                    && ["profile", "curve", "open", "region"]
                        .iter()
                        .any(|needle| failure.reason.to_ascii_lowercase().contains(needle)))
        }
        PluginError::Unsupported(message) => {
            let m = message.to_ascii_lowercase();
            m.contains("section profile")
                || m.contains("no closed solid profile")
                || m.contains("invalid section")
                || m.contains("non-manifold section")
        }
        PluginError::CommandFailed(failure) => [
            "sketch.fit_curves_to_section",
            "sketch.loose_ends",
            "sketch.inspect",
            "sketch.constraint.coincident",
            "solid.extrude",
        ]
        .contains(&failure.command.as_str()),
        _ => false,
    }
}

fn plugin_error_message(error: &PluginError) -> String {
    match error {
        PluginError::CommandFailed(failure) => format!("{}: {}", failure.command, failure.reason),
        PluginError::InvalidInput(failure) | PluginError::InvalidManifest(failure) => {
            format!("{}: {}", failure.field, failure.reason)
        }
        PluginError::Unsupported(message)
        | PluginError::PermissionDenied(message)
        | PluginError::LimitExceeded(message)
        | PluginError::Trap(message) => message.clone(),
        PluginError::Cancelled => "operation cancelled".into(),
    }
}

// Section fitting can leave tiny endpoint gaps on mesh-derived contours. Join
// only mutually-nearest open endpoints within 0.2 mm; larger gaps are kept as
// errors so unrelated contours are never silently bridged.
fn repair_section_profile(sketch: &str) -> Result<(), PluginError> {
    let loose = run_json("sketch.loose_ends", json!({"sketch":sketch}))?;
    let open = loose
        .get("open")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let has_untied = loose
        .get("untied")
        .and_then(Value::as_array)
        .is_some_and(|ends| !ends.is_empty());
    if has_untied {
        // Most fitted section profiles are already tied. Avoid spending a host
        // call on the no-op tie command for each such slice.
        let _ = run_json("sketch.loose_ends.tie", json!({"sketch":sketch}));
    }
    if open.is_empty() {
        return Ok(());
    }
    let detail = run_json("sketch.inspect", json!({"sketch":sketch}))?;
    let points = detail
        .get("points")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut ends = Vec::new();
    for endpoint in &open {
        let Some(id) = endpoint.get("point").and_then(Value::as_str) else {
            continue;
        };
        if let Some(position) = points
            .iter()
            .find(|p| p.get("id").and_then(Value::as_str) == Some(id))
            .and_then(point_xy)
        {
            ends.push((id.to_string(), position));
        }
    }
    let mut partners = vec![None; ends.len()];
    for i in 0..ends.len() {
        let mut closest = (f64::INFINITY, None);
        for j in 0..ends.len() {
            if i == j {
                continue;
            }
            let d = distance2(ends[i].1, ends[j].1);
            if d < closest.0 {
                closest = (d, Some(j));
            }
        }
        if closest.0 <= 0.2 * 0.2 {
            partners[i] = closest.1;
        }
    }
    for i in 0..ends.len() {
        let Some(j) = partners[i] else { continue };
        if j <= i || partners[j] != Some(i) {
            continue;
        }
        // Point ids are already scoped by the `sketch` argument. Passing them
        // as `{sketch, point}` operands makes the host interpret each point as
        // geometry to project, which it rejects when the source is this sketch.
        run_json(
            "sketch.constraint.coincident",
            json!({"sketch":sketch,"a":ends[i].0,"b":ends[j].0}),
        )?;
    }
    let remaining = run_json("sketch.loose_ends", json!({"sketch":sketch}))?;
    let still_open = remaining
        .get("open")
        .and_then(Value::as_array)
        .map(Vec::len)
        .unwrap_or(0);
    if still_open > 0 {
        return Err(PluginError::Unsupported(format!(
            "Section profile `{sketch}` still has {still_open} open endpoints after joining endpoint pairs within 0.2 mm; no extrusion was made"
        )));
    }
    Ok(())
}

fn point_xy(point: &Value) -> Option<[f64; 2]> {
    for key in ["position", "coordinates", "at", "xy"] {
        if let Some(a) = point.get(key).and_then(Value::as_array) {
            if a.len() >= 2 {
                if let (Some(x), Some(y)) = (a[0].as_f64(), a[1].as_f64()) {
                    return Some([x, y]);
                }
            }
        }
        if let Some(o) = point.get(key) {
            if let (Some(x), Some(y)) = (
                o.get("x").and_then(Value::as_f64),
                o.get("y").and_then(Value::as_f64),
            ) {
                return Some([x, y]);
            }
        }
    }
    if let (Some(x), Some(y)) = (
        point.get("x").and_then(Value::as_f64),
        point.get("y").and_then(Value::as_f64),
    ) {
        return Some([x, y]);
    }
    None
}

fn distance2(a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)
}

fn delete_bodies(names: &[String]) -> Result<(), PluginError> {
    let mut unique = std::collections::HashSet::new();
    let items: Vec<Value> = names
        .iter()
        .filter(|n| unique.insert((*n).clone()))
        .map(|name| json!({"type":"body","name":name}))
        .collect();
    if items.is_empty() {
        return Ok(());
    }
    run_json("selection.delete", json!({"items":items})).map(|_| ())
}

fn sketch_profile_parts(
    detail: &Value,
    slice: usize,
    material_profiles: Option<&[usize]>,
) -> Result<(Option<DxfPart>, Vec<DxfPart>), PluginError> {
    let curves = detail
        .get("curves")
        .and_then(Value::as_array)
        .ok_or_else(|| invalid("section", "SolidCraft returned no sketch curves"))?;
    let profile_groups = detail
        .get("profiles")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut all_outer_ids = std::collections::HashSet::new();
    let mut all_hole_ids = std::collections::HashSet::new();
    let mut islands = Vec::new();
    for (index, group) in profile_groups.iter().enumerate() {
        let profile_index = group
            .get("index")
            .and_then(Value::as_u64)
            .map_or(index, |value| value as usize);
        if material_profiles.is_some_and(|indices| !indices.contains(&profile_index)) {
            continue;
        }
        let mut outer_ids = std::collections::HashSet::new();
        let mut hole_ids = std::collections::HashSet::new();
        if let Some(ids) = group.get("curves") {
            collect_curve_ids(ids, &mut outer_ids);
        }
        if let Some(ids) = group.get("holes") {
            collect_curve_ids(ids, &mut hole_ids);
        }
        all_outer_ids.extend(outer_ids.iter().cloned());
        all_hole_ids.extend(hole_ids.iter().cloned());
        let island = part_from_curve_ids(curves, slice, &outer_ids, &hole_ids)?;
        if let Some(island) = island {
            islands.push(island);
        }
    }
    let section = part_from_curve_ids(curves, slice, &all_outer_ids, &all_hole_ids)?;
    if islands.is_empty() {
        if let Some(part) = section.clone() {
            islands.push(part);
        }
    }
    Ok((section, islands))
}

fn part_from_curve_ids(
    curves: &[Value],
    slice: usize,
    outer_ids: &std::collections::HashSet<String>,
    hole_ids: &std::collections::HashSet<String>,
) -> Result<Option<DxfPart>, PluginError> {
    let mut entities = Vec::new();
    for curve in curves {
        if curve
            .get("construction")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            continue;
        }
        if let Some(id) = curve.get("id").and_then(Value::as_str) {
            let layer = if hole_ids.contains(id) {
                "HOLES"
            } else if outer_ids.contains(id) {
                "OUTLINE"
            } else {
                continue;
            };
            entities.push(sketch_curve_entity(curve, layer)?);
        }
    }
    let mut bounds = (
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    );
    for entity in &entities {
        include_entity_bounds(entity, &mut bounds)?;
    }
    if entities.is_empty() || !bounds.0.is_finite() {
        return Ok(None);
    }
    Ok(Some(DxfPart {
        slice,
        label: String::new(),
        entities,
        min_x: bounds.0,
        min_y: bounds.1,
        max_x: bounds.2,
        max_y: bounds.3,
    }))
}

fn collect_curve_ids(value: &Value, ids: &mut std::collections::HashSet<String>) {
    match value {
        Value::String(s) => {
            ids.insert(s.clone());
        }
        Value::Array(values) => {
            for value in values {
                collect_curve_ids(value, ids);
            }
        }
        _ => {}
    }
}

fn material_profile_indices(detail: &Value) -> Result<Vec<usize>, PluginError> {
    let groups = detail
        .get("profiles")
        .and_then(Value::as_array)
        .ok_or_else(|| {
            invalid(
                "section",
                "SolidCraft returned no section profiles for hollow slicing",
            )
        })?;
    if groups.is_empty() {
        return Err(invalid(
            "section",
            "SolidCraft returned no section profiles for hollow slicing",
        ));
    }
    let outer_ids: Vec<std::collections::HashSet<String>> = groups
        .iter()
        .map(|group| {
            let mut ids = std::collections::HashSet::new();
            if let Some(curves) = group.get("curves") {
                collect_curve_ids(curves, &mut ids);
            }
            ids
        })
        .collect();
    let mut parents = vec![None; groups.len()];
    for (child, loop_ids) in outer_ids.iter().enumerate() {
        for (parent, group) in groups.iter().enumerate() {
            if child == parent {
                continue;
            }
            let Some(holes) = group.get("holes").and_then(Value::as_array) else {
                continue;
            };
            if holes.iter().any(|hole| {
                let mut ids = std::collections::HashSet::new();
                collect_curve_ids(hole, &mut ids);
                ids == *loop_ids
            }) {
                parents[child] = Some(parent);
                break;
            }
        }
    }
    let mut selected = Vec::new();
    for i in 0..groups.len() {
        let mut depth = 0usize;
        let mut parent = parents[i];
        let mut seen = std::collections::HashSet::new();
        while let Some(index) = parent {
            if !seen.insert(index) {
                break;
            }
            depth += 1;
            parent = parents[index];
        }
        if depth % 2 == 0 {
            selected.push(
                groups[i]
                    .get("index")
                    .and_then(Value::as_u64)
                    .unwrap_or(i as u64) as usize,
            );
        }
    }
    if selected.is_empty() {
        return Err(invalid(
            "section",
            "SolidCraft returned no material regions for hollow slicing",
        ));
    }
    Ok(selected)
}

fn sketch_curve_entity(curve: &Value, layer: &str) -> Result<DxfEntity, PluginError> {
    let kind = curve.get("type").and_then(Value::as_str).unwrap_or("");
    let point = |key: &str| -> Result<[f64; 2], PluginError> {
        let a = curve
            .get(key)
            .and_then(Value::as_array)
            .ok_or_else(|| invalid("section", format!("section {kind} has no {key}")))?;
        if a.len() < 2 {
            return Err(invalid(
                "section",
                format!("section {kind} has an invalid {key}"),
            ));
        }
        Ok([
            a[0].as_f64()
                .ok_or_else(|| invalid("section", "invalid section coordinate"))?,
            a[1].as_f64()
                .ok_or_else(|| invalid("section", "invalid section coordinate"))?,
        ])
    };
    let num = |key: &str| {
        curve
            .get(key)
            .and_then(Value::as_f64)
            .ok_or_else(|| invalid("section", format!("section {kind} has no {key}")))
    };
    let entity = match kind {
        "line" => {
            let a = point("start_at")?;
            let b = point("end_at")?;
            DxfEntity {
                kind: "LINE".into(),
                layer: layer.into(),
                pairs: vec![
                    (10, a[0].to_string()),
                    (20, a[1].to_string()),
                    (11, b[0].to_string()),
                    (21, b[1].to_string()),
                ],
            }
        }
        "circle" => {
            let c = point("center_at")?;
            DxfEntity {
                kind: "CIRCLE".into(),
                layer: layer.into(),
                pairs: vec![
                    (10, c[0].to_string()),
                    (20, c[1].to_string()),
                    (40, num("radius")?.abs().to_string()),
                ],
            }
        }
        "arc" => {
            let c = point("center_at")?;
            let start = point("start_at")?;
            let end = point("end_at")?;
            let clockwise = curve
                .get("clockwise")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let a0 = (start[1] - c[1]).atan2(start[0] - c[0]);
            let a1 = (end[1] - c[1]).atan2(end[0] - c[0]);
            let mut magnitude = if clockwise {
                (a0 - a1).rem_euclid(std::f64::consts::TAU)
            } else {
                (a1 - a0).rem_euclid(std::f64::consts::TAU)
            };
            if magnitude < 1e-10 {
                magnitude = std::f64::consts::TAU;
            }
            let sweep = if clockwise { -magnitude } else { magnitude };
            let radius = num("radius")?.abs();
            let steps = ((sweep.abs().to_degrees() / 5.0).ceil() as usize).max(1);
            let mut pairs = Vec::with_capacity(steps * 2 + 1);
            pairs.push((70, "0".into()));
            for i in 0..=steps {
                let angle = a0 + sweep * i as f64 / steps as f64;
                pairs.push((10, (c[0] + radius * angle.cos()).to_string()));
                pairs.push((20, (c[1] + radius * angle.sin()).to_string()));
            }
            DxfEntity {
                kind: "LWPOLYLINE".into(),
                layer: layer.into(),
                pairs,
            }
        }
        "ellipse" => {
            let c = point("center_at")?;
            let major = point("major_at")?;
            let rx = (major[0] - c[0]).hypot(major[1] - c[1]);
            let ry = num("minor_radius")?.abs();
            if rx <= 1e-12 || ry <= 1e-12 {
                return Err(invalid("section", "section ellipse has zero radius"));
            }
            let theta = (major[1] - c[1]).atan2(major[0] - c[0]);
            let steps = 96usize;
            let mut pairs = vec![(70, "1".into())];
            for i in 0..steps {
                let t = std::f64::consts::TAU * i as f64 / steps as f64;
                let x = c[0] + rx * t.cos() * theta.cos() - ry * t.sin() * theta.sin();
                let y = c[1] + rx * t.cos() * theta.sin() + ry * t.sin() * theta.cos();
                pairs.push((10, x.to_string()));
                pairs.push((20, y.to_string()));
            }
            DxfEntity {
                kind: "LWPOLYLINE".into(),
                layer: layer.into(),
                pairs,
            }
        }
        other => {
            return Err(PluginError::Unsupported(format!(
                "DXF export cannot yet approximate section curve type `{other}` without SolidCraft's file command permission"
            )));
        }
    };
    Ok(entity)
}

fn circle_entity(center: [f64; 2], diameter: f64) -> DxfEntity {
    DxfEntity {
        kind: "CIRCLE".into(),
        layer: "HOLES".into(),
        pairs: vec![
            (10, center[0].to_string()),
            (20, center[1].to_string()),
            (40, (diameter / 2.0).to_string()),
        ],
    }
}

fn text_entity(text: &str, at: [f64; 2], height: f64) -> DxfEntity {
    DxfEntity {
        kind: "TEXT".into(),
        layer: "GUIDE".into(),
        pairs: vec![
            (10, at[0].to_string()),
            (20, at[1].to_string()),
            (40, height.to_string()),
            (1, text.into()),
            (72, "1".into()),
            (73, "2".into()),
            (11, at[0].to_string()),
            (21, at[1].to_string()),
        ],
    }
}

fn label_width_mm(text: &str, height: f64) -> f64 {
    text.chars().count() as f64 * height * 0.65
}

const MIN_LABEL_HEIGHT: f64 = 5.0;
const MAX_LABEL_HEIGHT: f64 = 20.0;

fn interior_label(text: &str, profile: &SliceProfile) -> Option<([f64; 2], f64)> {
    let center = [
        (profile.min_x + profile.max_x) / 2.0,
        (profile.min_y + profile.max_y) / 2.0,
    ];
    let fit_height = |at| {
        let mut height = MIN_LABEL_HEIGHT;
        // Search the original half-millimetre text sizes.
        for step in (0..5).rev() {
            let candidate = height + 0.5 * (1 << step) as f64;
            if candidate <= MAX_LABEL_HEIGHT && label_fits(text, at, candidate, profile) {
                height = candidate;
            }
        }
        height
    };
    if label_fits(text, center, MIN_LABEL_HEIGHT, profile) {
        return Some((center, fit_height(center)));
    }
    let half_w = label_width_mm(text, MIN_LABEL_HEIGHT) / 2.0 + 1.0;
    let half_h = MIN_LABEL_HEIGHT / 2.0 + 1.0;
    let left = profile.min_x + half_w;
    let bottom = profile.min_y + half_h;
    let width = profile.max_x - half_w - left;
    let height = profile.max_y - half_h - bottom;
    if width < 0.0 || height < 0.0 {
        return None;
    }
    let mut candidates = Vec::new();
    const STEPS: usize = 20;
    for row in 0..=STEPS {
        for col in 0..=STEPS {
            candidates.push([
                left + width * col as f64 / STEPS as f64,
                bottom + height * row as f64 / STEPS as f64,
            ]);
        }
    }
    candidates.sort_by(|a, b| distance2(*a, center).total_cmp(&distance2(*b, center)));
    candidates
        .into_iter()
        .find(|&at| label_fits(text, at, MIN_LABEL_HEIGHT, profile))
        .map(|at| (at, fit_height(at)))
}

fn label_fits(text: &str, center: [f64; 2], height: f64, profile: &SliceProfile) -> bool {
    let half_w = label_width_mm(text, height) / 2.0 + 0.5;
    let half_h = height / 2.0 + 0.5;
    let min = [center[0] - half_w, center[1] - half_h];
    let max = [center[0] + half_w, center[1] + half_h];
    for corner in [
        [min[0], min[1]],
        [min[0], max[1]],
        [max[0], min[1]],
        [max[0], max[1]],
        center,
    ] {
        if !profile_contains(profile, corner, 0.5) {
            return false;
        }
    }
    for segment in &profile.segments {
        if point_in_rect(segment.a, min, max)
            || point_in_rect(segment.b, min, max)
            || segment_crosses_rect(segment.a, segment.b, min, max)
        {
            return false;
        }
    }
    true
}

fn point_in_rect(p: [f64; 2], min: [f64; 2], max: [f64; 2]) -> bool {
    p[0] >= min[0] && p[0] <= max[0] && p[1] >= min[1] && p[1] <= max[1]
}

fn segment_crosses_rect(a: [f64; 2], b: [f64; 2], min: [f64; 2], max: [f64; 2]) -> bool {
    let edges = [
        ([min[0], min[1]], [max[0], min[1]]),
        ([max[0], min[1]], [max[0], max[1]]),
        ([max[0], max[1]], [min[0], max[1]]),
        ([min[0], max[1]], [min[0], min[1]]),
    ];
    edges.iter().any(|(c, d)| segments_intersect(a, b, *c, *d))
}

fn orientation(a: [f64; 2], b: [f64; 2], c: [f64; 2]) -> f64 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}

fn segments_intersect(a: [f64; 2], b: [f64; 2], c: [f64; 2], d: [f64; 2]) -> bool {
    fn on_segment(a: [f64; 2], b: [f64; 2], p: [f64; 2]) -> bool {
        p[0] >= a[0].min(b[0]) - 1e-9
            && p[0] <= a[0].max(b[0]) + 1e-9
            && p[1] >= a[1].min(b[1]) - 1e-9
            && p[1] <= a[1].max(b[1]) + 1e-9
    }
    let (o1, o2, o3, o4) = (
        orientation(a, b, c),
        orientation(a, b, d),
        orientation(c, d, a),
        orientation(c, d, b),
    );
    if o1 * o2 < 0.0 && o3 * o4 < 0.0 {
        return true;
    }
    (o1.abs() < 1e-9 && on_segment(a, b, c))
        || (o2.abs() < 1e-9 && on_segment(a, b, d))
        || (o3.abs() < 1e-9 && on_segment(c, d, a))
        || (o4.abs() < 1e-9 && on_segment(c, d, b))
}

fn include_entity_bounds(
    entity: &DxfEntity,
    b: &mut (f64, f64, f64, f64),
) -> Result<(), PluginError> {
    let val = |code| {
        entity
            .pairs
            .iter()
            .find(|p| p.0 == code)
            .and_then(|p| p.1.parse::<f64>().ok())
    };
    let mut point = |x: f64, y: f64| {
        b.0 = b.0.min(x);
        b.1 = b.1.min(y);
        b.2 = b.2.max(x);
        b.3 = b.3.max(y);
    };
    match entity.kind.as_str() {
        "LINE" => {
            for (x, y) in [(10, 20), (11, 21)] {
                point(
                    val(x).ok_or_else(|| invalid("export", "DXF LINE has no x coordinate"))?,
                    val(y).ok_or_else(|| invalid("export", "DXF LINE has no y coordinate"))?,
                );
            }
        }
        "ARC" => {
            let cx = val(10).ok_or_else(|| invalid("export", "DXF ARC has no centre"))?;
            let cy = val(20).ok_or_else(|| invalid("export", "DXF ARC has no centre"))?;
            let r = val(40)
                .ok_or_else(|| invalid("export", "DXF ARC has no radius"))?
                .abs();
            let a0 = val(50).unwrap_or(0.0).to_radians();
            let a1 = val(51).unwrap_or(360.0).to_radians();
            let sweep = (a1 - a0).rem_euclid(std::f64::consts::TAU);
            let mut angles = vec![a0, a0 + sweep];
            for k in 0..4 {
                let a = k as f64 * std::f64::consts::FRAC_PI_2;
                if (a - a0).rem_euclid(std::f64::consts::TAU) <= sweep + 1e-10 {
                    angles.push(a);
                }
            }
            for a in angles {
                point(cx + r * a.cos(), cy + r * a.sin());
            }
        }
        "CIRCLE" => {
            let cx = val(10).ok_or_else(|| invalid("export", "DXF CIRCLE has no centre"))?;
            let cy = val(20).ok_or_else(|| invalid("export", "DXF CIRCLE has no centre"))?;
            let r = val(40)
                .ok_or_else(|| invalid("export", "DXF CIRCLE has no radius"))?
                .abs();
            point(cx - r, cy - r);
            point(cx + r, cy + r);
        }
        "LWPOLYLINE" => {
            let mut vertices: Vec<(f64, f64, f64)> = Vec::new();
            let mut i = 0;
            while i < entity.pairs.len() {
                if entity.pairs[i].0 == 10
                    && i + 1 < entity.pairs.len()
                    && entity.pairs[i + 1].0 == 20
                {
                    let x = entity.pairs[i].1.parse::<f64>().unwrap_or(0.0);
                    let y = entity.pairs[i + 1].1.parse::<f64>().unwrap_or(0.0);
                    let bulge = entity
                        .pairs
                        .get(i + 2)
                        .filter(|p| p.0 == 42)
                        .and_then(|p| p.1.parse::<f64>().ok())
                        .unwrap_or(0.0);
                    vertices.push((x, y, bulge));
                    point(x, y);
                    i += if bulge != 0.0 { 3 } else { 2 };
                } else {
                    i += 1;
                }
            }
            if vertices.len() > 1 {
                for j in 0..vertices.len() {
                    let (x0, y0, bulge) = vertices[j];
                    let (x1, y1, _) = vertices[(j + 1) % vertices.len()];
                    if bulge.abs() < 1e-12 {
                        continue;
                    }
                    let dx = x1 - x0;
                    let dy = y1 - y0;
                    let chord = (dx * dx + dy * dy).sqrt();
                    if chord < 1e-12 {
                        continue;
                    }
                    let radius = chord * (1.0 + bulge * bulge) / (4.0 * bulge.abs());
                    let offset = chord * (1.0 - bulge * bulge) / (4.0 * bulge);
                    let cx = (x0 + x1) / 2.0 - dy / chord * offset;
                    let cy = (y0 + y1) / 2.0 + dx / chord * offset;
                    point(cx - radius, cy - radius);
                    point(cx + radius, cy + radius);
                }
            }
        }
        other => {
            return Err(invalid(
                "export",
                format!("unsupported DXF section entity {other}"),
            ));
        }
    }
    Ok(())
}

fn flatten_dowel_islands(slices: &[SliceBody]) -> Result<Vec<DowelIsland>, PluginError> {
    let mut result = Vec::new();
    for (slice_index, slice) in slices.iter().enumerate() {
        for (island_index, island) in slice.islands.iter().enumerate() {
            result.push(DowelIsland {
                slice_index,
                slice_number: slice.slice_number,
                island_number: island_index + 1,
                names: island.names.clone(),
                profile: profile_segments(&island.profile)?,
            });
        }
    }
    Ok(result)
}

fn plan_dowels(
    islands: &[DowelIsland],
    slices: &[SliceBody],
    thickness: f64,
    hole_diameter: f64,
    model_center: [f64; 2],
) -> Result<DowelPlacement, PluginError> {
    let clearance = thickness + hole_diameter / 2.0;
    if islands.is_empty() {
        return Err(PluginError::Unsupported(
            "Could not capture disconnected section islands for dowel placement".into(),
        ));
    }
    let mut plans = Vec::new();
    let mut covered = vec![false; islands.len()];
    add_dowel_plan(model_center, islands, clearance, &mut plans, &mut covered);
    for (i, island) in islands.iter().enumerate() {
        if covered[i] {
            continue;
        }
        let profile = &island.profile;
        let target = [
            (profile.min_x + profile.max_x) / 2.0,
            (profile.min_y + profile.max_y) / 2.0,
        ];
        if let Some(center) =
            nearest_safe_center(profile, target, clearance, thickness, hole_diameter)
        {
            add_dowel_plan(center, islands, clearance, &mut plans, &mut covered);
        }
    }
    // At every layer transition, pair each island with a safe shared dowel
    // position on at least one island in the neighboring layer. This handles
    // cross-sections that split into or merge from several disconnected bodies.
    let mut unconnected = Vec::new();
    for layer in 0..slices.len().saturating_sub(1) {
        let left: Vec<usize> = islands
            .iter()
            .enumerate()
            .filter_map(|(i, p)| (p.slice_index == layer).then_some(i))
            .collect();
        let right: Vec<usize> = islands
            .iter()
            .enumerate()
            .filter_map(|(i, p)| (p.slice_index == layer + 1).then_some(i))
            .collect();
        let mut left_matched = vec![false; left.len()];
        let mut right_matched = vec![false; right.len()];
        for (li, &left_index) in left.iter().enumerate() {
            for (ri, &right_index) in right.iter().enumerate() {
                if plans.iter().any(|p| {
                    p.island_indices.contains(&left_index)
                        && p.island_indices.contains(&right_index)
                }) {
                    left_matched[li] = true;
                    right_matched[ri] = true;
                    continue;
                }
                if let Some(center) = nearest_common_safe_center(
                    &islands[left_index].profile,
                    &islands[right_index].profile,
                    model_center,
                    clearance,
                    thickness,
                    hole_diameter,
                ) {
                    add_dowel_plan(center, islands, clearance, &mut plans, &mut covered);
                    left_matched[li] = true;
                    right_matched[ri] = true;
                }
            }
        }
        for (i, matched) in left_matched.iter().enumerate() {
            if !matched {
                unconnected.push(left[i]);
            }
        }
        for (i, matched) in right_matched.iter().enumerate() {
            if !matched {
                unconnected.push(right[i]);
            }
        }
    }
    let mut insufficient = Vec::new();
    let minimum_center_spacing = hole_diameter + thickness;
    for i in 0..islands.len() {
        let existing: Vec<[f64; 2]> = plans
            .iter()
            .filter(|plan| plan.island_indices.contains(&i))
            .map(|plan| plan.center)
            .collect();
        if existing.len() < 2 {
            if let Some(center) = second_safe_center(
                &islands[i].profile,
                &existing,
                clearance,
                minimum_center_spacing,
                thickness,
                hole_diameter,
            ) {
                add_dowel_plan(center, islands, clearance, &mut plans, &mut covered);
            }
        }
        let hole_count = plans
            .iter()
            .filter(|plan| plan.island_indices.contains(&i))
            .count();
        if hole_count < 2 {
            insufficient.push(i);
        }
    }
    for (i, was_covered) in covered.iter().enumerate() {
        if !was_covered {
            unconnected.push(i);
        }
    }
    unconnected.sort_unstable();
    unconnected.dedup();
    Ok(DowelPlacement {
        plans,
        unconnected_islands: unconnected,
        insufficient_islands: insufficient,
    })
}

fn add_dowel_plan(
    center: [f64; 2],
    islands: &[DowelIsland],
    clearance: f64,
    plans: &mut Vec<DowelPlan>,
    covered: &mut [bool],
) {
    let indices: Vec<usize> = islands
        .iter()
        .enumerate()
        .filter_map(|(i, p)| profile_contains(&p.profile, center, clearance).then_some(i))
        .collect();
    for i in &indices {
        covered[*i] = true;
    }
    if !indices.is_empty()
        && !plans
            .iter()
            .any(|plan| distance2(plan.center, center) < 1e-8)
    {
        plans.push(DowelPlan {
            center,
            island_indices: indices,
        });
    }
}

fn nearest_common_safe_center(
    a: &SliceProfile,
    b: &SliceProfile,
    target: [f64; 2],
    clearance: f64,
    thickness: f64,
    hole_diameter: f64,
) -> Option<[f64; 2]> {
    let min_x = a.min_x.max(b.min_x);
    let max_x = a.max_x.min(b.max_x);
    let min_y = a.min_y.max(b.min_y);
    let max_y = a.max_y.min(b.max_y);
    if min_x >= max_x || min_y >= max_y {
        return None;
    }
    let mut step = (thickness.min(hole_diameter) / 4.0).max(0.25);
    let (nx, ny) = loop {
        let nx = ((max_x - min_x) / step).ceil() as usize + 1;
        let ny = ((max_y - min_y) / step).ceil() as usize + 1;
        if nx.saturating_mul(ny) <= 30000 {
            break (nx, ny);
        }
        step *= 1.5;
    };
    let mut best: Option<(f64, [f64; 2])> = None;
    for iy in 0..ny {
        for ix in 0..nx {
            let p = [min_x + ix as f64 * step, min_y + iy as f64 * step];
            if profile_contains(a, p, clearance) && profile_contains(b, p, clearance) {
                let score = distance2(p, target);
                if best.as_ref().is_none_or(|(s, _)| score < *s) {
                    best = Some((score, p));
                }
            }
        }
    }
    best.map(|(_, p)| p)
}

fn nearest_safe_center(
    profile: &SliceProfile,
    target: [f64; 2],
    clearance: f64,
    thickness: f64,
    hole_diameter: f64,
) -> Option<[f64; 2]> {
    let mut step = (thickness.min(hole_diameter) / 4.0).max(0.25);
    let (nx, ny) = loop {
        let nx = ((profile.max_x - profile.min_x) / step).ceil() as usize + 1;
        let ny = ((profile.max_y - profile.min_y) / step).ceil() as usize + 1;
        if nx.saturating_mul(ny) <= 30000 {
            break (nx, ny);
        }
        step *= 1.5;
    };
    let mut best: Option<(f64, [f64; 2])> = None;
    for iy in 0..ny {
        for ix in 0..nx {
            let p = [
                profile.min_x + ix as f64 * step,
                profile.min_y + iy as f64 * step,
            ];
            if !profile_contains(profile, p, clearance) {
                continue;
            }
            let distance = distance2(p, target);
            if best.as_ref().is_none_or(|(score, _)| distance < *score) {
                best = Some((distance, p));
            }
        }
    }
    best.map(|(_, p)| p)
}

fn second_safe_center(
    profile: &SliceProfile,
    existing: &[[f64; 2]],
    clearance: f64,
    min_spacing: f64,
    thickness: f64,
    hole_diameter: f64,
) -> Option<[f64; 2]> {
    let mut step = (thickness.min(hole_diameter) / 4.0).max(0.25);
    let (nx, ny) = loop {
        let nx = ((profile.max_x - profile.min_x) / step).ceil() as usize + 1;
        let ny = ((profile.max_y - profile.min_y) / step).ceil() as usize + 1;
        if nx.saturating_mul(ny) <= 30000 {
            break (nx, ny);
        }
        step *= 1.5;
    };
    let min_spacing2 = min_spacing * min_spacing;
    let mut best: Option<(f64, [f64; 2])> = None;
    for iy in 0..ny {
        for ix in 0..nx {
            let p = [
                profile.min_x + ix as f64 * step,
                profile.min_y + iy as f64 * step,
            ];
            if !profile_contains(profile, p, clearance) {
                continue;
            }
            let nearest = existing
                .iter()
                .map(|center| distance2(p, *center))
                .fold(f64::INFINITY, f64::min);
            if nearest + 1e-8 < min_spacing2 {
                continue;
            }
            if best.as_ref().is_none_or(|(score, _)| nearest > *score) {
                best = Some((nearest, p));
            }
        }
    }
    best.map(|(_, p)| p)
}

fn island_labels(indices: &[usize], islands: &[DowelIsland]) -> Vec<String> {
    indices
        .iter()
        .filter_map(|i| islands.get(*i))
        .map(|island| {
            format!(
                "slice {} island {}",
                island.slice_number, island.island_number
            )
        })
        .collect()
}

fn dowel_warning(placement: &DowelPlacement, islands: &[DowelIsland]) -> String {
    let mut notes = Vec::new();
    if !placement.unconnected_islands.is_empty() {
        notes.push(format!(
            "No safe shared dowel position between neighboring slices for {}",
            island_labels(&placement.unconnected_islands, islands).join(", ")
        ));
    }
    if !placement.insufficient_islands.is_empty() {
        notes.push(format!(
            "Fewer than two well-spaced dowel holes fit in {}",
            island_labels(&placement.insufficient_islands, islands).join(", ")
        ));
    }
    if notes.is_empty() {
        String::new()
    } else {
        format!(
            "{}. Those islands were kept and highlighted red in preview.",
            notes.join(". ")
        )
    }
}

fn unconnected_slice_numbers(unconnected: &[usize], islands: &[DowelIsland]) -> Vec<usize> {
    let mut result: Vec<usize> = unconnected
        .iter()
        .filter_map(|i| islands.get(*i).map(|island| island.slice_number))
        .collect();
    result.sort_unstable();
    result.dedup();
    result
}

fn boundary_segments<'a>(
    entities: impl IntoIterator<Item = &'a DxfEntity>,
) -> Result<Vec<BoundarySegment>, PluginError> {
    let mut segments = Vec::new();
    for entity in entities {
        let val = |code| {
            entity
                .pairs
                .iter()
                .find(|p| p.0 == code)
                .and_then(|p| p.1.parse::<f64>().ok())
        };
        match entity.kind.as_str() {
            "LINE" => segments.push(BoundarySegment {
                a: [val(10).unwrap_or(0.0), val(20).unwrap_or(0.0)],
                b: [val(11).unwrap_or(0.0), val(21).unwrap_or(0.0)],
            }),
            "LWPOLYLINE" => {
                let mut pts = Vec::new();
                let mut i = 0;
                while i < entity.pairs.len() {
                    if entity.pairs[i].0 == 10
                        && i + 1 < entity.pairs.len()
                        && entity.pairs[i + 1].0 == 20
                    {
                        pts.push([
                            entity.pairs[i].1.parse().unwrap_or(0.0),
                            entity.pairs[i + 1].1.parse().unwrap_or(0.0),
                        ]);
                        i += 2;
                    } else {
                        i += 1;
                    }
                }
                for pair in pts.windows(2) {
                    segments.push(BoundarySegment {
                        a: pair[0],
                        b: pair[1],
                    });
                }
                if entity
                    .pairs
                    .iter()
                    .any(|p| p.0 == 70 && p.1.parse::<i32>().unwrap_or(0) & 1 == 1)
                    && pts.len() > 2
                {
                    segments.push(BoundarySegment {
                        a: *pts.last().unwrap(),
                        b: pts[0],
                    });
                }
            }
            "CIRCLE" | "ARC" => {
                let cx = val(10).unwrap_or(0.0);
                let cy = val(20).unwrap_or(0.0);
                let r = val(40).unwrap_or(0.0).abs();
                let start = if entity.kind == "ARC" {
                    val(50).unwrap_or(0.0)
                } else {
                    0.0
                };
                let end = if entity.kind == "ARC" {
                    val(51).unwrap_or(360.0)
                } else {
                    360.0
                };
                let sweep = if entity.kind == "CIRCLE" {
                    360.0
                } else {
                    (end - start).rem_euclid(360.0)
                };
                let n = ((sweep / 5.0).ceil() as usize).max(1);
                let mut last = None;
                for i in 0..=n {
                    let a = (start + sweep * i as f64 / n as f64).to_radians();
                    let now = [cx + r * a.cos(), cy + r * a.sin()];
                    if let Some(prev) = last {
                        segments.push(BoundarySegment { a: prev, b: now });
                    }
                    last = Some(now);
                }
            }
            other => {
                return Err(PluginError::Unsupported(format!(
                    "Dowel placement does not support DXF entity {other}"
                )));
            }
        }
    }
    Ok(segments)
}

fn profile_segments(part: &DxfPart) -> Result<SliceProfile, PluginError> {
    let segments = boundary_segments(&part.entities)?;
    if segments.is_empty() {
        return Err(PluginError::Unsupported(
            "Slice outline contains no usable boundary geometry".into(),
        ));
    }
    Ok(SliceProfile {
        segments,
        min_x: part.min_x,
        min_y: part.min_y,
        max_x: part.max_x,
        max_y: part.max_y,
    })
}

fn profile_contains(profile: &SliceProfile, p: [f64; 2], clearance: f64) -> bool {
    if p[0] < profile.min_x + clearance
        || p[0] > profile.max_x - clearance
        || p[1] < profile.min_y + clearance
        || p[1] > profile.max_y - clearance
    {
        return false;
    }
    let mut inside = false;
    let mut distance = f64::INFINITY;
    for s in &profile.segments {
        let (x1, y1) = (s.a[0], s.a[1]);
        let (x2, y2) = (s.b[0], s.b[1]);
        if (y1 > p[1]) != (y2 > p[1]) && p[0] < (x2 - x1) * (p[1] - y1) / (y2 - y1) + x1 {
            inside = !inside;
        }
        let dx = x2 - x1;
        let dy = y2 - y1;
        let t = (((p[0] - x1) * dx + (p[1] - y1) * dy) / (dx * dx + dy * dy).max(1e-20))
            .clamp(0.0, 1.0);
        distance =
            distance.min(((p[0] - x1 - dx * t).powi(2) + (p[1] - y1 - dy * t).powi(2)).sqrt());
    }
    inside && distance + 1e-6 >= clearance
}

fn cut_dowel_holes(
    plans: &[DowelPlan],
    islands: &[DowelIsland],
    normal: [f64; 3],
    axes: ([f64; 3], [f64; 3]),
    axis_low: f64,
    axis_high: f64,
    diameter: f64,
    sketches: &mut Vec<String>,
    generated_features: &mut Vec<String>,
) -> Result<(), PluginError> {
    for (n, plan) in plans.iter().enumerate() {
        if plan.island_indices.is_empty() {
            continue;
        }
        let start = axis_low - 1.0;
        let end = axis_high + 1.0;
        let origin = [normal[0] * start, normal[1] * start, normal[2] * start];
        let name = format!("Dowel Hole {:03}", n + 1);
        run_json(
            "sketch.create",
            json!({"plane":{"origin":origin,"x_dir":axes.0,"y_dir":axes.1},"name":name}),
        )?;
        if let Err(error) = run_json(
            "sketch.circle.center",
            json!({"sketch":name,"center":plan.center,"diameter":diameter}),
        ) {
            let _ = commands::run("sketch.cancel", "{}");
            return Err(error);
        }
        let mut seen = std::collections::HashSet::new();
        let targets: Vec<String> = plan
            .island_indices
            .iter()
            .flat_map(|i| islands[*i].names.clone())
            .filter(|name| seen.insert(name.clone()))
            .collect();
        let cut_name = format!("Dowel Hole Cut {:03}", n + 1);
        if let Err(error) = run_json(
            "solid.extrude",
            json!({"sketch":name,"profiles":"all","distance":end-start,"direction":"positive","operation":"cut","targets":targets,"name":cut_name}),
        ) {
            let _ = commands::run("sketch.cancel", "{}");
            return Err(error);
        }
        // Extrude commits and closes the sketch. Cancelling here fails because
        // SolidCraft no longer has an active sketch to cancel.
        sketches.push(name);
        generated_features.push(cut_name);
    }
    Ok(())
}

fn pack_parts(
    mut parts: Vec<DxfPart>,
    width: f64,
    height: f64,
    margin: f64,
    gap: f64,
) -> Result<Vec<PackSheet>, PluginError> {
    parts.sort_by(|a, b| {
        part_height(b)
            .total_cmp(&part_height(a))
            .then_with(|| part_width(b).total_cmp(&part_width(a)))
    });
    let mut sheets: Vec<PackSheet> = Vec::new();
    for part in parts {
        let w = part_width(&part);
        let h = part_height(&part);
        if (w > width && h > width) || (w > height && h > height) {
            return Err(invalid(
                "sheet_width_mm",
                format!(
                    "slice {} is larger than the usable stock area, even rotated 90 degrees",
                    part.slice
                ),
            ));
        }
        let mut placed = None;
        for sheet in &mut sheets {
            if let Some(p) = try_place(sheet, &part, width, height, margin, gap) {
                placed = Some(p);
                break;
            }
        }
        if placed.is_none() {
            let mut sheet = PackSheet::default();
            placed = try_place(&mut sheet, &part, width, height, margin, gap);
            if placed.is_none() {
                return Err(invalid(
                    "sheet_width_mm",
                    format!("slice {} does not fit on stock sheet", part.slice),
                ));
            }
            sheets.push(sheet);
        }
        let _ = placed;
    }
    Ok(sheets)
}

fn part_width(p: &DxfPart) -> f64 {
    p.max_x - p.min_x
}
fn part_height(p: &DxfPart) -> f64 {
    p.max_y - p.min_y
}

fn try_place(
    sheet: &mut PackSheet,
    part: &DxfPart,
    width: f64,
    height: f64,
    margin: f64,
    gap: f64,
) -> Option<Placement> {
    let usable_w = width;
    let usable_h = height;
    let mut orientations = vec![(false, part_width(part), part_height(part))];
    if (part_width(part) - part_height(part)).abs() > 1e-9 {
        orientations.push((true, part_height(part), part_width(part)));
    }
    orientations.sort_by(|a, b| a.2.total_cmp(&b.2));
    for (x, y, row_h, new_row) in [
        (sheet.row_x, sheet.row_y, sheet.row_h, false),
        (
            0.0,
            sheet.row_y + sheet.row_h + if sheet.row_h > 0.0 { gap } else { 0.0 },
            0.0,
            true,
        ),
    ] {
        for (rotate, w, h) in &orientations {
            if x + w + if x > 0.0 { gap } else { 0.0 } <= usable_w + 1e-9
                && y + h <= usable_h + 1e-9
            {
                let px = margin + x + if x > 0.0 { gap } else { 0.0 };
                let py = margin + y;
                let p = Placement {
                    part: part.clone(),
                    x: px,
                    y: py,
                    rotate: *rotate,
                };
                sheet.placements.push(p.clone());
                sheet.row_x = x + w + if x > 0.0 { gap } else { 0.0 };
                sheet.row_y = y;
                sheet.row_h = if new_row { *h } else { row_h.max(*h) };
                return Some(p);
            }
        }
    }
    None
}

struct NestingShape {
    edges: Vec<BoundarySegment>,
    min: [f64; 2],
    max: [f64; 2],
}

fn nesting_outline(part: &DxfPart) -> Vec<BoundarySegment> {
    let mut exterior = part
        .entities
        .iter()
        .filter(|entity| entity.layer == "OUTLINE");
    let mut edges = boundary_segments(
        exterior
            .clone()
            .filter(|entity| matches!(entity.kind.as_str(), "LINE" | "LWPOLYLINE")),
    )
    .unwrap_or_default();
    let bounds = [
        [part.min_x, part.min_y],
        [part.max_x, part.min_y],
        [part.max_x, part.max_y],
        [part.min_x, part.max_y],
    ];
    let rectangle = || {
        (0..4)
            .map(|i| BoundarySegment {
                a: bounds[i],
                b: bounds[(i + 1) % 4],
            })
            .collect()
    };
    if !(3..=72).contains(&edges.len())
        || exterior.any(|entity| !matches!(entity.kind.as_str(), "LINE" | "LWPOLYLINE"))
        // A part with a guide label outside its outline has expanded bounds.
        || [part.min_x, part.max_x].into_iter().any(|x| {
            !edges.iter().flat_map(|edge| [edge.a, edge.b]).any(|point| (point[0] - x).abs() <= 1e-8)
        })
        || [part.min_y, part.max_y].into_iter().any(|y| {
            !edges.iter().flat_map(|edge| [edge.a, edge.b]).any(|point| (point[1] - y).abs() <= 1e-8)
        })
    {
        return rectangle();
    }
    let first = edges.pop().unwrap();
    let start = first.a;
    let mut end = first.b;
    let mut ordered = vec![first];
    while distance2(start, end) > 1e-12 {
        let Some(i) = edges
            .iter()
            .position(|edge| distance2(edge.a, end) <= 1e-12 || distance2(edge.b, end) <= 1e-12)
        else {
            return rectangle();
        };
        let edge = edges.swap_remove(i);
        let next = if distance2(edge.a, end) <= 1e-12 {
            edge.b
        } else {
            edge.a
        };
        ordered.push(BoundarySegment { a: end, b: next });
        end = next;
    }
    if !edges.is_empty() {
        return rectangle();
    }
    ordered.last_mut().unwrap().b = start;
    ordered
}

fn placed_shape(p: &Placement, outline: &[BoundarySegment]) -> NestingShape {
    let point = |v| placement_point(p, v);
    let (w, h) = placement_size(&p.part, p.rotate);
    NestingShape {
        edges: outline
            .iter()
            .map(|edge| BoundarySegment {
                a: point(edge.a),
                b: point(edge.b),
            })
            .collect(),
        min: [p.x, p.y],
        max: [p.x + w, p.y + h],
    }
}

fn placement_size(part: &DxfPart, rotate: bool) -> (f64, f64) {
    if rotate {
        (part_height(part), part_width(part))
    } else {
        (part_width(part), part_height(part))
    }
}

fn placement_point(p: &Placement, [x, y]: [f64; 2]) -> [f64; 2] {
    if p.rotate {
        [p.x + (p.part.max_y - y), p.y + (x - p.part.min_x)]
    } else {
        [p.x + (x - p.part.min_x), p.y + (y - p.part.min_y)]
    }
}

fn point_segment_distance2(p: [f64; 2], edge: &BoundarySegment) -> f64 {
    let [dx, dy] = [edge.b[0] - edge.a[0], edge.b[1] - edge.a[1]];
    let t = (((p[0] - edge.a[0]) * dx + (p[1] - edge.a[1]) * dy) / (dx * dx + dy * dy).max(1e-20))
        .clamp(0.0, 1.0);
    distance2(p, [edge.a[0] + t * dx, edge.a[1] + t * dy])
}

fn shapes_clear(a: &NestingShape, b: &NestingShape, gap: f64, budget: &mut usize) -> Option<bool> {
    let gap = gap + 1e-5;
    if (0..2).any(|axis| a.min[axis] >= b.max[axis] + gap || b.min[axis] >= a.max[axis] + gap) {
        return Some(true);
    }
    let contains = |edges: &[BoundarySegment], p: [f64; 2]| {
        edges.iter().fold(false, |inside, edge| {
            let [x1, y1] = edge.a;
            let [x2, y2] = edge.b;
            inside ^ ((y1 > p[1]) != (y2 > p[1]) && p[0] < (x2 - x1) * (p[1] - y1) / (y2 - y1) + x1)
        })
    };
    let gap2 = gap * gap;
    for left in &a.edges {
        for right in &b.edges {
            *budget = budget.checked_sub(1)?;
            if segments_intersect(left.a, left.b, right.a, right.b)
                || point_segment_distance2(left.a, right) < gap2
                || point_segment_distance2(left.b, right) < gap2
                || point_segment_distance2(right.a, left) < gap2
                || point_segment_distance2(right.b, left) < gap2
            {
                return Some(false);
            }
        }
    }
    Some(!contains(&a.edges, b.edges[0].a) && !contains(&b.edges, a.edges[0].a))
}

fn contour_placement(
    part: &DxfPart,
    sheet: &PackSheet,
    width: f64,
    height: f64,
    margin: f64,
    gap: f64,
    budget: &mut usize,
) -> Option<Placement> {
    let outline = nesting_outline(part);
    let occupied: Vec<_> = sheet
        .placements
        .iter()
        .map(|p| placed_shape(p, &nesting_outline(&p.part)))
        .collect();
    let mut candidate = Placement {
        part: part.clone(),
        x: margin,
        y: margin,
        rotate: false,
    };
    for rotate in [false, true] {
        candidate.rotate = rotate;
        let (w, h) = placement_size(part, rotate);
        let (available_x, available_y) = (width - w, height - h);
        if available_x < 0.0 || available_y < 0.0 {
            continue;
        }
        let offset = gap + 0.01;
        let mut positions = Vec::new();
        for row in 0..=8 {
            for col in 0..=8 {
                positions.push([
                    margin + available_x * col as f64 / 8.0,
                    margin + available_y * row as f64 / 8.0,
                ]);
            }
        }
        for shape in occupied.iter().take(24) {
            positions.extend([
                [shape.max[0] + offset, shape.min[1]],
                [shape.min[0], shape.max[1] + offset],
                [shape.min[0] + offset, shape.min[1] + offset],
                [shape.min[0] - offset, shape.min[1] - offset],
            ]);
        }
        positions.sort_by(|a, b| a[1].total_cmp(&b[1]).then_with(|| a[0].total_cmp(&b[0])));
        positions.dedup();
        'positions: for [x, y] in positions {
            if x < margin || y < margin || x > margin + available_x || y > margin + available_y {
                continue;
            }
            candidate.x = x;
            candidate.y = y;
            let shape = placed_shape(&candidate, &outline);
            for other in &occupied {
                *budget = budget.checked_sub(1)?;
                if !shapes_clear(&shape, other, gap, budget)? {
                    continue 'positions;
                }
            }
            return Some(candidate);
        }
    }
    None
}

fn compact_sheets(sheets: &mut Vec<PackSheet>, width: f64, height: f64, margin: f64, gap: f64) {
    // Limit geometric work independently of the host-call budget. Keep the
    // last fully packed layout if a trailing sheet cannot be emptied.
    let mut budget = 300_000usize;
    while let Some((last, earlier)) = sheets
        .split_last()
        .filter(|(_, earlier)| !earlier.is_empty())
    {
        let mut trial = earlier.to_vec();
        for placement in &last.placements {
            let found = trial.iter_mut().any(|sheet| {
                let Some(candidate) = contour_placement(
                    &placement.part,
                    sheet,
                    width,
                    height,
                    margin,
                    gap,
                    &mut budget,
                ) else {
                    return false;
                };
                sheet.placements.push(candidate);
                true
            });
            if !found {
                return;
            }
        }
        *sheets = trial;
    }
}

fn parts_count(sheets: &[PackSheet]) -> usize {
    sheets.iter().map(|s| s.placements.len()).sum()
}

fn transformed_pairs(entity: &DxfEntity, p: &Placement) -> Vec<(i32, String)> {
    let mut pairs = entity.pairs.clone();
    let mut i = 0;
    while i + 1 < pairs.len() {
        let code = pairs[i].0;
        if matches!(code, 10 | 11) && pairs[i + 1].0 == code + 10 {
            if let (Ok(x), Ok(y)) = (pairs[i].1.parse::<f64>(), pairs[i + 1].1.parse::<f64>()) {
                let [x, y] = placement_point(p, [x, y]);
                pairs[i].1 = x.to_string();
                pairs[i + 1].1 = y.to_string();
            }
            i += 2;
            continue;
        }
        if p.rotate && matches!(code, 50 | 51) {
            if let Ok(a) = pairs[i].1.parse::<f64>() {
                pairs[i].1 = (a + 90.0).rem_euclid(360.0).to_string();
            }
        }
        i += 1;
    }
    if p.rotate && entity.kind == "TEXT" {
        pairs.push((50, "90".into()));
    }
    pairs
}

fn append_entity(
    out: &mut String,
    entity: &DxfEntity,
    placement: &Placement,
    paper_layout: Option<(&str, &str, &str)>,
    next_handle: &mut u32,
) {
    out.push_str("0\n");
    out.push_str(&entity.kind);
    out.push('\n');
    if let Some((handle, owner, layout)) = paper_layout {
        out.push_str(&format!(
            "5\n{handle}\n330\n{owner}\n100\nAcDbEntity\n67\n1\n410\n{layout}\n8\n{}\n",
            entity.layer
        ));
        *next_handle += 1;
        match entity.kind.as_str() {
            "LINE" => out.push_str("100\nAcDbLine\n"),
            "ARC" | "CIRCLE" => out.push_str("100\nAcDbCircle\n"),
            "LWPOLYLINE" => out.push_str("100\nAcDbPolyline\n"),
            _ => {}
        }
    } else {
        out.push_str(&format!("8\n{}\n", entity.layer));
    }
    let pairs = transformed_pairs(entity, placement);
    let mut arc_subclass = false;
    for (code, value) in pairs {
        if paper_layout.is_some() && code == 8 {
            continue;
        }
        if paper_layout.is_some() && entity.kind == "ARC" && code == 50 && !arc_subclass {
            out.push_str("100\nAcDbArc\n");
            arc_subclass = true;
        }
        out.push_str(&format!("{code}\n{value}\n"));
    }
    if paper_layout.is_some() && entity.kind == "ARC" && !arc_subclass {
        out.push_str("100\nAcDbArc\n");
    }
}

fn part_material_area(part: &DxfPart) -> Option<f64> {
    let area = |layer| -> Option<f64> {
        let entities = || part.entities.iter().filter(|entity| entity.layer == layer);
        let mut area = 0.0;
        for circle in entities().filter(|entity| entity.kind == "CIRCLE") {
            let radius = circle
                .pairs
                .iter()
                .find(|pair| pair.0 == 40)?
                .1
                .parse::<f64>()
                .ok()?;
            area += std::f64::consts::PI * radius * radius;
        }
        let mut edges =
            boundary_segments(entities().filter(|entity| entity.kind != "CIRCLE")).ok()?;
        let same_point =
            |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).abs() <= 1e-5 && (a[1] - b[1]).abs() <= 1e-5;
        while let Some(edge) = edges.pop() {
            let origin = edge.a;
            let mut end = edge.b;
            let mut twice_area = 0.0;
            while !same_point(end, origin) {
                let index = edges
                    .iter()
                    .position(|next| same_point(next.a, end) || same_point(next.b, end))?;
                let next = edges.swap_remove(index);
                let next_end = if same_point(next.a, end) {
                    next.b
                } else {
                    next.a
                };
                twice_area += (end[0] - origin[0]) * (next_end[1] - origin[1])
                    - (end[1] - origin[1]) * (next_end[0] - origin[0]);
                end = next_end;
            }
            area += twice_area.abs() / 2.0;
        }
        area.is_finite().then_some(area)
    };
    let material = area("OUTLINE")? - area("HOLES")?;
    (material > 0.0).then_some(material)
}

fn utilization_percent(part_area: Option<f64>, stock_area: f64) -> Option<f64> {
    part_area.map(|area| 100.0 * (area / stock_area))
}

fn utilization_label(percent: Option<f64>) -> String {
    percent.map_or_else(
        || "UTILIZATION UNAVAILABLE".into(),
        |value| format!("{value:.1}% MATERIAL UTILIZATION"),
    )
}

#[derive(Clone, Copy)]
enum SheetDxfContent {
    All,
    Cut,
    Guides,
}

fn single_sheet_dxf(
    sheet: &PackSheet,
    sheet_number: usize,
    sheet_count: usize,
    percent: Option<f64>,
    content: SheetDxfContent,
) -> String {
    let mut out = String::from(
        "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n0\nSECTION\n2\nTABLES\n0\nTABLE\n2\nLAYER\n70\n3\n0\nLAYER\n2\nOUTLINE\n70\n0\n62\n1\n6\nCONTINUOUS\n0\nLAYER\n2\nHOLES\n70\n0\n62\n5\n6\nCONTINUOUS\n0\nLAYER\n2\nGUIDE\n70\n0\n62\n3\n6\nCONTINUOUS\n0\nENDTAB\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n",
    );
    if !matches!(content, SheetDxfContent::Cut) {
        out.push_str(&format!(
        "0\nTEXT\n8\nGUIDE\n10\n5\n20\n5\n40\n4\n1\nSHEET {sheet_number} OF {sheet_count} - {}\n",
        utilization_label(percent)
    ));
    }
    let mut handle = 0x100u32;
    for placement in &sheet.placements {
        for entity in &placement.part.entities {
            let guide = entity.layer == "GUIDE";
            if match content {
                SheetDxfContent::All => true,
                SheetDxfContent::Cut => !guide,
                SheetDxfContent::Guides => guide,
            } {
                append_entity(&mut out, entity, placement, None, &mut handle);
            }
        }
    }
    out.push_str("0\nENDSEC\n0\nEOF\n");
    out
}

fn create_nested_sheet_layout(
    sheets: &[PackSheet],
    sheet_usage: &[Option<f64>],
    stock_area: f64,
    sheet_width: f64,
    min: [f64; 3],
    max: [f64; 3],
) -> Result<Value, PluginError> {
    let tree = run_json("component.list", json!({"compact":true}))?;
    let used_names = tree["components"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|component| component["name"].as_str())
        .collect::<std::collections::HashSet<_>>();
    let name = (1..)
        .map(|number| {
            if number == 1 {
                "Nested Sheet DXF".to_string()
            } else {
                format!("Nested Sheet DXF ({number})")
            }
        })
        .find(|name| !used_names.contains(name.as_str()))
        .unwrap();
    let component = run_json("component.create", json!({"name":name,"activate":false}))?;
    let component_id = component
        .get("component")
        .and_then(Value::as_u64)
        .ok_or_else(|| {
            invalid(
                "create_editable_layout",
                "SolidCraft did not identify the new sheet component",
            )
        })?;

    // Each sketch keeps the DXF's local 1:1 coordinates. Its plane is placed
    // beside the model, with the sheets laid out side by side.
    let gap = 20.0;
    let mut features = Vec::new();
    let mut layouts = Vec::with_capacity(sheets.len());
    for (index, sheet) in sheets.iter().enumerate() {
        let number = index + 1;
        let origin = [
            max[0] + gap + index as f64 * (sheet_width + gap),
            min[1],
            min[2],
        ];
        let percent = utilization_percent(sheet_usage[index], stock_area);
        let mut names = Vec::with_capacity(2);
        for (role, content) in [
            ("Cut", SheetDxfContent::Cut),
            ("Guides", SheetDxfContent::Guides),
        ] {
            let name = format!("Sheet {number:03} {role}");
            let sketch = run_json(
                "sketch.create",
                json!({
                    "name":name,
                    "plane":{"origin":origin,"x_dir":[1,0,0],"y_dir":[0,1,0]},
                }),
            )?;
            let actual_name = sketch["name"].as_str().unwrap_or(&name);
            let dxf = single_sheet_dxf(sheet, number, sheets.len(), percent, content);
            run_json(
                "sketch.insert_dxf",
                json!({"text":dxf,"fixed":false,"group":false}),
            )?;
            run_json("sketch.finish", json!({}))?;
            let id = sketch["sketch"].as_u64().ok_or_else(|| {
                invalid(
                    "create_editable_layout",
                    format!("SolidCraft did not identify {actual_name}"),
                )
            })?;
            features.push(id);
            names.push(actual_name.to_string());
        }
        layouts.push(json!({"sheet":number,"cut_sketch":names[0],"guide_sketch":names[1]}));
    }
    run_json(
        "component.move_features",
        json!({"features":features,"component":component_id}),
    )?;
    run_json(
        "browser.visibility",
        json!({"items":features,"visible":true}),
    )?;
    Ok(json!({"component":component["name"],"component_id":component_id,"sheets":layouts}))
}

fn multi_layout_dxf(
    sheets: &[PackSheet],
    paper_w: f64,
    paper_h: f64,
    direction1: [f64; 3],
    direction2: Option<[f64; 3]>,
    second_enabled: bool,
    sheet_usage: &[Option<f64>],
) -> Vec<u8> {
    let mut out = String::from(
        "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1015\n9\n$INSUNITS\n70\n4\n9\n$TILEMODE\n70\n1\n0\nENDSEC\n",
    );
    let sheet_pitch = paper_w + 20.0;
    let guide_x = (sheets.len() as f64) * sheet_pitch + 10.0;
    out.push_str("0\nSECTION\n2\nTABLES\n0\nTABLE\n2\nLAYER\n70\n3\n0\nLAYER\n2\nOUTLINE\n70\n0\n62\n1\n6\nCONTINUOUS\n0\nLAYER\n2\nHOLES\n70\n0\n62\n5\n6\nCONTINUOUS\n0\nLAYER\n2\nGUIDE\n70\n0\n62\n3\n6\nCONTINUOUS\n0\nENDTAB\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n");
    for (i, sheet) in sheets.iter().enumerate() {
        let offset = i as f64 * sheet_pitch;
        out.push_str(&format!("0\nLINE\n8\nGUIDE\n10\n{offset}\n20\n0\n11\n{}\n21\n0\n0\nLINE\n8\nGUIDE\n10\n{}\n20\n0\n11\n{}\n21\n{paper_h}\n0\nLINE\n8\nGUIDE\n10\n{}\n20\n{paper_h}\n11\n{offset}\n21\n{paper_h}\n0\nLINE\n8\nGUIDE\n10\n{offset}\n20\n{paper_h}\n11\n{offset}\n21\n0\n",offset+paper_w,offset+paper_w,offset+paper_w,offset+paper_w));
        let mut dummy_handle = 0u32;
        for placement in &sheet.placements {
            for entity in &placement.part.entities {
                let mut shifted = placement.clone();
                shifted.x += offset;
                append_entity(&mut out, entity, &shifted, None, &mut dummy_handle);
            }
        }
    }
    out.push_str(&format!(
        "0\nTEXT\n8\nGUIDE\n10\n{guide_x}\n20\n{paper_h}\n40\n5\n1\nSHEET TO MODEL GUIDE\n"
    ));
    if parts_max_slice(sheets, 'A') > 0 {
        out.push_str(&format!("0\nTEXT\n8\nGUIDE\n10\n{guide_x}\n20\n{}\n40\n4\n1\nBUILD +A [{:.2},{:.2},{:.2}]: A-1 TO A-{}\n",paper_h-8.0,direction1[0],direction1[1],direction1[2],parts_max_slice(sheets,'A')));
    }
    if second_enabled {
        if let Some(axis) = direction2 {
            out.push_str(&format!("0\nTEXT\n8\nGUIDE\n10\n{guide_x}\n20\n{}\n40\n4\n1\nBUILD +B [{:.2},{:.2},{:.2}]: B-1 TO B-{}\n",paper_h-16.0,axis[0],axis[1],axis[2],parts_max_slice(sheets,'B')));
        }
    }
    for (i, sheet) in sheets.iter().enumerate() {
        let labels = sheet
            .placements
            .iter()
            .map(|p| p.part.label.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        out.push_str(&format!(
            "0\nTEXT\n8\nGUIDE\n10\n{guide_x}\n20\n{}\n40\n3\n1\nSHEET {} ({}): {}\n",
            paper_h - 24.0 - 6.0 * i as f64,
            i + 1,
            utilization_label(utilization_percent(sheet_usage[i], paper_w * paper_h)),
            labels
        ));
    }
    out.push_str("0\nENDSEC\n0\nEOF\n");
    out.into_bytes()
}

fn parts_max_slice(sheets: &[PackSheet], set: char) -> usize {
    sheets
        .iter()
        .flat_map(|sheet| sheet.placements.iter())
        .filter_map(|placement| {
            let label = placement.part.label.strip_prefix(&format!("{set}-"))?;
            label.split('.').next()?.parse::<usize>().ok()
        })
        .max()
        .unwrap_or(0)
}

fn zip_store(files: &[(String, Vec<u8>)]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for (name, data) in files {
        let name = name.as_bytes();
        let offset = out.len() as u32;
        let crc = crc32(data);
        push_u32(&mut out, 0x04034b50);
        push_u16(&mut out, 20);
        push_u16(&mut out, 0);
        push_u16(&mut out, 0);
        push_u16(&mut out, 0);
        push_u16(&mut out, 0);
        push_u32(&mut out, crc);
        push_u32(&mut out, data.len() as u32);
        push_u32(&mut out, data.len() as u32);
        push_u16(&mut out, name.len() as u16);
        push_u16(&mut out, 0);
        out.extend_from_slice(name);
        out.extend_from_slice(data);
        push_u32(&mut central, 0x02014b50);
        push_u16(&mut central, 20);
        push_u16(&mut central, 20);
        push_u16(&mut central, 0);
        push_u16(&mut central, 0);
        push_u16(&mut central, 0);
        push_u16(&mut central, 0);
        push_u32(&mut central, crc);
        push_u32(&mut central, data.len() as u32);
        push_u32(&mut central, data.len() as u32);
        push_u16(&mut central, name.len() as u16);
        push_u16(&mut central, 0);
        push_u16(&mut central, 0);
        push_u16(&mut central, 0);
        push_u16(&mut central, 0);
        push_u32(&mut central, 0);
        push_u32(&mut central, offset);
        central.extend_from_slice(name);
    }
    let central_offset = out.len() as u32;
    let central_size = central.len() as u32;
    out.extend_from_slice(&central);
    push_u32(&mut out, 0x06054b50);
    push_u16(&mut out, 0);
    push_u16(&mut out, 0);
    push_u16(&mut out, files.len() as u16);
    push_u16(&mut out, files.len() as u16);
    push_u32(&mut out, central_size);
    push_u32(&mut out, central_offset);
    push_u16(&mut out, 0);
    out
}

fn push_u16(out: &mut Vec<u8>, value: u16) {
    out.extend_from_slice(&value.to_le_bytes());
}
fn push_u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}
fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = !0u32;
    for byte in bytes {
        crc ^= *byte as u32;
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xedb88320u32 & (0u32.wrapping_sub(crc & 1)));
        }
    }
    !crc
}

fn run_json(command: &str, args: Value) -> Result<Value, PluginError> {
    let reply = commands::run(command, &args.to_string())?;
    serde_json::from_str(&reply).map_err(|e| {
        invalid(
            "solidcraft",
            format!("{command} returned invalid JSON: {e}"),
        )
    })
}

fn bbox(body: &Value) -> Result<([f64; 3], [f64; 3]), PluginError> {
    let box_value = body
        .get("bbox")
        .ok_or_else(|| invalid("body", "body has no bounding box"))?;
    let min = vec3(
        box_value
            .get("min")
            .ok_or_else(|| invalid("body", "bounding box has no minimum"))?,
    )?;
    let max = vec3(
        box_value
            .get("max")
            .ok_or_else(|| invalid("body", "bounding box has no maximum"))?,
    )?;
    Ok((min, max))
}

fn is_mesh_body(body: &Value) -> bool {
    body.get("measured_by").and_then(Value::as_str) == Some("mesh")
        || body
            .get("face_types")
            .and_then(|types| types.get("mesh"))
            .and_then(Value::as_u64)
            .is_some_and(|count| count > 0)
}

fn vec3(value: &Value) -> Result<[f64; 3], PluginError> {
    let a = value
        .as_array()
        .ok_or_else(|| invalid("direction", "expected three coordinates"))?;
    if a.len() != 3 {
        return Err(invalid("direction", "expected three coordinates"));
    }
    Ok([
        a[0].as_f64()
            .ok_or_else(|| invalid("direction", "invalid coordinate"))?,
        a[1].as_f64()
            .ok_or_else(|| invalid("direction", "invalid coordinate"))?,
        a[2].as_f64()
            .ok_or_else(|| invalid("direction", "invalid coordinate"))?,
    ])
}

fn projected_bounds(min: [f64; 3], max: [f64; 3], axis: [f64; 3]) -> (f64, f64) {
    let mut low = f64::INFINITY;
    let mut high = f64::NEG_INFINITY;
    for mask in 0..8 {
        let p = [
            if mask & 1 == 0 { min[0] } else { max[0] },
            if mask & 2 == 0 { min[1] } else { max[1] },
            if mask & 4 == 0 { min[2] } else { max[2] },
        ];
        let d = p[0] * axis[0] + p[1] * axis[1] + p[2] * axis[2];
        low = low.min(d);
        high = high.max(d);
    }
    (low, high)
}

fn plane_axes(normal: [f64; 3], rotation_z_deg: f64) -> ([f64; 3], [f64; 3]) {
    let (sz, cz) = rotation_z_deg.to_radians().sin_cos();
    let before_z = [
        cz * normal[0] + sz * normal[1],
        -sz * normal[0] + cz * normal[1],
        normal[2],
    ];
    let reference = if before_z[2].abs() < 0.9 {
        [0.0, 0.0, 1.0]
    } else {
        [1.0, 0.0, 0.0]
    };
    let x = normalize_unchecked(cross(reference, before_z));
    let y = normalize_unchecked(cross(before_z, x));
    let rotate_z = |axis: [f64; 3]| {
        [
            cz * axis[0] - sz * axis[1],
            sz * axis[0] + cz * axis[1],
            axis[2],
        ]
    };
    (rotate_z(x), rotate_z(y))
}

fn slice_direction(params: &Value) -> Result<[f64; 3], PluginError> {
    euler_direction(params, "rotation_x_deg", "rotation_y_deg", "rotation_z_deg")
}

fn slice_direction_2(params: &Value) -> Result<[f64; 3], PluginError> {
    euler_direction(
        params,
        "set2_rotation_x_deg",
        "set2_rotation_y_deg",
        "set2_rotation_z_deg",
    )
}

fn euler_direction(params: &Value, x: &str, y: &str, z: &str) -> Result<[f64; 3], PluginError> {
    let rx = number(
        params,
        x,
        if x == "set2_rotation_x_deg" {
            90.0
        } else {
            0.0
        },
    )?
    .to_radians();
    let ry = number(params, y, 0.0)?.to_radians();
    let rz = number(params, z, if z == "rotation_z_deg" { 90.0 } else { 0.0 })?.to_radians();
    let (sx, cx) = rx.sin_cos();
    let (sy, cy) = ry.sin_cos();
    let (sz, cz) = rz.sin_cos();
    // Apply world-axis Euler rotations X, then Y, then Z to the world Z vector.
    let after_x = [0.0, -sx, cx];
    let after_y = [sy * after_x[2], after_x[1], cy * after_x[2]];
    Ok(normalize_unchecked([
        cz * after_y[0] - sz * after_y[1],
        sz * after_y[0] + cz * after_y[1],
        after_y[2],
    ]))
}

fn normalize_unchecked(v: [f64; 3]) -> [f64; 3] {
    let length = dot(v, v).sqrt();
    [v[0] / length, v[1] / length, v[2] / length]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn evenly_from(first: f64, pitch: f64, count: usize) -> Vec<f64> {
    (0..count).map(|i| first + pitch * i as f64).collect()
}

fn number(params: &Value, field: &str, default: f64) -> Result<f64, PluginError> {
    let value = params.get(field).and_then(Value::as_f64).unwrap_or(default);
    if !value.is_finite() {
        return Err(invalid(field, "must be finite"));
    }
    Ok(value)
}

fn positive(params: &Value, field: &str, default: f64) -> Result<f64, PluginError> {
    let value = number(params, field, default)?;
    if value <= 0.0 {
        return Err(invalid(field, "must be greater than zero"));
    }
    Ok(value)
}

fn nonnegative(params: &Value, field: &str, default: f64) -> Result<f64, PluginError> {
    let value = number(params, field, default)?;
    if value < 0.0 {
        return Err(invalid(field, "must be zero or greater"));
    }
    Ok(value)
}

fn integer(params: &Value, field: &str, default: usize) -> Result<usize, PluginError> {
    match params.get(field) {
        None | Some(Value::Null) => Ok(default),
        Some(value) => value
            .as_u64()
            .map(|n| n as usize)
            .ok_or_else(|| invalid(field, "must be a positive integer")),
    }
}

fn safe_prefix(value: &str) -> String {
    let cleaned: String = value
        .chars()
        .take(40)
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .collect();
    let trimmed = cleaned.trim_matches('-');
    if trimmed.is_empty() {
        "slice".into()
    } else {
        trimmed.into()
    }
}

fn invalid(field: &str, reason: impl ToString) -> PluginError {
    PluginError::InvalidInput(FieldFailure {
        field: field.into(),
        reason: reason.to_string(),
    })
}

export!(Plugin);

#[cfg(test)]
mod nesting_tests {
    use super::*;

    fn triangle(slice: usize, points: [[f64; 2]; 3]) -> DxfPart {
        let mut pairs = vec![(70, "1".into())];
        for [x, y] in points {
            pairs.extend([(10, x.to_string()), (20, y.to_string())]);
        }
        DxfPart {
            slice,
            label: format!("A-{slice}"),
            entities: vec![DxfEntity {
                kind: "LWPOLYLINE".into(),
                layer: "OUTLINE".into(),
                pairs,
            }],
            min_x: 0.0,
            min_y: 0.0,
            max_x: 100.0,
            max_y: 100.0,
        }
    }

    #[test]
    fn assembly_overlap_respects_holes_and_part_ids() {
        let outer = triangle(1, [[0.0, 0.0], [100.0, 0.0], [0.0, 100.0]]);
        let mut hollow = outer.clone();
        let mut hole = circle_entity([20.0, 20.0], 10.0);
        hole.layer = "HOLES".into();
        hollow.entities.push(hole);
        let inside_hole = triangle(3, [[19.0, 19.0], [21.0, 19.0], [20.0, 21.0]]);
        let edge_contact = triangle(3, [[100.0, 100.0], [100.0, 0.0], [0.0, 100.0]]);
        let outline = profile_segments(&outer).unwrap();
        assert!(profiles_overlap(&outline, &outline));
        assert!(!profiles_overlap(
            &outline,
            &profile_segments(&edge_contact).unwrap()
        ));

        let layer = |slice_number, parts: Vec<DxfPart>| SliceBody {
            slice_number,
            offset_mm: 0.0,
            plane_offset_mm: 0.0,
            profile: None,
            islands: parts
                .into_iter()
                .map(|profile| SliceIsland {
                    names: Vec::new(),
                    profile,
                })
                .collect(),
            body_names: Vec::new(),
        };
        let slices = [layer(1, vec![hollow]), layer(3, vec![outer, inside_hole])];
        assert_eq!(unsupported_assembly_islands(&slices), ["A-3.2"]);
    }

    #[test]
    fn complementary_contours_share_a_sheet_only_with_clearance() {
        let parts = vec![
            triangle(1, [[0.0, 0.0], [100.0, 0.0], [0.0, 100.0]]),
            triangle(2, [[100.0, 100.0], [100.0, 0.0], [0.0, 100.0]]),
        ];
        for (size, expected_sheets) in [(110.0, 1), (100.0, 2)] {
            let mut sheets = pack_parts(parts.clone(), size, size, 5.0, 1.0).unwrap();
            assert_eq!(sheets.len(), 2);
            compact_sheets(&mut sheets, size, size, 5.0, 1.0);
            assert_eq!(sheets.len(), expected_sheets);
            assert_eq!(parts_count(&sheets), 2);
        }
    }
}

#[cfg(test)]
mod label_tests {
    use super::*;

    #[test]
    fn interior_search_finds_space_off_center_in_a_concave_part() {
        let vertices = [
            [0.0, 0.0],
            [30.0, 0.0],
            [30.0, 40.0],
            [70.0, 40.0],
            [70.0, 0.0],
            [100.0, 0.0],
            [100.0, 60.0],
            [0.0, 60.0],
        ];
        let profile = SliceProfile {
            segments: (0..vertices.len())
                .map(|i| BoundarySegment {
                    a: vertices[i],
                    b: vertices[(i + 1) % vertices.len()],
                })
                .collect(),
            min_x: 0.0,
            min_y: 0.0,
            max_x: 100.0,
            max_y: 60.0,
        };
        assert!(!label_fits(
            "A-1.1",
            [50.0, 30.0],
            MIN_LABEL_HEIGHT,
            &profile
        ));
        let (center, height) = interior_label("A-1.1", &profile).unwrap();
        assert!(label_fits("A-1.1", center, height, &profile));
    }

    #[test]
    fn label_search_avoids_circular_holes() {
        let mut outline = circle_entity([0.0, 0.0], 80.0);
        outline.layer = "OUTLINE".into();
        let part = DxfPart {
            slice: 1,
            label: "A-12".into(),
            entities: vec![outline, circle_entity([0.0, 0.0], 10.0)],
            min_x: -40.0,
            min_y: -40.0,
            max_x: 40.0,
            max_y: 40.0,
        };
        let profile = profile_segments(&part).unwrap();
        assert!(!label_fits(
            &part.label,
            [0.0, 0.0],
            MIN_LABEL_HEIGHT,
            &profile
        ));
        let (center, height) = interior_label(&part.label, &profile).unwrap();
        assert!(label_fits(&part.label, center, height, &profile));
    }
}
