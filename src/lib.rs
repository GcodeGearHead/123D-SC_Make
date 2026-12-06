//! First-pass stacked-slice exporter.
//!
//! It asks SolidCraft to section the selected solid or mesh with exact plane
//! intersections, exports each temporary sketch as millimetre DXF, then
//! writes one DXF per non-empty slice into the install-approved `exports`
//! folder. Temporary sketches are cancelled after export, leaving the model
//! unchanged.

wit_bindgen::generate!({ path: "wit", world: "command-dialog-plugin" });

use craft::plugin::{commands, files};
use craft::plugin::types::{FieldFailure, PluginError};
use exports::craft::plugin::entry::Guest;
use serde_json::{json, Value};

#[derive(Clone)]
struct DxfEntity { kind: String, pairs: Vec<(i32, String)> }

#[derive(Clone)]
struct DxfPart { slice: usize, entities: Vec<DxfEntity>, min_x: f64, min_y: f64, max_x: f64, max_y: f64 }

#[derive(Clone)]
struct BoundarySegment { a: [f64; 2], b: [f64; 2] }

#[derive(Clone)]
struct SliceProfile { segments: Vec<BoundarySegment>, min_x: f64, min_y: f64, max_x: f64, max_y: f64 }

struct DowelPlan { center: [f64; 2], slice_indices: Vec<usize> }
struct DowelPlacement { plans: Vec<DowelPlan>, unconnected: Vec<usize> }

#[derive(Clone)]
struct Placement { part: DxfPart, x: f64, y: f64, rotate: bool }

#[derive(Default)]
struct PackSheet { placements: Vec<Placement>, row_x: f64, row_y: f64, row_h: f64 }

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
        if entry != "stack" { return Ok("{}".into()); }
        let Ok(values) = serde_json::from_str::<Value>(&values) else { return Ok("{}".into()); };
        let mut patches = serde_json::Map::new();
        patches.insert("spacing_auto_reference_mm".into(), json!({"visible": false}));
        patches.insert("set2_spacing_auto_reference_mm".into(), json!({"visible": false}));
        let second_enabled = values.get("set2_enabled").and_then(Value::as_bool).unwrap_or(false);
        for key in ["set2_distribution", "set2_slice_count", "set2_spacing_mm", "set2_rotation_x_deg", "set2_rotation_y_deg", "set2_rotation_z_deg", "set2_spacing_auto_reference_mm"] {
            patches.insert(key.into(), json!({"visible": second_enabled}));
        }
        let dowels_enabled = !second_enabled && values.get("connect_slices").and_then(Value::as_bool).unwrap_or(false);
        patches.insert("connect_slices".into(), json!({"visible": !second_enabled}));
        patches.insert("rod_diameter_mm".into(), json!({"visible": dowels_enabled, "hint": if dowels_enabled { "Preview keeps every slice; unreachable slices are red and their numbers appear in the warning." } else { "" }}));
        patches.insert("kerf_mm".into(), json!({"visible": dowels_enabled}));
        let Some(thickness) = values.get("material_thickness_mm").and_then(Value::as_f64).filter(|v| v.is_finite() && *v > 0.0) else { return Ok(Value::Object(patches).to_string()); };
        let body_name = values.get("body").and_then(Value::as_str).filter(|s| !s.trim().is_empty());
        for key in if second_enabled { vec!["spacing_mm", "set2_spacing_mm"] } else { vec!["spacing_mm"] } {
            if values.get(key).and_then(Value::as_f64).is_some_and(|spacing| spacing < thickness) {
                patches.insert(key.into(), json!({"value": thickness}));
            }
        }
        let Ok(design) = run_json("document.inspect", json!({
            "bodies": true, "measure": true, "timeline": false
        })) else { return Ok(Value::Object(patches).to_string()); };
        let Some(bodies) = design.get("bodies").and_then(Value::as_array) else { return Ok(Value::Object(patches).to_string()); };
        let body = if let Some(name) = body_name {
            bodies.iter().find(|b| b.get("name").and_then(Value::as_str) == Some(name))
        } else if bodies.len() == 1 { bodies.first() } else { None };
        let Some(body) = body else { return Ok(Value::Object(patches).to_string()); };
        let Ok((min, max)) = bbox(body) else { return Ok(Value::Object(patches).to_string()); };
        let direction1 = euler_direction(&values, "rotation_x_deg", "rotation_y_deg", "rotation_z_deg")?;
        let (low1, high1) = projected_bounds(min, max, direction1);
        let max1 = ((high1 - low1) / thickness).floor().max(0.0) as usize;
        update_auto_spacing(&mut patches, &values, "spacing_mm", "spacing_auto_reference_mm", "slice_count", high1-low1, thickness);
        patches.insert("slice_count".into(), json!({"hint": format!("Maximum possible: {max1} slices")}));
        if second_enabled {
            let direction2 = euler_direction(&values, "set2_rotation_x_deg", "set2_rotation_y_deg", "set2_rotation_z_deg")?;
            let (low2, high2) = projected_bounds(min, max, direction2);
            let max2 = ((high2 - low2) / thickness).floor().max(0.0) as usize;
            update_auto_spacing(&mut patches, &values, "set2_spacing_mm", "set2_spacing_auto_reference_mm", "set2_slice_count", high2-low2, thickness);
            patches.insert("set2_slice_count".into(), json!({"hint": format!("Maximum possible: {max2} slices")}));
        }
        Ok(Value::Object(patches).to_string())
    }
}

fn update_auto_spacing(patches: &mut serde_json::Map<String, Value>, values: &Value, spacing_key: &str, reference_key: &str, count_key: &str, extent: f64, thickness: f64) {
    let spacing = values.get(spacing_key).and_then(Value::as_f64).unwrap_or(3.0);
    let reference = values.get(reference_key).and_then(Value::as_f64).unwrap_or(-1.0);
    let initial_default = 3.0_f64.max(thickness);
    let automatic = (reference >= 0.0 && (spacing-reference).abs() <= 1e-8)
        || (reference == -1.0 && (spacing-initial_default).abs() <= 1e-8);
    if automatic {
        let count = values.get(count_key).and_then(Value::as_u64).unwrap_or(20).max(1) as f64;
        let next = (extent / count).max(thickness);
        patches.insert(spacing_key.into(), json!({"value": next}));
        patches.insert(reference_key.into(), json!({"value": next, "visible": false}));
    } else {
        if spacing < thickness { patches.insert(spacing_key.into(), json!({"value": thickness})); }
        patches.insert(reference_key.into(), json!({"value": -2, "visible": false}));
    }
}

#[derive(Clone)]
struct SliceBody { names: Vec<String>, profile: Option<DxfPart> }

fn run_stack(params: &Value) -> Result<String, PluginError> {
    let mut created = Vec::new();
    let result = run_stack_work(params, &mut created);
    if result.is_err() && !created.is_empty() { let _ = delete_bodies(&created); }
    result
}

fn run_stack_work(params: &Value, created: &mut Vec<String>) -> Result<String, PluginError> {
    let preview = run_json("plugin.preview", json!({}))?
        .get("preview").and_then(Value::as_bool).unwrap_or(false);
    let thickness = positive(params, "material_thickness_mm", 3.0)?;
    let second_enabled = params.get("set2_enabled").and_then(Value::as_bool).unwrap_or(false);
    let connect_slices = !second_enabled && params.get("connect_slices").and_then(Value::as_bool).unwrap_or(false);
    let rod_diameter = if connect_slices { positive(params, "rod_diameter_mm", 3.0)? } else { 3.0 };
    let kerf = if connect_slices { nonnegative(params, "kerf_mm", 0.05)? } else { 0.0 };
    let hole_diameter = rod_diameter - kerf;
    if connect_slices && hole_diameter <= 0.0 { return Err(invalid("kerf_mm", "kerf must be smaller than the dowel diameter")); }
    let direction1 = slice_direction(params)?;
    let direction2 = if second_enabled { Some(slice_direction_2(params)?) } else { None };
    let prefix = safe_prefix(params.get("file_prefix").and_then(Value::as_str).unwrap_or("slice"));

    let design = run_json("document.inspect", json!({"bodies": true, "measure": true, "timeline": false}))?;
    let bodies = design.get("bodies").and_then(Value::as_array)
        .ok_or_else(|| invalid("body", "SolidCraft did not return body bounds"))?;
    let requested_body = params.get("body").and_then(Value::as_str).filter(|s| !s.trim().is_empty());
    let body = if let Some(name) = requested_body {
        bodies.iter().find(|b| b.get("name").and_then(Value::as_str) == Some(name))
            .ok_or_else(|| invalid("body", format!("body `{name}` was not found")))?
    } else if bodies.len() == 1 { &bodies[0] }
    else { return Err(invalid("body", "enter the body name; this design has more than one body")); };
    let body_name = body.get("name").and_then(Value::as_str).ok_or_else(|| invalid("body", "body has no name"))?;
    let (min, max) = bbox(body)?;
    let slice_center = [(min[0]+max[0])/2.0,(min[1]+max[1])/2.0,(min[2]+max[2])/2.0];
    let (slice_axis_low,slice_axis_high)=projected_bounds(min,max,direction1);
    let (positions1, effective1) = slice_positions(params, min, max, direction1, "distribution", "spacing_mm", "slice_count", thickness)?;
    let (positions2, effective2) = if let Some(direction2) = direction2 {
        let (positions, effective) = slice_positions(params, min, max, direction2, "set2_distribution", "set2_spacing_mm", "set2_slice_count", thickness)?;
        (positions, effective)
    } else { (Vec::new(), None) };
    let axes1 = plane_axes(direction1);
    let axes2 = direction2.map(plane_axes).unwrap_or_else(|| plane_axes(direction1));
    let mut sketches = Vec::new();
    let mut generated_features = Vec::new();
    let capture_profiles = !preview || connect_slices;
    let set1 = create_slice_set(body_name, 1, direction1, axes1, &positions1, thickness, capture_profiles, created, &mut sketches, &mut generated_features)?;
    let set2 = if let Some(direction2) = direction2 { create_slice_set(body_name, 2, direction2, axes2, &positions2, thickness, capture_profiles, created, &mut sketches, &mut generated_features)? } else { Vec::new() };
    if set1.is_empty() || (second_enabled && set2.is_empty()) { return Err(PluginError::Unsupported("a requested slice set produced no closed solid profiles".into())); }
    let dowel_center=[dot(slice_center,axes1.0),dot(slice_center,axes1.1)];
    let dowel_placement = if connect_slices { plan_dowels(&set1, thickness, hole_diameter, dowel_center)? } else { DowelPlacement{plans:Vec::new(),unconnected:Vec::new()} };
    if connect_slices { cut_dowel_holes(&dowel_placement.plans, &set1, direction1, axes1, slice_axis_low, slice_axis_high, hole_diameter, &mut sketches, &mut generated_features)?; }
    let disconnected_names: Vec<String> = dowel_placement.unconnected.iter().filter_map(|i|set1.get(*i)).flat_map(|s|s.names.clone()).collect();
    if preview && !disconnected_names.is_empty(){run_json("appearance.assign",json!({"bodies":disconnected_names,"color":"#ff3030","name":"Unconnected slice"}))?;}

    if preview {
        run_json("browser.visibility", json!({"visible": false, "items": [body_name]}))?;
        if !sketches.is_empty() { run_json("browser.visibility", json!({"visible": false, "items": sketches}))?; }
        commands::run("view.fit", "{}")?;
        return Ok(json!({"preview": true, "body": body_name, "slice_sets": [set1.len(), set2.len()], "dowel_holes": dowel_placement.plans.len(), "dowel_diameter_mm": if connect_slices {Some(rod_diameter)} else {None}, "kerf_mm": if connect_slices {Some(kerf)} else {None}, "unconnected_slices": dowel_placement.unconnected.iter().map(|i|i+1).collect::<Vec<_>>(), "warning": dowel_warning(&dowel_placement.unconnected)}).to_string());
    }

    let requested_sheet_width = positive(params, "sheet_width_mm", 400.0)?.max(400.0);
    let requested_sheet_height = positive(params, "sheet_height_mm", 400.0)?.max(400.0);
    let margin = nonnegative(params, "sheet_margin_mm", 5.0)?;
    let part_spacing = nonnegative(params, "part_spacing_mm", 1.0)?;
    let export_mode = params.get("export_mode").and_then(Value::as_str).unwrap_or("individual");
    if !matches!(export_mode, "individual" | "multi_layout" | "zip") { return Err(invalid("export_mode", "choose individual, multi_layout, or zip")); }
    let usable_width = requested_sheet_width - 2.0 * margin;
    let usable_height = requested_sheet_height - 2.0 * margin;
    if usable_width <= 0.0 || usable_height <= 0.0 { return Err(invalid("sheet_margin_mm", "the sheet margins leave no usable stock area")); }

    let mut parts = Vec::new();
    let mut skipped = 0usize;
    for (index, slice) in set1.iter().chain(set2.iter()).enumerate() {
        let Some(mut part) = slice.profile.clone() else { return Err(PluginError::Unsupported(format!("Section geometry for slice {} was not captured", index+1))); };
        part.slice = index + 1;
        if part.entities.is_empty() { skipped += 1; continue; }
        if connect_slices && index < set1.len() {
            for plan in &dowel_placement.plans { if plan.slice_indices.contains(&index) { part.entities.push(circle_entity(plan.center, hole_diameter)); } }
            let mut bounds=(f64::INFINITY,f64::INFINITY,f64::NEG_INFINITY,f64::NEG_INFINITY);
            for entity in &part.entities { include_entity_bounds(entity,&mut bounds)?; }
            part.min_x=bounds.0;part.min_y=bounds.1;part.max_x=bounds.2;part.max_y=bounds.3;
        }
        parts.push(part);
    }
    if parts.is_empty() { return Err(PluginError::Unsupported("no non-empty section profiles were found".into())); }
    // Keep at least one full slice on a sheet in its authored orientation,
    // with the requested edge margin on both sides.
    let min_slice_width = parts.iter().map(part_width).fold(0.0_f64,f64::max) + 2.0*margin;
    let min_slice_height = parts.iter().map(part_height).fold(0.0_f64,f64::max) + 2.0*margin;
    let sheet_width = requested_sheet_width.max(min_slice_width).max(400.0);
    let sheet_height = requested_sheet_height.max(min_slice_height).max(400.0);
    let usable_width = sheet_width - 2.0*margin;
    let usable_height = sheet_height - 2.0*margin;
    let sheets = pack_parts(parts, usable_width, usable_height, margin, part_spacing)?;
    let outputs = match export_mode {
        "individual" => sheets.iter().enumerate().map(|(i,s)| (format!("{prefix}-sheet-{:03}.dxf",i+1), single_sheet_dxf(s))).collect::<Vec<_>>(),
        "zip" => { let files=sheets.iter().enumerate().map(|(i,s)|(format!("{prefix}-sheet-{:03}.dxf",i+1),single_sheet_dxf(s))).collect::<Vec<_>>(); vec![(format!("{prefix}.zip"),zip_store(&files))] },
        "multi_layout" => vec![(format!("{prefix}-all-sheets.dxf"),multi_layout_dxf(&sheets,sheet_width,sheet_height))],
        _ => unreachable!(),
    };
    for (name, bytes) in &outputs { files::write_file("exports", name, bytes.as_slice())?; }
    let component_name = "Stacked Slice Output";
    run_json("component.create",json!({"name":component_name,"activate":false}))?;
    let mut features = generated_features;
    features.extend(sketches.iter().cloned());
    if !features.is_empty() {
        run_json("component.move_features",json!({"features":features,"component":component_name}))?;
    }
    created.clear();
    Ok(json!({
        "body": body_name, "directions": [direction1, direction2], "distributions": [params.get("distribution"), if second_enabled { params.get("set2_distribution") } else { None }],
        "effective_spacing_mm": [effective1,effective2], "material_thickness_mm": thickness,
        "slice_sets": [positions1.len(),positions2.len()],
        "dowel_diameter_mm": if connect_slices { Some(rod_diameter) } else { None }, "kerf_mm": if connect_slices { Some(kerf) } else { None }, "dowel_holes": dowel_placement.plans.len(),
        "unconnected_slices": dowel_placement.unconnected.iter().map(|i|i+1).collect::<Vec<_>>(), "warning": dowel_warning(&dowel_placement.unconnected),
        "sections_written": parts_count(&sheets), "sheets": sheets.len(), "sheet_size_mm": [sheet_width,sheet_height], "component": component_name, "export_mode": export_mode,
        "empty_sections_skipped": skipped, "files": outputs.iter().map(|(name,_)| name).collect::<Vec<_>>(),
        "output": "independent cross-section slices nested on user-sized stock sheets"
    }).to_string())
}

fn slice_positions(params: &Value, min: [f64;3], max: [f64;3], direction: [f64;3], distribution_key: &str, spacing_key: &str, count_key: &str, thickness: f64) -> Result<(Vec<f64>,Option<f64>),PluginError> {
    let (low,high)=projected_bounds(min,max,direction); let extent=high-low;
    if !extent.is_finite() || extent < thickness { return Err(invalid("material_thickness_mm",format!("the model is shorter than one full material layer along {distribution_key}"))); }
    match params.get(distribution_key).and_then(Value::as_str).unwrap_or("spacing") {
        "spacing" => { let spacing=positive(params,spacing_key,3.0)?.max(thickness); let n=((extent-thickness)/spacing).floor() as usize+1; let occupied=thickness+spacing*n.saturating_sub(1) as f64; let first=low+(extent-occupied)/2.0+thickness/2.0; Ok((evenly_from(first,spacing,n),Some(spacing))) }
        "count" => { let requested=integer(params,count_key,20)?; if requested==0{return Err(invalid(count_key,"choose at least one slice"));} let fit=(extent/thickness).floor().max(1.0) as usize; let n=requested.min(fit); if n==1{Ok((vec![(low+high)/2.0],None))}else{let pitch=(extent-thickness)/(n-1) as f64;Ok((evenly_from(low+thickness/2.0,pitch,n),Some(pitch)))} }
        _ => Err(invalid(distribution_key,"choose `spacing` or `count`")),
    }
}

fn create_slice_set(source: &str, set: usize, normal: [f64;3], axes: ([f64;3],[f64;3]), positions: &[f64], thickness: f64, capture: bool, created: &mut Vec<String>, sketches: &mut Vec<String>, generated_features: &mut Vec<String>) -> Result<Vec<SliceBody>,PluginError> {
    let mut slices=Vec::new();
    for (i,offset) in positions.iter().enumerate() {
        let name=format!("Stack Set {set} Slice {:03}",i+1);
        let Some((bodies,profile))=create_slice(source,normal,axes,*offset,thickness,&name,capture,i+1,created,sketches,generated_features)? else{continue};
        slices.push(SliceBody{names:bodies,profile});
    }
    Ok(slices)
}

fn create_slice(source:&str,normal:[f64;3],axes:([f64;3],[f64;3]),offset:f64,thickness:f64,name:&str,capture:bool,index:usize,created:&mut Vec<String>,sketches:&mut Vec<String>,generated_features:&mut Vec<String>)->Result<Option<(Vec<String>,Option<DxfPart>)>,PluginError>{
    let origin=[normal[0]*offset,normal[1]*offset,normal[2]*offset];
    let profile=format!("{name} Profile");
    run_json("sketch.create",json!({"plane":{"origin":origin,"x_dir":axes.0,"y_dir":axes.1},"name":profile}))?;
    let fitted=match run_json("sketch.fit_curves_to_section",json!({"body":source})){Ok(v)=>v,Err(e) if is_empty_section_error(&e)=>{let _=commands::run("sketch.cancel","{}");return Ok(None)},Err(e)=>{let _=commands::run("sketch.cancel","{}");return Err(e)}};
    if fitted.pointer("/created/curves").and_then(Value::as_array).map(Vec::len).unwrap_or(0)==0 { let _=commands::run("sketch.cancel","{}"); return Ok(None); }
    if let Err(e)=repair_section_profile(&profile) { let _=commands::run("sketch.cancel","{}"); return Err(e); }
    let section = if capture { match sketch_profile_part(&profile,index) { Ok(part)=>Some(part),Err(e)=>{let _=commands::run("sketch.cancel","{}");return Err(e)} } } else { None };
    let extruded=match run_json("solid.extrude",json!({"sketch":profile,"profiles":"all","distance":thickness,"direction":"symmetric","operation":"new","name":name,"body_name":name})){Ok(v)=>v,Err(e)=>{let _=commands::run("sketch.cancel","{}");return Err(e)}};
    let mut body_names:Vec<String>=extruded.get("created_bodies").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect();
    if body_names.is_empty(){body_names.push(name.to_string());}
    created.extend(body_names.iter().cloned());
    sketches.push(profile);
    generated_features.push(name.to_string());
    Ok(Some((body_names,section)))
}

fn is_empty_section_error(error: &PluginError) -> bool {
    let message = match error {
        PluginError::CommandFailed(failure) => format!("{} {}", failure.command, failure.reason),
        PluginError::InvalidInput(failure) | PluginError::InvalidManifest(failure) => format!("{} {}", failure.field, failure.reason),
        PluginError::Unsupported(message) | PluginError::PermissionDenied(message) | PluginError::LimitExceeded(message) | PluginError::Trap(message) => message.clone(),
        PluginError::Cancelled => return false,
    };
    let message = message.to_ascii_lowercase();
    message.contains("projects to nothing") || message.contains("project to nothing")
}

// Section fitting can leave tiny endpoint gaps on mesh-derived contours. Join
// only mutually-nearest open endpoints within 0.2 mm; larger gaps are kept as
// errors so unrelated contours are never silently bridged.
fn repair_section_profile(sketch: &str) -> Result<(), PluginError> {
    let _=run_json("sketch.loose_ends.tie",json!({"sketch":sketch}));
    let loose=run_json("sketch.loose_ends",json!({"sketch":sketch}))?;
    let open=loose.get("open").and_then(Value::as_array).cloned().unwrap_or_default();
    if open.is_empty(){return Ok(());}
    let detail=run_json("sketch.inspect",json!({"sketch":sketch}))?;
    let points=detail.get("points").and_then(Value::as_array).cloned().unwrap_or_default();
    let mut ends=Vec::new();
    for endpoint in &open {
        let Some(id)=endpoint.get("point").and_then(Value::as_str) else{continue};
        if let Some(position)=points.iter().find(|p|p.get("id").and_then(Value::as_str)==Some(id)).and_then(point_xy){
            ends.push((id.to_string(),position));
        }
    }
    let mut partners=vec![None;ends.len()];
    for i in 0..ends.len(){
        let mut closest=(f64::INFINITY,None);
        for j in 0..ends.len(){if i==j{continue;}let d=distance2(ends[i].1,ends[j].1);if d<closest.0{closest=(d,Some(j));}}
        if closest.0<=0.2*0.2{partners[i]=closest.1;}
    }
    for i in 0..ends.len(){
        let Some(j)=partners[i] else{continue};
        if j<=i||partners[j]!=Some(i){continue;}
        // Point ids are already scoped by the `sketch` argument. Passing them
        // as `{sketch, point}` operands makes the host interpret each point as
        // geometry to project, which it rejects when the source is this sketch.
        run_json("sketch.constraint.coincident",json!({"sketch":sketch,"a":ends[i].0,"b":ends[j].0}))?;
    }
    let remaining=run_json("sketch.loose_ends",json!({"sketch":sketch}))?;
    let still_open=remaining.get("open").and_then(Value::as_array).map(Vec::len).unwrap_or(0);
    if still_open>0{return Err(PluginError::Unsupported(format!("Section profile `{sketch}` still has {still_open} open endpoints after joining endpoint pairs within 0.2 mm; no extrusion was made")));}
    Ok(())
}

fn point_xy(point:&Value)->Option<[f64;2]>{
    for key in ["position","coordinates","at","xy"]{
        if let Some(a)=point.get(key).and_then(Value::as_array){if a.len()>=2{if let(Some(x),Some(y))=(a[0].as_f64(),a[1].as_f64()){return Some([x,y]);}}}
        if let Some(o)=point.get(key){if let(Some(x),Some(y))=(o.get("x").and_then(Value::as_f64),o.get("y").and_then(Value::as_f64)){return Some([x,y]);}}
    }
    if let(Some(x),Some(y))=(point.get("x").and_then(Value::as_f64),point.get("y").and_then(Value::as_f64)){return Some([x,y]);}
    None
}

fn distance2(a:[f64;2],b:[f64;2])->f64{(a[0]-b[0]).powi(2)+(a[1]-b[1]).powi(2)}

fn delete_bodies(names:&[String])->Result<(),PluginError>{
    let mut unique=std::collections::HashSet::new();let items:Vec<Value>=names.iter().filter(|n|unique.insert((*n).clone())).map(|name|json!({"type":"body","name":name})).collect();
    if items.is_empty(){return Ok(());}run_json("selection.delete",json!({"items":items})).map(|_|())
}

fn sketch_profile_part(sketch:&str,slice:usize)->Result<DxfPart,PluginError>{
    let detail=run_json("sketch.inspect",json!({"sketch":sketch}))?;
    let mut ids=std::collections::HashSet::new();
    for profile in detail.get("profiles").and_then(Value::as_array).into_iter().flatten(){
        if let Some(curves)=profile.get("curves"){collect_curve_ids(curves,&mut ids);}
        if let Some(holes)=profile.get("holes"){collect_curve_ids(holes,&mut ids);}
    }
    let curves=detail.get("curves").and_then(Value::as_array).ok_or_else(||invalid("section","SolidCraft returned no sketch curves"))?;
    let mut entities=Vec::new();
    for curve in curves{
        if curve.get("construction").and_then(Value::as_bool).unwrap_or(false){continue;}
        if curve.get("id").and_then(Value::as_str).is_some_and(|id|ids.contains(id)){
            entities.push(sketch_curve_entity(curve)?);
        }
    }
    let mut bounds=(f64::INFINITY,f64::INFINITY,f64::NEG_INFINITY,f64::NEG_INFINITY);
    for entity in &entities{include_entity_bounds(entity,&mut bounds)?;}
    if entities.is_empty() || !bounds.0.is_finite(){return Err(PluginError::Unsupported(format!("Slice {slice} has no supported closed section geometry")));}
    Ok(DxfPart{slice,entities,min_x:bounds.0,min_y:bounds.1,max_x:bounds.2,max_y:bounds.3})
}

fn collect_curve_ids(value:&Value,ids:&mut std::collections::HashSet<String>){
    match value{
        Value::String(s)=>{ids.insert(s.clone());},
        Value::Array(values)=>for value in values{collect_curve_ids(value,ids);},
        _=>{}
    }
}

fn sketch_curve_entity(curve:&Value)->Result<DxfEntity,PluginError>{
    let kind=curve.get("type").and_then(Value::as_str).unwrap_or("");
    let point=|key:&str|->Result<[f64;2],PluginError>{
        let a=curve.get(key).and_then(Value::as_array).ok_or_else(||invalid("section",format!("section {kind} has no {key}")))?;
        if a.len()<2{return Err(invalid("section",format!("section {kind} has an invalid {key}")));}
        Ok([a[0].as_f64().ok_or_else(||invalid("section","invalid section coordinate"))?,a[1].as_f64().ok_or_else(||invalid("section","invalid section coordinate"))?])
    };
    let num=|key:&str|curve.get(key).and_then(Value::as_f64).ok_or_else(||invalid("section",format!("section {kind} has no {key}")));
    let entity=match kind{
        "line"=>{let a=point("start_at")?;let b=point("end_at")?;DxfEntity{kind:"LINE".into(),pairs:vec![(10,a[0].to_string()),(20,a[1].to_string()),(11,b[0].to_string()),(21,b[1].to_string())]}},
        "circle"=>{let c=point("center_at")?;DxfEntity{kind:"CIRCLE".into(),pairs:vec![(10,c[0].to_string()),(20,c[1].to_string()),(40,num("radius")?.abs().to_string())]}},
        "arc"=>{
            let c=point("center_at")?;let start=point("start_at")?;let end=point("end_at")?;let clockwise=curve.get("clockwise").and_then(Value::as_bool).unwrap_or(false);
            let (a,b)=if clockwise{(end,start)}else{(start,end)};
            let a0=(a[1]-c[1]).atan2(a[0]-c[0]).to_degrees().rem_euclid(360.0);let a1=(b[1]-c[1]).atan2(b[0]-c[0]).to_degrees().rem_euclid(360.0);
            DxfEntity{kind:"ARC".into(),pairs:vec![(10,c[0].to_string()),(20,c[1].to_string()),(40,num("radius")?.abs().to_string()),(50,a0.to_string()),(51,a1.to_string())]}
        },
        "ellipse"=>{
            let c=point("center_at")?;let major=point("major_at")?;let rx=(major[0]-c[0]).hypot(major[1]-c[1]);let ry=num("minor_radius")?.abs();
            if rx<=1e-12||ry<=1e-12{return Err(invalid("section","section ellipse has zero radius"));}
            let theta=(major[1]-c[1]).atan2(major[0]-c[0]);let steps=96usize;let mut pairs=vec![(70,"1".into())];
            for i in 0..steps{let t=std::f64::consts::TAU*i as f64/steps as f64;let x=c[0]+rx*t.cos()*theta.cos()-ry*t.sin()*theta.sin();let y=c[1]+rx*t.cos()*theta.sin()+ry*t.sin()*theta.cos();pairs.push((10,x.to_string()));pairs.push((20,y.to_string()));}
            DxfEntity{kind:"LWPOLYLINE".into(),pairs}
        },
        other=>return Err(PluginError::Unsupported(format!("DXF export cannot yet approximate section curve type `{other}` without SolidCraft's file command permission")))
    };
    Ok(entity)
}

fn circle_entity(center:[f64;2],diameter:f64)->DxfEntity{
    DxfEntity{kind:"CIRCLE".into(),pairs:vec![(10,center[0].to_string()),(20,center[1].to_string()),(40,(diameter/2.0).to_string())]}
}

fn include_entity_bounds(entity: &DxfEntity, b: &mut (f64, f64, f64, f64)) -> Result<(), PluginError> {
    let val = |code| entity.pairs.iter().find(|p| p.0 == code).and_then(|p| p.1.parse::<f64>().ok());
    let mut point = |x: f64, y: f64| { b.0 = b.0.min(x); b.1 = b.1.min(y); b.2 = b.2.max(x); b.3 = b.3.max(y); };
    match entity.kind.as_str() {
        "LINE" => {
            for (x, y) in [(10,20),(11,21)] {
                point(val(x).ok_or_else(|| invalid("export", "DXF LINE has no x coordinate"))?, val(y).ok_or_else(|| invalid("export", "DXF LINE has no y coordinate"))?);
            }
        }
        "ARC" => {
            let cx = val(10).ok_or_else(|| invalid("export", "DXF ARC has no centre"))?;
            let cy = val(20).ok_or_else(|| invalid("export", "DXF ARC has no centre"))?;
            let r = val(40).ok_or_else(|| invalid("export", "DXF ARC has no radius"))?.abs();
            let a0 = val(50).unwrap_or(0.0).to_radians();
            let a1 = val(51).unwrap_or(360.0).to_radians();
            let sweep = (a1 - a0).rem_euclid(std::f64::consts::TAU);
            let mut angles = vec![a0, a0 + sweep];
            for k in 0..4 {
                let a = k as f64 * std::f64::consts::FRAC_PI_2;
                if (a - a0).rem_euclid(std::f64::consts::TAU) <= sweep + 1e-10 { angles.push(a); }
            }
            for a in angles { point(cx + r*a.cos(), cy + r*a.sin()); }
        }
        "CIRCLE" => {
            let cx = val(10).ok_or_else(|| invalid("export", "DXF CIRCLE has no centre"))?;
            let cy = val(20).ok_or_else(|| invalid("export", "DXF CIRCLE has no centre"))?;
            let r = val(40).ok_or_else(|| invalid("export", "DXF CIRCLE has no radius"))?.abs();
            point(cx-r, cy-r); point(cx+r, cy+r);
        }
        "LWPOLYLINE" => {
            let mut vertices: Vec<(f64, f64, f64)> = Vec::new();
            let mut i = 0;
            while i < entity.pairs.len() {
                if entity.pairs[i].0 == 10 && i + 1 < entity.pairs.len() && entity.pairs[i+1].0 == 20 {
                    let x = entity.pairs[i].1.parse::<f64>().unwrap_or(0.0);
                    let y = entity.pairs[i+1].1.parse::<f64>().unwrap_or(0.0);
                    let bulge = entity.pairs.get(i+2).filter(|p| p.0 == 42).and_then(|p| p.1.parse::<f64>().ok()).unwrap_or(0.0);
                    vertices.push((x, y, bulge)); point(x, y); i += if bulge != 0.0 { 3 } else { 2 };
                } else { i += 1; }
            }
            if vertices.len() > 1 {
                for j in 0..vertices.len() {
                    let (x0,y0,bulge) = vertices[j]; let (x1,y1,_) = vertices[(j+1)%vertices.len()];
                    if bulge.abs() < 1e-12 { continue; }
                    let dx=x1-x0; let dy=y1-y0; let chord=(dx*dx+dy*dy).sqrt();
                    if chord < 1e-12 { continue; }
                    let radius=chord*(1.0+bulge*bulge)/(4.0*bulge.abs());
                    let offset=chord*(1.0-bulge*bulge)/(4.0*bulge);
                    let cx=(x0+x1)/2.0-dy/chord*offset; let cy=(y0+y1)/2.0+dx/chord*offset;
                    point(cx-radius,cy-radius); point(cx+radius,cy+radius);
                }
            }
        }
        other => return Err(invalid("export", format!("unsupported DXF section entity {other}"))),
    }
    Ok(())
}

fn plan_dowels(slices: &[SliceBody], thickness: f64, hole_diameter: f64, model_center: [f64;2]) -> Result<DowelPlacement, PluginError> {
    let clearance = thickness + hole_diameter / 2.0;
    let profiles: Vec<SliceProfile> = slices.iter().map(|s| {
        let part = s.profile.as_ref().ok_or_else(|| PluginError::Unsupported("Could not capture a slice outline for dowel placement".into()))?;
        profile_segments(part)
    }).collect::<Result<_, _>>()?;
    let mut plans = Vec::new();
    let mut covered=vec![false;slices.len()];
    add_dowel_plan(model_center,&profiles,clearance,&mut plans,&mut covered);
    for (i,profile) in profiles.iter().enumerate(){
        if covered[i]{continue;}
        let target=[(profile.min_x+profile.max_x)/2.0,(profile.min_y+profile.max_y)/2.0];
        if let Some(center)=nearest_safe_center(profile,target,clearance,thickness,hole_diameter){add_dowel_plan(center,&profiles,clearance,&mut plans,&mut covered);}
    }
    // A slice at a changing contour must retain both neighboring index positions.
    // Find a position safe in both profiles for every adjacent pair; propagate
    // that position to every other slice that can safely accept it as well.
    let mut unconnected=Vec::new();
    for i in 0..profiles.len().saturating_sub(1){
        let shared=plans.iter().any(|p|p.slice_indices.contains(&i)&&p.slice_indices.contains(&(i+1)));
        if shared{continue;}
        if let Some(center)=nearest_common_safe_center(&profiles[i],&profiles[i+1],model_center,clearance,thickness,hole_diameter){
            add_dowel_plan(center,&profiles,clearance,&mut plans,&mut covered);
        }else{
            unconnected.push(i);unconnected.push(i+1);
        }
    }
    for (i,was_covered) in covered.iter().enumerate(){if !was_covered{unconnected.push(i);}}
    unconnected.sort_unstable();unconnected.dedup();
    Ok(DowelPlacement{plans,unconnected})
}

fn add_dowel_plan(center:[f64;2],profiles:&[SliceProfile],clearance:f64,plans:&mut Vec<DowelPlan>,covered:&mut[bool]){
    let indices:Vec<usize>=profiles.iter().enumerate().filter_map(|(i,p)|profile_contains(p,center,clearance).then_some(i)).collect();
    for i in &indices{covered[*i]=true;}
    if !indices.is_empty()&&!plans.iter().any(|plan|distance2(plan.center,center)<1e-8){plans.push(DowelPlan{center,slice_indices:indices});}
}

fn nearest_common_safe_center(a:&SliceProfile,b:&SliceProfile,target:[f64;2],clearance:f64,thickness:f64,hole_diameter:f64)->Option<[f64;2]>{
    let min_x=a.min_x.max(b.min_x);let max_x=a.max_x.min(b.max_x);
    let min_y=a.min_y.max(b.min_y);let max_y=a.max_y.min(b.max_y);
    if min_x>=max_x||min_y>=max_y{return None;}
    let mut step=(thickness.min(hole_diameter)/4.0).max(0.25);
    let (nx,ny)=loop{let nx=((max_x-min_x)/step).ceil() as usize+1;let ny=((max_y-min_y)/step).ceil() as usize+1;if nx.saturating_mul(ny)<=30000{break(nx,ny);}step*=1.5;};
    let mut best:Option<(f64,[f64;2])>=None;
    for iy in 0..ny{for ix in 0..nx{
        let p=[min_x+ix as f64*step,min_y+iy as f64*step];
        if profile_contains(a,p,clearance)&&profile_contains(b,p,clearance){let score=distance2(p,target);if best.as_ref().is_none_or(|(s,_)|score<*s){best=Some((score,p));}}
    }}
    best.map(|(_,p)|p)
}

fn nearest_safe_center(profile:&SliceProfile,target:[f64;2],clearance:f64,thickness:f64,hole_diameter:f64)->Option<[f64;2]>{
    let mut step=(thickness.min(hole_diameter)/4.0).max(0.25);
    let (nx,ny)=loop{let nx=((profile.max_x-profile.min_x)/step).ceil() as usize+1;let ny=((profile.max_y-profile.min_y)/step).ceil() as usize+1;if nx.saturating_mul(ny)<=30000{break(nx,ny);}step*=1.5;};
    let mut best:Option<(f64,[f64;2])>=None;
    for iy in 0..ny{for ix in 0..nx{
        let p=[profile.min_x+ix as f64*step,profile.min_y+iy as f64*step];
        if !profile_contains(profile,p,clearance){continue;}
        let distance=distance2(p,target);
        if best.as_ref().is_none_or(|(score,_)|distance<*score){best=Some((distance,p));}
    }}
    best.map(|(_,p)|p)
}

fn dowel_warning(unconnected:&[usize])->String{
    if unconnected.is_empty(){String::new()}else{format!("No safe dowel location with 1× material-thickness edge clearance was found for slice(s): {}. Those slices were kept and highlighted red in preview.",unconnected.iter().map(|i|(i+1).to_string()).collect::<Vec<_>>().join(", "))}
}

fn profile_segments(part: &DxfPart) -> Result<SliceProfile, PluginError> {
    let mut segments=Vec::new();
    for entity in &part.entities {
        let val=|code| entity.pairs.iter().find(|p|p.0==code).and_then(|p|p.1.parse::<f64>().ok());
        match entity.kind.as_str() {
            "LINE" => segments.push(BoundarySegment{a:[val(10).unwrap_or(0.0),val(20).unwrap_or(0.0)],b:[val(11).unwrap_or(0.0),val(21).unwrap_or(0.0)]}),
            "LWPOLYLINE" => { let mut pts=Vec::new(); let mut i=0; while i<entity.pairs.len(){ if entity.pairs[i].0==10 && i+1<entity.pairs.len() && entity.pairs[i+1].0==20 { pts.push([entity.pairs[i].1.parse().unwrap_or(0.0),entity.pairs[i+1].1.parse().unwrap_or(0.0)]);i+=2;}else{i+=1;} } for pair in pts.windows(2){segments.push(BoundarySegment{a:pair[0],b:pair[1]});} if entity.pairs.iter().any(|p|p.0==70 && p.1.parse::<i32>().unwrap_or(0)&1==1) && pts.len()>2 {segments.push(BoundarySegment{a:*pts.last().unwrap(),b:pts[0]});} },
            "CIRCLE" | "ARC" => {let cx=val(10).unwrap_or(0.0);let cy=val(20).unwrap_or(0.0);let r=val(40).unwrap_or(0.0).abs();let start=if entity.kind=="ARC"{val(50).unwrap_or(0.0)}else{0.0};let end=if entity.kind=="ARC"{val(51).unwrap_or(360.0)}else{360.0};let sweep=(end-start).rem_euclid(360.0);let n=((sweep/5.0).ceil() as usize).max(1);let mut last=None;for i in 0..=n{let a=(start+sweep*i as f64/n as f64).to_radians();let now=[cx+r*a.cos(),cy+r*a.sin()];if let Some(prev)=last{segments.push(BoundarySegment{a:prev,b:now});}last=Some(now);} },
            other => return Err(PluginError::Unsupported(format!("Dowel placement does not support DXF entity {other}")))
        }
    }
    if segments.is_empty(){return Err(PluginError::Unsupported("Slice outline contains no usable boundary geometry".into()));}
    Ok(SliceProfile{segments,min_x:part.min_x,min_y:part.min_y,max_x:part.max_x,max_y:part.max_y})
}

fn profile_contains(profile:&SliceProfile,p:[f64;2],clearance:f64)->bool {
    if p[0]<profile.min_x+clearance || p[0]>profile.max_x-clearance || p[1]<profile.min_y+clearance || p[1]>profile.max_y-clearance {return false;}
    let mut inside=false; let mut distance=f64::INFINITY;
    for s in &profile.segments { let (x1,y1)=(s.a[0],s.a[1]);let(x2,y2)=(s.b[0],s.b[1]); if (y1>p[1])!=(y2>p[1]) && p[0]<(x2-x1)*(p[1]-y1)/(y2-y1)+x1 {inside=!inside;} let dx=x2-x1;let dy=y2-y1;let t=(((p[0]-x1)*dx+(p[1]-y1)*dy)/(dx*dx+dy*dy).max(1e-20)).clamp(0.0,1.0);distance=distance.min(((p[0]-x1-dx*t).powi(2)+(p[1]-y1-dy*t).powi(2)).sqrt()); }
    inside && distance+1e-6>=clearance
}

fn cut_dowel_holes(plans:&[DowelPlan],slices:&[SliceBody],normal:[f64;3],axes:([f64;3],[f64;3]),axis_low:f64,axis_high:f64,diameter:f64,sketches:&mut Vec<String>,generated_features:&mut Vec<String>)->Result<(),PluginError>{
    for (n,plan) in plans.iter().enumerate(){
        if plan.slice_indices.is_empty(){continue;}
        let start=axis_low-1.0;let end=axis_high+1.0;
        let origin=[normal[0]*start,normal[1]*start,normal[2]*start];let name=format!("Dowel Hole {:03}",n+1);
        run_json("sketch.create",json!({"plane":{"origin":origin,"x_dir":axes.0,"y_dir":axes.1},"name":name}))?;
        if let Err(error)=run_json("sketch.circle.center",json!({"sketch":name,"center":plan.center,"diameter":diameter})){
            let _=commands::run("sketch.cancel","{}");return Err(error);
        }
        let targets:Vec<String>=plan.slice_indices.iter().flat_map(|i|slices[*i].names.clone()).collect();
        let cut_name=format!("Dowel Hole Cut {:03}",n+1);
        if let Err(error)=run_json("solid.extrude",json!({"sketch":name,"profiles":"all","distance":end-start,"direction":"positive","operation":"cut","targets":targets,"name":cut_name})){
            let _=commands::run("sketch.cancel","{}");return Err(error);
        }
        // Extrude commits and closes the sketch. Cancelling here fails because
        // SolidCraft no longer has an active sketch to cancel.
        sketches.push(name);
        generated_features.push(cut_name);
    }
    Ok(())
}

fn pack_parts(mut parts: Vec<DxfPart>, width: f64, height: f64, margin: f64, gap: f64) -> Result<Vec<PackSheet>, PluginError> {
    parts.sort_by(|a,b| part_height(b).total_cmp(&part_height(a)).then_with(|| part_width(b).total_cmp(&part_width(a))));
    let mut sheets: Vec<PackSheet> = Vec::new();
    for part in parts {
        let w = part_width(&part); let h = part_height(&part);
        if (w > width && h > width) || (w > height && h > height) {
            return Err(invalid("sheet_width_mm", format!("slice {} is larger than the usable stock area, even rotated 90 degrees", part.slice)));
        }
        let mut placed = None;
        for sheet in &mut sheets {
            if let Some(p) = try_place(sheet, &part, width, height, margin, gap) { placed = Some(p); break; }
        }
        if placed.is_none() {
            let mut sheet = PackSheet::default();
            placed = try_place(&mut sheet, &part, width, height, margin, gap);
            if placed.is_none() { return Err(invalid("sheet_width_mm", format!("slice {} does not fit on stock sheet", part.slice))); }
            sheets.push(sheet);
        }
        let _ = placed;
    }
    Ok(sheets)
}

fn part_width(p: &DxfPart) -> f64 { p.max_x - p.min_x }
fn part_height(p: &DxfPart) -> f64 { p.max_y - p.min_y }

fn try_place(sheet: &mut PackSheet, part: &DxfPart, width: f64, height: f64, margin: f64, gap: f64) -> Option<Placement> {
    let usable_w = width; let usable_h = height;
    let mut orientations = vec![(false, part_width(part), part_height(part))];
    if (part_width(part) - part_height(part)).abs() > 1e-9 { orientations.push((true, part_height(part), part_width(part))); }
    orientations.sort_by(|a,b| a.2.total_cmp(&b.2));
    for (x, y, row_h, new_row) in [(sheet.row_x, sheet.row_y, sheet.row_h, false), (0.0, sheet.row_y + sheet.row_h + if sheet.row_h > 0.0 { gap } else { 0.0 }, 0.0, true)] {
        for (rotate, w, h) in &orientations {
            if x + w + if x > 0.0 { gap } else { 0.0 } <= usable_w + 1e-9 && y + h <= usable_h + 1e-9 {
                let px = margin + x + if x > 0.0 { gap } else { 0.0 };
                let py = margin + y;
                let p = Placement { part: part.clone(), x: px, y: py, rotate: *rotate };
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

fn parts_count(sheets: &[PackSheet]) -> usize { sheets.iter().map(|s| s.placements.len()).sum() }

fn transformed_pairs(entity: &DxfEntity, p: &Placement) -> Vec<(i32, String)> {
    let mut pairs = entity.pairs.clone();
    let mut i = 0;
    while i + 1 < pairs.len() {
        let code = pairs[i].0;
        if matches!(code, 10 | 11) && pairs[i+1].0 == code + 10 {
            if let (Ok(x), Ok(y)) = (pairs[i].1.parse::<f64>(), pairs[i+1].1.parse::<f64>()) {
                let (rx, ry) = if p.rotate { (-y, x) } else { (x, y) };
                let (base_x, base_y) = if p.rotate { (p.x + p.part.max_y, p.y - p.part.min_x) } else { (p.x - p.part.min_x, p.y - p.part.min_y) };
                pairs[i].1 = (rx + base_x).to_string();
                pairs[i+1].1 = (ry + base_y).to_string();
            }
            i += 2;
            continue;
        }
        if p.rotate && matches!(code, 50 | 51) {
            if let Ok(a) = pairs[i].1.parse::<f64>() { pairs[i].1 = (a + 90.0).rem_euclid(360.0).to_string(); }
        }
        i += 1;
    }
    pairs
}

fn append_entity(out: &mut String, entity: &DxfEntity, placement: &Placement, paper_layout: Option<(&str, &str, &str)>, next_handle: &mut u32) {
    out.push_str("0\n"); out.push_str(&entity.kind); out.push('\n');
    if let Some((handle, owner, layout)) = paper_layout {
        out.push_str(&format!("5\n{handle}\n330\n{owner}\n100\nAcDbEntity\n67\n1\n410\n{layout}\n"));
        *next_handle += 1;
        out.push_str("8\n0\n");
        match entity.kind.as_str() {
            "LINE" => out.push_str("100\nAcDbLine\n"),
            "ARC" | "CIRCLE" => out.push_str("100\nAcDbCircle\n"),
            "LWPOLYLINE" => out.push_str("100\nAcDbPolyline\n"),
            _ => {}
        }
    }
    let pairs = transformed_pairs(entity, placement);
    let mut arc_subclass = false;
    for (code, value) in pairs {
        if paper_layout.is_some() && code == 8 { continue; }
        if paper_layout.is_some() && entity.kind == "ARC" && code == 50 && !arc_subclass {
            out.push_str("100\nAcDbArc\n"); arc_subclass = true;
        }
        out.push_str(&format!("{code}\n{value}\n"));
    }
    if paper_layout.is_some() && entity.kind == "ARC" && !arc_subclass { out.push_str("100\nAcDbArc\n"); }
}

fn single_sheet_dxf(sheet: &PackSheet) -> Vec<u8> {
    let mut out = String::from("0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n");
    let mut handle = 0x100u32;
    for placement in &sheet.placements { for entity in &placement.part.entities { append_entity(&mut out, entity, placement, None, &mut handle); } }
    out.push_str("0\nENDSEC\n0\nEOF\n");
    out.into_bytes()
}

fn multi_layout_dxf(sheets: &[PackSheet], paper_w: f64, paper_h: f64) -> Vec<u8> {
    let mut out = String::from("0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1015\n9\n$INSUNITS\n70\n4\n9\n$TILEMODE\n70\n0\n9\n$CTAB\n1\nSheet 1\n9\n$HANDSEED\n5\nFFFF\n0\nENDSEC\n");
    let root_dict = 1u32; let block_table = 2u32; let layer_table = 3u32;
    let model_rec = 10u32; let first_paper_rec = 11u32;
    let model_layout = 100u32; let layout_dict = 99u32; let first_layout = 101u32;
    let paper_block = |i: usize| if i == 0 { "*Paper_Space".to_string() } else { format!("*Paper_Space{}", i - 1) };
    out.push_str("0\nSECTION\n2\nTABLES\n");
    out.push_str(&format!("0\nTABLE\n2\nLAYER\n5\n{layer_table:X}\n100\nAcDbSymbolTable\n70\n1\n0\nLAYER\n5\n4\n330\n{layer_table:X}\n100\nAcDbSymbolTableRecord\n100\nAcDbLayerTableRecord\n2\n0\n70\n0\n62\n7\n6\nCONTINUOUS\n0\nENDTAB\n"));
    out.push_str("0\nTABLE\n2\nLTYPE\n5\n5\n100\nAcDbSymbolTable\n70\n1\n0\nLTYPE\n5\n6\n330\n5\n100\nAcDbSymbolTableRecord\n100\nAcDbLinetypeTableRecord\n2\nCONTINUOUS\n70\n0\n3\nSolid line\n72\n65\n73\n0\n40\n0.0\n0\nENDTAB\n");
    out.push_str(&format!("0\nTABLE\n2\nBLOCK_RECORD\n5\n{block_table:X}\n330\n0\n100\nAcDbSymbolTable\n70\n{}\n", sheets.len()+1));
    out.push_str(&format!("0\nBLOCK_RECORD\n5\n{model_rec:X}\n330\n{block_table:X}\n100\nAcDbSymbolTableRecord\n100\nAcDbBlockTableRecord\n2\n*Model_Space\n70\n0\n340\n{model_layout:X}\n"));
    for i in 0..sheets.len() {
        out.push_str(&format!("0\nBLOCK_RECORD\n5\n{:X}\n330\n{block_table:X}\n100\nAcDbSymbolTableRecord\n100\nAcDbBlockTableRecord\n2\n{}\n70\n0\n340\n{:X}\n", first_paper_rec+i as u32, paper_block(i), first_layout+i as u32));
    }
    out.push_str("0\nENDTAB\n0\nENDSEC\n0\nSECTION\n2\nBLOCKS\n");
    out.push_str(&format!("0\nBLOCK\n5\n200\n330\n{model_rec:X}\n100\nAcDbEntity\n8\n0\n100\nAcDbBlockBegin\n2\n*Model_Space\n70\n0\n10\n0\n20\n0\n30\n0\n3\n*Model_Space\n1\n\n0\nENDBLK\n5\n201\n330\n{model_rec:X}\n100\nAcDbEntity\n8\n0\n100\nAcDbBlockEnd\n"));
    let mut entity_handle = 0x300u32;
    for (i, sheet) in sheets.iter().enumerate() {
        let block = paper_block(i); let layout = format!("Sheet {}", i+1); let rec = first_paper_rec+i as u32;
        out.push_str(&format!("0\nBLOCK\n5\n{:X}\n330\n{rec:X}\n100\nAcDbEntity\n67\n1\n8\n0\n100\nAcDbBlockBegin\n2\n{block}\n70\n0\n10\n0\n20\n0\n30\n0\n3\n{block}\n1\n\n", 0x210+i as u32));
        for placement in &sheet.placements { for entity in &placement.part.entities {
            let handle = format!("{entity_handle:X}"); entity_handle += 1;
            let owner = format!("{rec:X}");
            append_entity(&mut out, entity, placement, Some((&handle, &owner, &layout)), &mut entity_handle);
        }}
        out.push_str(&format!("0\nENDBLK\n5\n{:X}\n330\n{rec:X}\n100\nAcDbEntity\n67\n1\n8\n0\n100\nAcDbBlockEnd\n", 0x220+i as u32));
    }
    out.push_str("0\nENDSEC\n0\nSECTION\n2\nENTITIES\n0\nENDSEC\n0\nSECTION\n2\nOBJECTS\n");
    out.push_str(&format!("0\nDICTIONARY\n5\n{root_dict:X}\n330\n0\n100\nAcDbDictionary\n280\n1\n281\n1\n3\nACAD_LAYOUT\n350\n{layout_dict:X}\n0\nDICTIONARY\n5\n{layout_dict:X}\n330\n{root_dict:X}\n100\nAcDbDictionary\n280\n1\n281\n1\n3\nModel\n350\n{model_layout:X}\n"));
    for i in 0..sheets.len() { out.push_str(&format!("3\nSheet {}\n350\n{:X}\n", i+1, first_layout+i as u32)); }
    out.push_str(&format!("0\nLAYOUT\n5\n{model_layout:X}\n330\n{layout_dict:X}\n100\nAcDbPlotSettings\n1\n\n2\nnone_device\n4\n\n6\n\n100\nAcDbLayout\n1\nModel\n70\n0\n71\n0\n10\n0\n20\n0\n11\n{paper_w}\n21\n{paper_h}\n330\n{model_rec:X}\n"));
    for i in 0..sheets.len() {
        let layout = format!("Sheet {}", i+1);
        let rec = first_paper_rec+i as u32; let obj = first_layout+i as u32;
        out.push_str(&format!("0\nLAYOUT\n5\n{obj:X}\n330\n{layout_dict:X}\n100\nAcDbPlotSettings\n1\n\n2\nnone_device\n4\nUserDefined\n6\n\n40\n0\n41\n0\n42\n0\n43\n0\n44\n{paper_w}\n45\n{paper_h}\n46\n0\n47\n0\n48\n0\n49\n0\n140\n1\n141\n1\n142\n0\n143\n0\n100\nAcDbLayout\n1\n{layout}\n70\n0\n71\n{}\n10\n0\n20\n0\n11\n{paper_w}\n21\n{paper_h}\n12\n0\n22\n0\n32\n0\n14\n0\n24\n0\n34\n0\n15\n{paper_w}\n25\n{paper_h}\n35\n0\n146\n0\n13\n0\n23\n0\n33\n0\n16\n1\n26\n0\n36\n0\n17\n0\n27\n1\n37\n0\n76\n0\n330\n{rec:X}\n", i+1));
    }
    out.push_str("0\nENDSEC\n0\nEOF\n");
    out.into_bytes()
}

fn zip_store(files: &[(String, Vec<u8>)]) -> Vec<u8> {
    let mut out = Vec::new(); let mut central = Vec::new();
    for (name, data) in files {
        let name = name.as_bytes(); let offset = out.len() as u32; let crc = crc32(data);
        push_u32(&mut out, 0x04034b50); push_u16(&mut out, 20); push_u16(&mut out, 0); push_u16(&mut out, 0);
        push_u16(&mut out, 0); push_u16(&mut out, 0); push_u32(&mut out, crc); push_u32(&mut out, data.len() as u32); push_u32(&mut out, data.len() as u32);
        push_u16(&mut out, name.len() as u16); push_u16(&mut out, 0); out.extend_from_slice(name); out.extend_from_slice(data);
        push_u32(&mut central, 0x02014b50); push_u16(&mut central, 20); push_u16(&mut central, 20); push_u16(&mut central, 0); push_u16(&mut central, 0);
        push_u16(&mut central, 0); push_u16(&mut central, 0); push_u32(&mut central, crc); push_u32(&mut central, data.len() as u32); push_u32(&mut central, data.len() as u32);
        push_u16(&mut central, name.len() as u16); push_u16(&mut central, 0); push_u16(&mut central, 0); push_u16(&mut central, 0); push_u16(&mut central, 0); push_u32(&mut central, 0); push_u32(&mut central, offset);
        central.extend_from_slice(name);
    }
    let central_offset = out.len() as u32; let central_size = central.len() as u32; out.extend_from_slice(&central);
    push_u32(&mut out, 0x06054b50); push_u16(&mut out, 0); push_u16(&mut out, 0); push_u16(&mut out, files.len() as u16); push_u16(&mut out, files.len() as u16); push_u32(&mut out, central_size); push_u32(&mut out, central_offset); push_u16(&mut out, 0);
    out
}

fn push_u16(out: &mut Vec<u8>, value: u16) { out.extend_from_slice(&value.to_le_bytes()); }
fn push_u32(out: &mut Vec<u8>, value: u32) { out.extend_from_slice(&value.to_le_bytes()); }
fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = !0u32;
    for byte in bytes { crc ^= *byte as u32; for _ in 0..8 { crc = (crc >> 1) ^ (0xedb88320u32 & (0u32.wrapping_sub(crc & 1))); } }
    !crc
}

fn run_json(command: &str, args: Value) -> Result<Value, PluginError> {
    let reply = commands::run(command, &args.to_string())?;
    serde_json::from_str(&reply).map_err(|e| invalid("solidcraft", format!("{command} returned invalid JSON: {e}")))
}

fn bbox(body: &Value) -> Result<([f64; 3], [f64; 3]), PluginError> {
    let box_value = body.get("bbox").ok_or_else(|| invalid("body", "body has no bounding box"))?;
    let min = vec3(box_value.get("min").ok_or_else(|| invalid("body", "bounding box has no minimum"))?)?;
    let max = vec3(box_value.get("max").ok_or_else(|| invalid("body", "bounding box has no maximum"))?)?;
    Ok((min, max))
}

fn vec3(value: &Value) -> Result<[f64; 3], PluginError> {
    let a = value.as_array().ok_or_else(|| invalid("direction", "expected three coordinates"))?;
    if a.len() != 3 { return Err(invalid("direction", "expected three coordinates")); }
    Ok([
        a[0].as_f64().ok_or_else(|| invalid("direction", "invalid coordinate"))?,
        a[1].as_f64().ok_or_else(|| invalid("direction", "invalid coordinate"))?,
        a[2].as_f64().ok_or_else(|| invalid("direction", "invalid coordinate"))?,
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

fn plane_axes(normal: [f64; 3]) -> ([f64; 3], [f64; 3]) {
    let reference = if normal[2].abs() < 0.9 { [0.0, 0.0, 1.0] } else { [1.0, 0.0, 0.0] };
    let x = normalize_unchecked(cross(reference, normal));
    let y = normalize_unchecked(cross(normal, x));
    (x, y)
}

fn slice_direction(params: &Value) -> Result<[f64; 3], PluginError> {
    euler_direction(params, "rotation_x_deg", "rotation_y_deg", "rotation_z_deg")
}

fn slice_direction_2(params: &Value) -> Result<[f64; 3], PluginError> {
    euler_direction(params, "set2_rotation_x_deg", "set2_rotation_y_deg", "set2_rotation_z_deg")
}

fn euler_direction(params: &Value, x: &str, y: &str, z: &str) -> Result<[f64; 3], PluginError> {
    let rx = number(params, x, if x == "set2_rotation_x_deg" { 90.0 } else { 0.0 })?.to_radians();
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
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 { a[0] * b[0] + a[1] * b[1] + a[2] * b[2] }

fn evenly_from(first: f64, pitch: f64, count: usize) -> Vec<f64> {
    (0..count).map(|i| first + pitch * i as f64).collect()
}

fn number(params: &Value, field: &str, default: f64) -> Result<f64, PluginError> {
    let value = params.get(field).and_then(Value::as_f64).unwrap_or(default);
    if !value.is_finite() { return Err(invalid(field, "must be finite")); }
    Ok(value)
}

fn positive(params: &Value, field: &str, default: f64) -> Result<f64, PluginError> {
    let value = number(params, field, default)?;
    if value <= 0.0 { return Err(invalid(field, "must be greater than zero")); }
    Ok(value)
}

fn nonnegative(params: &Value, field: &str, default: f64) -> Result<f64, PluginError> {
    let value = number(params, field, default)?;
    if value < 0.0 { return Err(invalid(field, "must be zero or greater")); }
    Ok(value)
}

fn integer(params: &Value, field: &str, default: usize) -> Result<usize, PluginError> {
    match params.get(field) {
        None | Some(Value::Null) => Ok(default),
        Some(value) => value.as_u64().map(|n| n as usize).ok_or_else(|| invalid(field, "must be a positive integer")),
    }
}

fn safe_prefix(value: &str) -> String {
    let cleaned: String = value.chars().take(40).map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '-' }).collect();
    let trimmed = cleaned.trim_matches('-');
    if trimmed.is_empty() { "slice".into() } else { trimmed.into() }
}

fn invalid(field: &str, reason: impl ToString) -> PluginError {
    PluginError::InvalidInput(FieldFailure { field: field.into(), reason: reason.to_string() })
}

export!(Plugin);
