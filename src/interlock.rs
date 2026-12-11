use super::*;

const EPSILON: f64 = 1e-6;
const EDGE_OVERRUN_MM: f64 = 0.02;

#[derive(Clone, Copy)]
pub(super) struct Family {
    pub normal: [f64; 3],
    pub axes: ([f64; 3], [f64; 3]),
}

pub(super) struct JointGeometry {
    line: [f64; 3],
    across: [[f64; 3]; 2],
    pub width: f64,
    fit_deficit: f64,
    kerf: f64,
}

impl JointGeometry {
    pub fn new(
        a: Family,
        b: Family,
        thickness: f64,
        kerf: f64,
        fit: f64,
    ) -> Result<Option<Self>, PluginError> {
        let intersection = cross(a.normal, b.normal);
        let sin = dot(intersection, intersection).sqrt();
        if sin < EPSILON {
            return Ok(None);
        }
        let line = intersection.map(|value| value / sin);
        let cos = dot(a.normal, b.normal).abs();
        // Clear the other plate at both faces of this plate. The span includes
        // the lateral shift across this plate's thickness at an oblique angle.
        let width = thickness * (1.0 + cos) / sin + fit - kerf;
        if !width.is_finite() || width <= EPSILON {
            return Err(invalid(
                "fit_tolerance_mm",
                "the angle-adjusted slot width plus fit tolerance minus kerf must be positive",
            ));
        }
        Ok(Some(Self {
            line,
            across: [cross(line, a.normal), cross(b.normal, line)],
            width,
            fit_deficit: (kerf - fit).max(0.0),
            kerf,
        }))
    }
}

struct Island {
    edges: Vec<BoundarySegment>,
    targets: Vec<String>,
}

fn profiles(
    slices: &[SliceBody],
    family: Family,
    line: [f64; 3],
    across: [f64; 3],
) -> Result<Vec<Vec<Island>>, PluginError> {
    let line = [dot(line, family.axes.0), dot(line, family.axes.1)];
    let across = [dot(across, family.axes.0), dot(across, family.axes.1)];
    let project = |p: [f64; 2]| {
        [
            p[0] * line[0] + p[1] * line[1],
            p[0] * across[0] + p[1] * across[1],
        ]
    };
    slices
        .iter()
        .map(|slice| {
            slice
                .islands
                .iter()
                .map(|island| {
                    let edges = boundary_segments(&island.profile.entities)?
                        .into_iter()
                        .map(|edge| BoundarySegment {
                            a: project(edge.a),
                            b: project(edge.b),
                        })
                        .collect();
                    Ok(Island {
                        edges,
                        targets: island.names.clone(),
                    })
                })
                .collect()
        })
        .collect()
}

fn material_intervals(edges: &[BoundarySegment], across: f64) -> Vec<[f64; 2]> {
    let mut hits = Vec::new();
    for edge in edges {
        if (edge.a[1] > across) != (edge.b[1] > across) {
            let fraction = (across - edge.a[1]) / (edge.b[1] - edge.a[1]);
            hits.push(edge.a[0] + fraction * (edge.b[0] - edge.a[0]));
        }
    }
    hits.sort_unstable_by(f64::total_cmp);
    hits.chunks_exact(2)
        .filter_map(|pair| (pair[1] - pair[0] > EPSILON).then_some([pair[0], pair[1]]))
        .collect()
}

fn band_limits(edges: &[BoundarySegment], across: f64, half_width: f64) -> [f64; 2] {
    let low = across - half_width;
    let high = across + half_width;
    let mut limits = [f64::INFINITY, f64::NEG_INFINITY];
    for edge in edges {
        let delta = edge.b[1] - edge.a[1];
        let (start, end) = if delta.abs() < EPSILON {
            if edge.a[1] < low || edge.a[1] > high {
                continue;
            }
            (0.0, 1.0)
        } else {
            let t0 = (low - edge.a[1]) / delta;
            let t1 = (high - edge.a[1]) / delta;
            (t0.min(t1).max(0.0), t0.max(t1).min(1.0))
        };
        if start <= end {
            let x = edge.a[0] + start * (edge.b[0] - edge.a[0]);
            let y = edge.a[0] + end * (edge.b[0] - edge.a[0]);
            limits[0] = limits[0].min(x.min(y));
            limits[1] = limits[1].max(x.max(y));
        }
    }
    limits
}

struct SharedRun {
    limits: [f64; 2],
    islands: [usize; 2],
}

fn shared_runs(islands: [&[Island]; 2], centers: [f64; 2]) -> Vec<SharedRun> {
    let intervals = |set: usize| {
        let mut runs = Vec::new();
        for (index, island) in islands[set].iter().enumerate() {
            runs.extend(
                material_intervals(&island.edges, centers[set])
                    .into_iter()
                    .map(|limits| (limits, index)),
            );
        }
        runs.sort_unstable_by(|a, b| a.0[0].total_cmp(&b.0[0]));
        runs
    };
    let a = intervals(0);
    let b = intervals(1);
    let (mut i, mut j) = (0, 0);
    let mut shared = Vec::new();
    while let (Some((left, island_a)), Some((right, island_b))) = (a.get(i), b.get(j)) {
        let low = left[0].max(right[0]);
        let high = left[1].min(right[1]);
        if high - low > EPSILON {
            shared.push(SharedRun {
                limits: [low, high],
                islands: [*island_a, *island_b],
            });
        }
        if left[1] <= right[1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    shared
}

fn mating_pairs(runs: Vec<SharedRun>) -> std::collections::BTreeMap<[usize; 2], Vec<SharedRun>> {
    let mut pairs = std::collections::BTreeMap::<[usize; 2], Vec<SharedRun>>::new();
    for run in runs {
        pairs.entry(run.islands).or_default().push(run);
    }
    pairs
}

fn balanced_split(runs: &[SharedRun]) -> Option<f64> {
    let mut remaining = runs
        .iter()
        .map(|run| run.limits[1] - run.limits[0])
        .sum::<f64>()
        / 2.0;
    for run in runs {
        let length = run.limits[1] - run.limits[0];
        if remaining <= length {
            return Some(run.limits[0] + remaining);
        }
        remaining -= length;
    }
    None
}

struct Slot {
    island: usize,
    joint: usize,
    cut: [[f64; 2]; 2],
    // The part left on the centerline is what engages the mating notch.
    retained: [f64; 2],
    points: [[f64; 2]; 4],
    targets: Vec<String>,
}

fn slot(
    island: &Island,
    family: Family,
    joint: &JointGeometry,
    set: usize,
    center: f64,
    mid: f64,
    cut_from_low: bool,
    retained: [f64; 2],
    island_index: usize,
    joint_index: usize,
) -> Slot {
    let half_width = joint.width / 2.0;
    let limits = band_limits(&island.edges, center, half_width);
    let entry = if cut_from_low {
        limits[0] - EDGE_OVERRUN_MM
    } else {
        limits[1] + EDGE_OVERRUN_MM
    };
    let project = |along, across| {
        [family.axes.0, family.axes.1]
            .map(|axis| along * dot(joint.line, axis) + across * dot(joint.across[set], axis))
    };
    Slot {
        island: island_index,
        joint: joint_index,
        cut: [
            [entry.min(mid), entry.max(mid)],
            [center - half_width, center + half_width],
        ],
        retained,
        points: [
            project(entry, center - half_width),
            project(mid, center - half_width),
            project(mid, center + half_width),
            project(entry, center + half_width),
        ],
        targets: island.targets.clone(),
    }
}

fn clears_retained_stock(cut: &Slot, other: &Slot) -> bool {
    let center = (other.cut[1][0] + other.cut[1][1]) / 2.0;
    cut.island != other.island
        || center <= cut.cut[1][0] + EPSILON
        || center >= cut.cut[1][1] - EPSILON
        || cut.cut[0][1].min(other.retained[1]) - cut.cut[0][0].max(other.retained[0]) <= EPSILON
}

fn has_slot_walls(island: &Island, slot: &Slot, mid: f64) -> bool {
    // At the end of a usable slot, stock must surround its full width.
    // A cut wider than a small island would otherwise sever it.
    [slot.cut[1][0] - EPSILON, slot.cut[1][1] + EPSILON]
        .into_iter()
        .all(|side| {
            material_intervals(&island.edges, side)
                .iter()
                .any(|span| span[0] + EPSILON < mid && mid < span[1] - EPSILON)
        })
}

fn stock_stays_connected(island: &Island, cuts: &[&Slot]) -> bool {
    // Sweep across the stock. Between boundary vertices, slot edges and
    // slot/boundary intersections, each remaining material span is continuous.
    let mut levels = Vec::new();
    for edge in &island.edges {
        levels.push(edge.a[1]);
        levels.push(edge.b[1]);
        let dx = edge.b[0] - edge.a[0];
        if dx.abs() > EPSILON {
            for cut in cuts {
                for x in cut.cut[0] {
                    let t = (x - edge.a[0]) / dx;
                    if t > 0.0 && t < 1.0 {
                        levels.push(edge.a[1] + t * (edge.b[1] - edge.a[1]));
                    }
                }
            }
        }
    }
    levels.extend(cuts.iter().flat_map(|slot| slot.cut[1]));
    levels.sort_unstable_by(f64::total_cmp);
    levels.dedup_by(|a, b| (*a - *b).abs() <= EPSILON);

    let spans_at = |y| {
        let mut spans = material_intervals(&island.edges, y);
        for slot in cuts {
            if slot.cut[1][0] < y && y < slot.cut[1][1] {
                let [left, right] = slot.cut[0];
                spans = spans
                    .into_iter()
                    .flat_map(|[lo, hi]| {
                        [[lo, hi.min(left)], [lo.max(right), hi]]
                            .into_iter()
                            .filter(|[a, b]| b - a > EPSILON)
                    })
                    .collect();
            }
        }
        spans
    };
    fn root(parents: &mut [usize], mut part: usize) -> usize {
        while parents[part] != part {
            parents[part] = parents[parents[part]];
            part = parents[part];
        }
        part
    }

    let mut parents = Vec::new();
    let mut previous: Vec<[f64; 2]> = Vec::new();
    let mut previous_start = 0;
    for band in levels.windows(2) {
        let inset = (band[1] - band[0]) * 1e-7;
        let mut bottom = spans_at(band[0] + inset);
        let mut top = spans_at(band[1] - inset);
        if bottom.len() != top.len() {
            // A span can taper below the numeric resolution at a vertex.
            bottom = spans_at((band[0] + band[1]) / 2.0);
            top = bottom.clone();
        }
        let start = parents.len();
        for (index, span) in bottom.iter().enumerate() {
            parents.push(start + index);
            for (other, prior) in previous.iter().enumerate() {
                if span[1].min(prior[1]) - span[0].max(prior[0]) > EPSILON {
                    let group = root(&mut parents, previous_start + other);
                    let current = root(&mut parents, start + index);
                    parents[group] = current;
                }
            }
        }
        previous = top;
        previous_start = start;
    }
    !parents.is_empty()
        && (1..parents.len()).all(|part| root(&mut parents, part) == root(&mut parents, 0))
}

type PlannedJoint = ([usize; 2], [usize; 2], [bool; 2]);

fn plan_slots(
    sets: [&[SliceBody]; 2],
    profiles: &[Vec<Vec<Island>>; 2],
    families: [Family; 2],
    geometry: &JointGeometry,
    verify_stock: bool,
) -> ([Vec<Vec<Slot>>; 2], Report, Vec<PlannedJoint>) {
    let sin = dot(families[1].normal, geometry.across[0]);
    let cos = dot(families[0].normal, families[1].normal);
    let mut candidates = Vec::new();
    for (a, slice_a) in sets[0].iter().enumerate() {
        for (b, slice_b) in sets[1].iter().enumerate() {
            let centers = [
                (slice_b.plane_offset_mm - cos * slice_a.plane_offset_mm) / sin,
                (slice_a.plane_offset_mm - cos * slice_b.plane_offset_mm) / sin,
            ];
            let islands = [profiles[0][a].as_slice(), profiles[1][b].as_slice()];
            for (pair, runs) in mating_pairs(shared_runs(islands, centers)) {
                candidates.push(([a, b], pair, centers, runs));
            }
        }
    }

    // Give islands with few mating options first choice of non-conflicting cuts.
    let mut options = profiles.each_ref().map(|slices| {
        slices
            .iter()
            .map(|islands| vec![0usize; islands.len()])
            .collect::<Vec<_>>()
    });
    for (slices, pair, _, _) in &candidates {
        for set in 0..2 {
            options[set][slices[set]][pair[set]] += 1;
        }
    }
    candidates.sort_by_key(|(slices, pair, _, _)| {
        let counts = std::array::from_fn::<_, 2, _>(|set| options[set][slices[set]][pair[set]]);
        (
            counts[0].min(counts[1]),
            counts[0].max(counts[1]),
            *slices,
            *pair,
        )
    });

    let plan_orientation = |reverse: bool, independent_set: Option<usize>| {
        let mut slots: [Vec<Vec<Slot>>; 2] =
            std::array::from_fn(|set| (0..sets[set].len()).map(|_| Vec::new()).collect());
        let mut report = Report::default();
        let mut joints = Vec::new();
        let mut rejected_length = 0.0;
        let mut island_directions = std::collections::BTreeMap::new();
        for (slices, pair, centers, runs) in &candidates {
            let (slices, pair, centers) = (*slices, *pair, *centers);
            let Some(mid) = balanced_split(runs) else {
                continue;
            };
            let plan = |reverse| {
                let proposals = std::array::from_fn::<_, 2, _>(|set| {
                    let island = &profiles[set][slices[set]][pair[set]];
                    let cut_from_low = (set == 0) != reverse;
                    let retained = if cut_from_low {
                        [mid, runs.last().unwrap().limits[1]]
                    } else {
                        [runs[0].limits[0], mid]
                    };
                    slot(
                        island,
                        families[set],
                        geometry,
                        set,
                        centers[set],
                        mid,
                        cut_from_low,
                        retained,
                        pair[set],
                        joints.len(),
                    )
                });
                for (set, proposal) in proposals.iter().enumerate() {
                    let island = &profiles[set][slices[set]][pair[set]];
                    let earlier = &slots[set][slices[set]];
                    if !has_slot_walls(island, proposal, mid) {
                        return Err("insufficient stock at slot walls");
                    }
                    if !earlier.iter().all(|other| {
                        clears_retained_stock(proposal, other)
                            && clears_retained_stock(other, proposal)
                    }) {
                        return Err("slot interferes with another joint");
                    }
                    if verify_stock
                        && !stock_stays_connected(
                            island,
                            &earlier
                                .iter()
                                .filter(|other| other.island == proposal.island)
                                .chain(std::iter::once(proposal))
                                .collect::<Vec<_>>(),
                        )
                    {
                        return Err("slot would split the part");
                    }
                }
                Ok(proposals)
            };
            // Disconnected bodies in one section can enter the assembly from
            // different sides. Keep all slots of any one such body aligned.
            let independent_body = independent_set
                .filter(|&set| sets[set][slices[set]].body_names.len() > 1)
                .and_then(|set| profiles[set][slices[set]][pair[set]].targets.first());
            let chosen = independent_body.and_then(|body| island_directions.get(body).copied());
            let first = chosen.unwrap_or(reverse);
            let plan = plan(first).map(|slots| (slots, first)).or_else(|reason| {
                if independent_body.is_some() && chosen.is_none() {
                    plan(!first).map(|slots| (slots, !first))
                } else {
                    Err(reason)
                }
            });
            let proposals = match plan {
                Ok((proposals, reversed)) => {
                    if let Some(body) = independent_body {
                        island_directions.insert(body.clone(), reversed);
                    }
                    proposals
                }
                Err(reason) => {
                    rejected_length += runs
                        .iter()
                        .map(|run| run.limits[1] - run.limits[0])
                        .sum::<f64>();
                    report
                        .rejected
                        .push(crossing_issue(sets, profiles, slices, pair, reason));
                    continue;
                }
            };
            joints.push((slices, pair, [false; 2]));
            for (set, proposal) in proposals.into_iter().enumerate() {
                slots[set][slices[set]].push(proposal);
            }
        }
        (slots, report, joints, rejected_length)
    };

    let mut best = plan_orientation(false, None);
    for (reverse, independent) in [
        (true, None),
        (false, Some(1)),
        (true, Some(1)),
        (false, Some(0)),
        (true, Some(0)),
    ] {
        if best.1.rejected.is_empty() {
            break;
        }
        if independent.is_some_and(|set| sets[set].iter().all(|slice| slice.body_names.len() < 2)) {
            continue;
        }
        let alternate = plan_orientation(reverse, independent);
        if alternate.3 + EPSILON < best.3 {
            best = alternate;
        }
    }
    let (slots, report, joints, _) = best;
    (slots, report, joints)
}

#[derive(Default)]
pub(super) struct Report {
    pub joints: usize,
    pub unjoined: Vec<(String, Vec<String>)>,
    pub disconnected: Vec<(String, String)>,
    pub weak_parts: Vec<Value>,
    pub rejected: Vec<Value>,
    pub interferences: Vec<Value>,
    pub unchecked_crossings: u64,
    pub unchecked_bodies: Vec<String>,
}

impl Report {
    pub fn has_errors(&self) -> bool {
        !self.unjoined.is_empty()
            || !self.disconnected.is_empty()
            || !self.rejected.is_empty()
            || !self.interferences.is_empty()
            || self.unchecked_crossings > 0
    }

    fn dialog_hint(&self) -> String {
        let show_parts = |parts: &[&str]| {
            let shown = parts
                .iter()
                .copied()
                .take(12)
                .collect::<Vec<_>>()
                .join(", ");
            if parts.len() > 12 {
                format!("{shown} and {} more", parts.len() - 12)
            } else {
                shown
            }
        };
        let mut lines = Vec::new();
        if !self.unjoined.is_empty() {
            let parts = self
                .unjoined
                .iter()
                .map(|(part, _)| part.as_str())
                .collect::<Vec<_>>();
            lines.push(format!("Error: no joint on {}.", show_parts(&parts)));
        }
        if !self.disconnected.is_empty() {
            let parts = self
                .disconnected
                .iter()
                .map(|(part, _)| part.as_str())
                .collect::<Vec<_>>();
            lines.push(format!(
                "Error: separate assembly at {}.",
                show_parts(&parts)
            ));
        }
        for issue in self.rejected.iter().take(4) {
            let name = |set: usize| issue["parts"][set].as_str().unwrap_or("unknown part");
            lines.push(format!(
                "Error: {} / {}: {}.",
                name(0),
                name(1),
                issue["reason"].as_str().unwrap_or("unverified cut")
            ));
        }
        if self.rejected.len() > 4 {
            lines.push(format!("{} more crossing errors.", self.rejected.len() - 4));
        }
        let mut widths = std::collections::BTreeMap::<_, Vec<_>>::new();
        for web in &self.weak_parts {
            let width = web["width_mm"].as_f64().unwrap_or(0.0);
            let minimum = web["minimum_mm"].as_f64().unwrap_or(0.0);
            let reason = web["reason"].as_str().unwrap_or("thin web");
            let part = web["part"].as_str().unwrap_or("unknown part");
            widths
                .entry(format!("{reason}, {width:.2} mm (target {minimum:.2} mm)"))
                .or_default()
                .push(part);
        }
        let mut shown = 0;
        for (detail, parts) in widths.iter().take(3) {
            shown += parts.len();
            lines.push(format!("Warning: {}: {detail}.", show_parts(parts)));
        }
        if self.weak_parts.len() > shown {
            lines.push(format!(
                "{} more weak-stock warnings.",
                self.weak_parts.len() - shown
            ));
        }
        if lines.is_empty() {
            lines.push(format!(
                "{} planned joints passed the section checks.",
                self.joints
            ));
        }
        if self.has_errors() {
            lines.push("Adjust spacing or direction. Run verifies the solids and preserves the model for review.".into());
        } else {
            lines.push("Run checks for split stock and solid interference.".into());
        }
        let mut hint = lines.join(" ");
        if hint.len() > 1024 {
            hint.truncate(1000);
            hint.push_str(" See Messages after Run.");
        }
        hint
    }
}

pub(super) fn dialog_checks(
    params: &Value,
    body: &Value,
    [min, max]: [[f64; 3]; 2],
    thickness: f64,
) -> Option<String> {
    let source = body["name"].as_str()?;
    let directions = [
        slice_direction(params).ok()?,
        slice_direction_2(params).ok()?,
    ];
    let axes = [
        number(params, "rotation_z_deg", 90.0).ok()?,
        number(params, "set2_rotation_z_deg", 0.0).ok()?,
    ];
    let families = std::array::from_fn(|set| Family {
        normal: directions[set],
        axes: plane_axes(directions[set], axes[set]),
    });
    let kerf = nonnegative(params, "kerf_mm", 0.05).ok()?;
    let fit = number(params, "fit_tolerance_mm", 0.0).ok()?;
    let geometry = match JointGeometry::new(families[0], families[1], thickness, kerf, fit) {
        Ok(Some(geometry)) => geometry,
        Ok(None) => return Some("Error: parallel slice directions make no interlocking slots. Change Slice Direction 2.".into()),
        Err(_) => return Some("Error: the angle-adjusted slot width, fit tolerance and kerf leave no usable slot.".into()),
    };
    if params["hollow_model"].as_bool().unwrap_or(false) {
        return Some(
            "Run checks joints on the hollowed shape and keeps the model for review.".into(),
        );
    }
    let pos = |set, mode, spacing, count| {
        slice_positions(
            params,
            min,
            max,
            directions[set],
            mode,
            spacing,
            count,
            thickness,
        )
        .ok()
        .map(|(positions, _)| positions)
    };
    let offsets = [
        pos(0, "distribution", "spacing_mm", "slice_count")?,
        pos(
            1,
            "set2_distribution",
            "set2_spacing_mm",
            "set2_slice_count",
        )?,
    ];
    let omitted = [
        parse_slice_omissions(params, "omit_slices_a", offsets[0].len()).ok()?,
        parse_slice_omissions(params, "omit_slices_b", offsets[1].len()).ok()?,
    ];
    // Field hooks have a much smaller fuel limit than a preview or Run.
    let [a, b] = [0, 1].map(|set| offsets[set].len() - omitted[set].len());
    if a * b > 180 {
        return None;
    }
    let raw = commands::run(
        "model.mesh",
        &json!({"body":source,"tolerance":0.30}).to_string(),
    )
    .ok()?;
    if raw.len() > 70_000 {
        return None;
    }
    let mesh: Value = serde_json::from_str(&raw).ok()?;
    if (a + b) * mesh["triangles"].as_array()?.len() > 6_000 {
        return None;
    }
    let components = run_json("component.list", json!({"bodies":true,"compact":false})).ok()?;
    let (source_min, source_max) = bbox(body).ok()?;
    let mut mesh = mesh_geometry(&mesh, &components, source_min, source_max).ok()?;
    if let Some(scale) = size_factors(params, body).ok()? {
        let center = bbox_center(source_min, source_max);
        for point in &mut mesh.positions {
            for axis in 0..3 {
                point[axis] = center[axis] + (point[axis] - center[axis]) * scale[axis];
            }
        }
    }
    let [a, b] = [0, 1].map(|set| {
        offsets[set]
            .iter()
            .enumerate()
            .filter(|(index, _)| !omitted[set].contains(&(index + 1)))
            .map(|(index, &offset)| {
                mesh_check_slice(&mesh, families[set], ['A', 'B'][set], index + 1, offset)
            })
            .collect::<Option<Vec<_>>>()
    });
    let [a, b] = [a?, b?];
    if a.is_empty() && b.is_empty() {
        return Some("Error: both slice directions are empty after omissions.".into());
    }
    let sets = [a.as_slice(), b.as_slice()];
    let profiles = [
        profiles(sets[0], families[0], geometry.line, geometry.across[0]).ok()?,
        profiles(sets[1], families[1], geometry.line, geometry.across[1]).ok()?,
    ];
    let (slots, mut report, joints) = plan_slots(sets, &profiles, families, &geometry, false);
    let planned_pairs = joints
        .iter()
        .flat_map(|(slices, pair, _)| {
            let a = &profiles[0][slices[0]][pair[0]].targets;
            let b = &profiles[1][slices[1]][pair[1]].targets;
            a.iter()
                .flat_map(move |a| b.iter().map(move |b| (a.as_str(), b.as_str())))
        })
        .collect();
    report.joints = joints.len();
    let webs = weak_webs(&slots, &profiles, thickness, geometry.kerf);
    summarize_parts(sets, &planned_pairs, webs, &mut report);
    Some(report.dialog_hint())
}

fn mesh_check_slice(
    mesh: &MeshGeometry,
    family: Family,
    set: char,
    number: usize,
    offset: f64,
) -> Option<SliceBody> {
    let safe_offset = avoid_mesh_vertex_plane(mesh, family.normal, offset);
    let mut loops = mesh_section_loops(mesh, family.normal, family.axes, safe_offset)?;
    for contour in &mut loops {
        let mut simple = Vec::new();
        for (index, &point) in contour.iter().enumerate() {
            let a = contour[(index + contour.len() - 1) % contour.len()];
            let b = contour[(index + 1) % contour.len()];
            let det = (point[0] - a[0]) * (b[1] - a[1]) - (point[1] - a[1]) * (b[0] - a[0]);
            if det.abs() > EPSILON {
                simple.push(point);
            }
        }
        if simple.len() >= 3 {
            *contour = simple;
        }
    }
    loops.sort_by(|a, b| {
        let first = |points: &[[f64; 2]]| points.iter().map(|p| p[0]).fold(f64::INFINITY, f64::min);
        first(a).total_cmp(&first(b))
    });
    let edges: Vec<Vec<_>> = loops
        .iter()
        .map(|points| {
            points
                .iter()
                .zip(points.iter().cycle().skip(1))
                .map(|(&a, &b)| BoundarySegment { a, b })
                .collect()
        })
        .collect();
    let contains = |outer: usize, inner: usize| {
        let [x, y] = loops[inner][0];
        material_intervals(&edges[outer], y)
            .iter()
            .any(|[lo, hi]| *lo < x && x < *hi)
    };
    let depth = (0..loops.len())
        .map(|i| {
            (0..loops.len())
                .filter(|&j| i != j && contains(j, i))
                .count()
        })
        .collect::<Vec<_>>();
    let mut slice = SliceBody {
        slice_number: number,
        offset_mm: offset,
        plane_offset_mm: safe_offset,
        profile: None,
        islands: Vec::new(),
        body_names: Vec::new(),
    };
    for outer in (0..loops.len()).filter(|&i| depth[i] % 2 == 0) {
        let members = (0..loops.len())
            .filter(|&i| i == outer || (depth[i] == depth[outer] + 1 && contains(outer, i)));
        let entities = members
            .map(|i| DxfEntity {
                kind: "LWPOLYLINE".into(),
                layer: String::new(),
                pairs: std::iter::once((70, "1".into()))
                    .chain(
                        loops[i]
                            .iter()
                            .flat_map(|[x, y]| [(10, x.to_string()), (20, y.to_string())]),
                    )
                    .collect(),
            })
            .collect();
        let name = format!("{set}-{number}.{}", slice.islands.len() + 1);
        slice.islands.push(SliceIsland {
            names: vec![name.clone()],
            profile: DxfPart {
                slice: number,
                label: name.clone(),
                entities,
                min_x: 0.0,
                min_y: 0.0,
                max_x: 0.0,
                max_y: 0.0,
            },
        });
        slice.body_names.push(name);
    }
    Some(slice)
}

pub(super) fn cut_slots(
    mut sets: [&mut [SliceBody]; 2],
    families: [Family; 2],
    geometry: &JointGeometry,
    thickness: f64,
    capture_layout: bool,
    created: &mut Vec<String>,
    sketches: &mut Vec<String>,
    features: &mut Vec<String>,
) -> Result<Report, PluginError> {
    // The host can return bodies in a different order from the sketch regions.
    // Section the actual solids before assigning individual cut targets.
    for (set, slices) in sets.iter_mut().enumerate() {
        let family = families[set];
        let label = if set == 0 { 'A' } else { 'B' };
        for slice in slices.iter_mut() {
            if slice.islands.len() > 1 || slice.body_names.len() > 1 {
                let origin = family.normal.map(|axis| axis * slice.plane_offset_mm);
                capture_cut_profiles(slice, family, origin, label)?;
            }
        }
    }
    let profiles = [
        profiles(sets[0], families[0], geometry.line, geometry.across[0])?,
        profiles(sets[1], families[1], geometry.line, geometry.across[1])?,
    ];
    let (slots, mut report, mut joints) =
        plan_slots([sets[0], sets[1]], &profiles, families, geometry, true);
    let mut measured_webs = weak_webs(&slots, &profiles, thickness, geometry.kerf);

    let mut unsafe_bodies = std::collections::HashSet::new();
    for (set, (slices, slots)) in sets.iter_mut().zip(slots).enumerate() {
        let family = families[set];
        let label = if set == 0 { 'A' } else { 'B' };
        for (slice, mut slots) in slices.iter_mut().zip(slots) {
            let touched = !slots.is_empty();
            let origin = family.normal.map(|axis| axis * slice.plane_offset_mm);
            for index in 0..slots.len() {
                let (processed, remaining) = slots.split_at_mut(index + 1);
                let slot = &processed[index];
                if slot.targets.is_empty() {
                    continue;
                }
                let name = format!(
                    "Interlock {label}-{} Slot {}",
                    slice.slice_number,
                    index + 1
                );
                let profile = format!("{name} Profile");
                run_json(
                    "sketch.create",
                    json!({"plane":{"origin":origin,"x_dir":family.axes.0,"y_dir":family.axes.1},"name":profile}),
                )?;
                let cut = run_json(
                    "sketch.line",
                    json!({"points":slot.points,"closed":true,"infer":false}),
                )
                .and_then(|_| run_json(
                    "solid.extrude",
                    json!({"sketch":profile,"profiles":"all","distance":thickness + 2.0,"direction":"symmetric","operation":"cut","targets":slot.targets,"name":name}),
                ));
                let cut = cut.inspect_err(|_| {
                    let _ = commands::run("sketch.cancel", "{}");
                })?;
                let names = |field| {
                    cut.get(field)
                        .and_then(Value::as_array)
                        .into_iter()
                        .flatten()
                        .filter_map(Value::as_str)
                        .map(str::to_string)
                        .collect::<Vec<_>>()
                };
                let added = names("created_bodies");
                let removed = names("removed_bodies");
                let changed = names("changed_bodies");
                joints[slot.joint].2[set] =
                    added.is_empty() && removed.is_empty() && !changed.is_empty();
                if !added.is_empty() || !removed.is_empty() {
                    for next in remaining {
                        if next.targets.iter().any(|body| slot.targets.contains(body)) {
                            next.targets.retain(|body| !removed.contains(body));
                            next.targets.extend(added.iter().cloned());
                        }
                    }
                    slice.body_names.retain(|body| !removed.contains(body));
                    slice.body_names.extend(added.iter().cloned());
                    unsafe_bodies.extend(added.iter().cloned());
                    unsafe_bodies.extend(slot.targets.iter().cloned());
                    created.extend(added);
                }
                if slice.body_names.is_empty() {
                    return Err(PluginError::Unsupported(format!(
                        "Interlocking slots consumed {label}-{}; increase the slice spacing or angle.",
                        slice.slice_number
                    )));
                }
                sketches.push(profile);
                features.push(name);
            }
            if touched
                && (capture_layout
                    || slice
                        .body_names
                        .iter()
                        .any(|body| unsafe_bodies.contains(body)))
            {
                capture_cut_profiles(slice, family, origin, label)?;
            }
        }
    }

    let mut confirmed_pairs = std::collections::HashSet::new();
    for (number, (slices, islands, cut)) in joints.into_iter().enumerate() {
        let [a, b] = [0, 1].map(|set| &profiles[set][slices[set]][islands[set]].targets);
        if cut == [true, true] && a.iter().chain(b).all(|body| !unsafe_bodies.contains(body)) {
            report.joints += 1;
            for a in a {
                for b in b {
                    confirmed_pairs.insert((a.as_str(), b.as_str()));
                }
            }
        } else {
            report.rejected.push(crossing_issue(
                [sets[0], sets[1]],
                &profiles,
                slices,
                islands,
                "the cuts did not both leave a verified part",
            ));
            measured_webs.retain(|web| web.joints.into_iter().all(|joint| joint != number));
        }
    }
    summarize_parts(
        [sets[0], sets[1]],
        &confirmed_pairs,
        measured_webs,
        &mut report,
    );
    verify_crossings(&sets, geometry, thickness, &confirmed_pairs, &mut report)?;
    Ok(report)
}

fn crossing_issue(
    sets: [&[SliceBody]; 2],
    profiles: &[Vec<Vec<Island>>; 2],
    slices: [usize; 2],
    pair: [usize; 2],
    reason: &str,
) -> Value {
    json!({
        "bodies": [ &profiles[0][slices[0]][pair[0]].targets, &profiles[1][slices[1]][pair[1]].targets ],
        "parts": [slice_part_label('A', &sets[0][slices[0]], pair[0]), slice_part_label('B', &sets[1][slices[1]], pair[1])],
        "reason": reason,
    })
}

struct WeakWeb {
    body: String,
    joints: [usize; 2],
    width: f64,
    minimum: f64,
    reason: &'static str,
}

fn weak_webs(
    slots: &[Vec<Vec<Slot>>; 2],
    profiles: &[Vec<Vec<Island>>; 2],
    minimum: f64,
    kerf: f64,
) -> Vec<WeakWeb> {
    let mut webs = Vec::new();
    for (slots, profiles) in slots.iter().zip(profiles) {
        for (slots, islands) in slots.iter().zip(profiles) {
            for (index, slot) in slots.iter().enumerate() {
                let island = &islands[slot.island];
                let end = if slot.cut[0][1] == slot.retained[0] {
                    slot.cut[0][1]
                } else {
                    slot.cut[0][0]
                };
                let transverse = island
                    .edges
                    .iter()
                    .map(|edge| BoundarySegment {
                        a: [edge.a[1], edge.a[0]],
                        b: [edge.b[1], edge.b[0]],
                    })
                    .collect::<Vec<_>>();
                let center = (slot.cut[1][0] + slot.cut[1][1]) / 2.0;
                let mut record = |width: f64, other: usize, reason| {
                    if width < minimum - EPSILON {
                        for body in &island.targets {
                            webs.push(WeakWeb {
                                body: body.clone(),
                                joints: [slot.joint, other],
                                width: width.max(0.0),
                                minimum,
                                reason,
                            });
                        }
                    }
                };
                if let Some([low, high]) = material_intervals(&transverse, end)
                    .into_iter()
                    .find(|[a, b]| *a < center && center < *b)
                {
                    record(
                        (slot.cut[1][0] - low).min(high - slot.cut[1][1]) - kerf / 2.0,
                        slot.joint,
                        "thin slot wall",
                    );
                }
                for other in slots[..index]
                    .iter()
                    .filter(|other| other.island == slot.island)
                {
                    let along = [
                        slot.cut[0][0].max(other.cut[0][0]),
                        slot.cut[0][1].min(other.cut[0][1]),
                    ];
                    let sides = if slot.cut[1][0] < other.cut[1][0] {
                        [slot.cut[1][1], other.cut[1][0]]
                    } else {
                        [other.cut[1][1], slot.cut[1][0]]
                    };
                    if along[1] - along[0] <= EPSILON {
                        continue;
                    }
                    // Measure only a web backed by stock, rather than a gap in a concave outline.
                    let across = (sides[0] + sides[1]) / 2.0;
                    if material_intervals(&island.edges, across)
                        .iter()
                        .any(|[lo, hi]| hi.min(along[1]) - lo.max(along[0]) > EPSILON)
                    {
                        let web = sides[1] - sides[0] - kerf;
                        let reason = if web <= EPSILON {
                            "overlapping slots"
                        } else {
                            "thin web between slots"
                        };
                        record(web, other.joint, reason);
                    }
                }
            }
        }
    }
    webs
}

fn summarize_parts(
    sets: [&[SliceBody]; 2],
    pairs: &std::collections::HashSet<(&str, &str)>,
    webs: Vec<WeakWeb>,
    report: &mut Report,
) {
    use std::collections::{BTreeMap, BTreeSet};
    let mut labels = BTreeMap::new();
    for (set, slices) in ['A', 'B'].into_iter().zip(sets) {
        for slice in slices {
            for (index, island) in slice.islands.iter().enumerate() {
                let label = slice_part_label(set, slice, index);
                for name in &island.names {
                    labels.insert(name.as_str(), label.clone());
                }
            }
        }
    }

    let mut neighbors = BTreeMap::<_, Vec<_>>::new();
    for &(a, b) in pairs {
        neighbors.entry(a).or_default().push(b);
        neighbors.entry(b).or_default().push(a);
    }
    let mut pending = neighbors.keys().copied().collect::<BTreeSet<_>>();
    let mut assemblies = Vec::new();
    while let Some(seed) = pending.pop_first() {
        let mut group = vec![seed];
        let mut index = 0;
        while let Some(name) = group.get(index).copied() {
            group.extend(
                neighbors[name]
                    .iter()
                    .copied()
                    .filter(|next| pending.remove(next)),
            );
            index += 1;
        }
        assemblies.push(group);
    }
    assemblies.sort_by_key(|group| std::cmp::Reverse(group.len()));

    let mut unjoined = BTreeMap::<_, Vec<_>>::new();
    for (&name, label) in &labels {
        if !neighbors.contains_key(name) {
            unjoined
                .entry(label.clone())
                .or_default()
                .push(name.to_string());
        }
    }
    report.unjoined = unjoined.into_iter().collect();
    report.disconnected = assemblies
        .into_iter()
        .skip(1)
        .flatten()
        .filter_map(|name| {
            labels
                .get(name)
                .map(|label| (label.clone(), name.to_string()))
        })
        .collect();
    report.disconnected.sort();

    let mut weak_parts = BTreeMap::<_, WeakWeb>::new();
    for web in webs {
        let key = (web.body.clone(), web.reason);
        if weak_parts.get(&key).is_none_or(|old| web.width < old.width) {
            weak_parts.insert(key, web);
        }
    }
    report.weak_parts = weak_parts.into_values().filter_map(|web| {
        let label = labels.get(web.body.as_str())?;
        Some(json!({"part":label,"body":web.body,"reason":web.reason,"width_mm":web.width,"minimum_mm":web.minimum}))
    }).collect();
}

fn verify_crossings(
    sets: &[&mut [SliceBody]; 2],
    geometry: &JointGeometry,
    thickness: f64,
    confirmed_pairs: &std::collections::HashSet<(&str, &str)>,
    report: &mut Report,
) -> Result<(), PluginError> {
    let names = sets.each_ref().map(|slices| {
        slices
            .iter()
            .flat_map(|slice| &slice.body_names)
            .collect::<Vec<_>>()
    });
    if names[0].is_empty() || names[1].is_empty() {
        return Ok(());
    }
    let measured = run_json(
        "inspect.interference",
        json!({"bodies":names[0],"against":names[1],"budget_s":5.0}),
    )?;
    for overlap in measured["interferences"].as_array().into_iter().flatten() {
        let (Some(a), Some(b), Some(volume)) = (
            overlap["a"].as_str(),
            overlap["b"].as_str(),
            overlap["volume_mm3"].as_f64(),
        ) else {
            continue;
        };
        // At a cut joint, the slot wall strips can overlap in CAD until the
        // laser removes them. Bound that volume by their total width, stock
        // thickness and the overlap box's extent along the crossing line.
        let mut allowed_volume = 1e-4;
        if confirmed_pairs.contains(&(a, b)) || confirmed_pairs.contains(&(b, a)) {
            let bounds = &overlap["bbox"];
            let span: f64 = (0..3)
                .map(|axis| {
                    let low = bounds["min"][axis].as_f64().unwrap_or(0.0);
                    let high = bounds["max"][axis].as_f64().unwrap_or(low);
                    (high - low) * geometry.line[axis].abs()
                })
                .sum();
            allowed_volume += geometry.fit_deficit * thickness * span;
        }
        if volume > allowed_volume {
            report
                .interferences
                .push(json!({"bodies":[[a],[b]],"volume_mm3":volume}));
        }
    }
    report.interferences.sort_by(|a, b| {
        b["volume_mm3"]
            .as_f64()
            .unwrap()
            .total_cmp(&a["volume_mm3"].as_f64().unwrap())
    });
    report.unchecked_crossings = measured["pairs_not_checked"].as_u64().unwrap_or(0)
        + measured["skipped_pairs"].as_u64().unwrap_or(0);
    for pair in measured["unchecked"].as_array().into_iter().flatten() {
        if let (Some(a), Some(b)) = (pair["a"].as_str(), pair["b"].as_str()) {
            report
                .unchecked_bodies
                .extend([a.to_string(), b.to_string()]);
        }
    }
    Ok(())
}

fn capture_cut_profiles(
    slice: &mut SliceBody,
    family: Family,
    origin: [f64; 3],
    label: char,
) -> Result<(), PluginError> {
    let mut islands = Vec::new();
    for body in &slice.body_names {
        let sketch = format!("Interlock {label}-{} Export Section", slice.slice_number);
        let fitted = read_cut_section(&sketch, family, origin, slice.slice_number, |sketch| {
            run_json("sketch.fit_curves_to_section", json!({"body":body}))?;
            let loose = run_json("sketch.loose_ends", json!({"sketch":sketch}))?;
            if loose["open"]
                .as_array()
                .is_some_and(|ends| !ends.is_empty())
            {
                return Err(invalid(
                    "section",
                    "the fitted cut section has open endpoints",
                ));
            }
            Ok(())
        });
        let parts = match fitted {
            Ok(parts) if !parts.is_empty() => parts,
            Err(error) if !is_invalid_section_error(&error) => return Err(error),
            _ => {
                let design = run_json(
                    "document.inspect",
                    json!({"bodies":true,"measure":true,"timeline":false}),
                )?;
                let entry = design["bodies"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .find(|entry| entry["name"].as_str() == Some(body))
                    .ok_or_else(|| {
                        invalid("body", format!("cut slice body `{body}` was not found"))
                    })?;
                let (min, max) = bbox(entry)?;
                let value = run_json("model.mesh", json!({"body":body,"tolerance":0.01}))?;
                let components =
                    run_json("component.list", json!({"bodies":true,"compact":false}))?;
                let mesh = mesh_geometry(&value, &components, min, max)?;
                let offset = avoid_mesh_vertex_plane(&mesh, family.normal, slice.plane_offset_mm);
                let loops = mesh_section_loops(&mesh, family.normal, family.axes, offset)
                    .ok_or_else(|| {
                        invalid(
                            "section",
                            format!(
                                "could not recover the cut profile for {label}-{}",
                                slice.slice_number
                            ),
                        )
                    })?;
                read_cut_section(&sketch, family, origin, slice.slice_number, |_| {
                    for points in loops {
                        run_json(
                            "sketch.line",
                            json!({"points":points,"closed":true,"infer":false}),
                        )?;
                    }
                    Ok(())
                })?
            }
        };
        if parts.is_empty() {
            return Err(PluginError::Unsupported(format!(
                "Interlock {label}-{} left no exportable profile for {body}",
                slice.slice_number
            )));
        }
        islands.extend(parts.into_iter().map(|profile| SliceIsland {
            names: vec![body.clone()],
            profile,
        }));
    }
    slice.islands = islands;
    Ok(())
}

fn read_cut_section(
    sketch: &str,
    family: Family,
    origin: [f64; 3],
    slice_number: usize,
    draw: impl FnOnce(&str) -> Result<(), PluginError>,
) -> Result<Vec<DxfPart>, PluginError> {
    run_json(
        "sketch.create",
        json!({"plane":{"origin":origin,"x_dir":family.axes.0,"y_dir":family.axes.1},"name":sketch}),
    )?;
    let section = (|| {
        draw(sketch)?;
        let detail = run_json("sketch.inspect", json!({"sketch":sketch}))?;
        let indices = material_profile_indices(&detail)?;
        let (_, parts) = sketch_profile_parts(&detail, slice_number, Some(&indices))?;
        Ok(parts)
    })();
    let _ = commands::run("sketch.cancel", "{}");
    section
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interlock_splits_occupied_length_across_a_gap() {
        let runs = [
            SharedRun {
                limits: [-6.0, -4.0],
                islands: [0, 0],
            },
            SharedRun {
                limits: [1.0, 7.0],
                islands: [0, 0],
            },
        ];
        assert_eq!(balanced_split(&runs), Some(3.0));
        assert_eq!(balanced_split(&[]), None);
    }
    #[test]
    fn interlock_balances_small_islands_independently() {
        let pairs = mating_pairs(vec![
            SharedRun {
                limits: [-40.0, -4.0],
                islands: [0, 0],
            },
            SharedRun {
                limits: [2.0, 4.0],
                islands: [0, 1],
            },
        ]);
        assert_eq!(balanced_split(&pairs[&[0, 0]]), Some(-22.0));
        assert_eq!(balanced_split(&pairs[&[0, 1]]), Some(3.0));
    }

    #[test]
    fn interlock_rejects_slots_that_separate_remaining_stock() {
        let corners = [[0.0, 0.0], [10.0, 0.0], [10.0, 6.0], [0.0, 6.0]];
        let island = Island {
            edges: (0..4)
                .map(|i| BoundarySegment {
                    a: corners[i],
                    b: corners[(i + 1) % 4],
                })
                .collect(),
            targets: Vec::new(),
        };
        let mut notch = Slot {
            island: 0,
            joint: 0,
            cut: [[-1.0, 5.0], [2.0, 4.0]],
            retained: [5.0, 10.0],
            points: [[0.0; 2]; 4],
            targets: Vec::new(),
        };
        assert!(stock_stays_connected(&island, &[&notch]));
        notch.cut[0][1] = 11.0;
        assert!(!stock_stays_connected(&island, &[&notch]));
    }
}
