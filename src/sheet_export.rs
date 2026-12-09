use std::fmt::Write;

use super::{
    PackSheet, PluginError, boundary_segments, distance2, invalid, placement_point,
    utilization_percent,
};

const POINTS_PER_MM: f64 = 72.0 / 25.4;
const LABEL_RGB: &str = "0.141176 0.454902 0.286275";

enum Cut {
    Polygon(Vec<[f64; 2]>),
    Circle { center: [f64; 2], radius: f64 },
}

struct Label {
    text: String,
    center: [f64; 2],
    height: f64,
    rotated: bool,
}

impl Label {
    fn courier_text(&self) -> (String, f64, f64) {
        let mut encoded = String::new();
        // Assembly IDs are ASCII. Courier has fixed 0.6 em advance and 0.562 em cap height.
        for byte in self.text.bytes() {
            write!(encoded, "{byte:02X}").unwrap();
        }
        let x = -0.3 * self.height * self.text.len() as f64;
        let y = -0.281 * self.height;
        (encoded, x, y)
    }
}

#[derive(Default)]
struct Sheet {
    cuts: Vec<(bool, Cut)>,
    labels: Vec<Label>,
}

pub(super) struct Layout {
    width: f64,
    height: f64,
    sheets: Vec<Sheet>,
}

impl Layout {
    pub(super) fn new(sheets: &[PackSheet], width: f64, height: f64) -> Result<Self, PluginError> {
        let mut pages = Vec::new();
        for packed in sheets {
            let mut sheet = Sheet::default();
            for placement in &packed.placements {
                let part = &placement.part;
                let path_error = || {
                    invalid(
                        "section",
                        format!("Part {} has an open or invalid cut path", part.label),
                    )
                };
                for (layer, hole) in [("OUTLINE", false), ("HOLES", true)] {
                    let entities = || part.entities.iter().filter(|entity| entity.layer == layer);
                    for entity in entities().filter(|entity| entity.kind == "CIRCLE") {
                        let value = |code| {
                            entity
                                .pairs
                                .iter()
                                .find(|pair| pair.0 == code)?
                                .1
                                .parse::<f64>()
                                .ok()
                        };
                        let x = value(10).ok_or_else(path_error)?;
                        let y = value(20).ok_or_else(path_error)?;
                        let radius = value(40)
                            .filter(|r| r.is_finite() && *r > 0.0)
                            .ok_or_else(path_error)?;
                        sheet.cuts.push((
                            hole,
                            Cut::Circle {
                                center: placement_point(placement, [x, y]),
                                radius,
                            },
                        ));
                    }
                    let mut edges =
                        boundary_segments(entities().filter(|entity| entity.kind != "CIRCLE"))?;
                    while let Some(edge) = edges.pop() {
                        let mut vertices = vec![edge.a, edge.b];
                        let mut end = edge.b;
                        while distance2(edge.a, end) > 1e-10 {
                            let index = edges
                                .iter()
                                .position(|next| {
                                    distance2(next.a, end) <= 1e-10
                                        || distance2(next.b, end) <= 1e-10
                                })
                                .ok_or_else(path_error)?;
                            let next = edges.swap_remove(index);
                            end = if distance2(next.a, end) <= 1e-10 {
                                next.b
                            } else {
                                next.a
                            };
                            vertices.push(end);
                        }
                        vertices.pop();
                        if vertices.len() < 3 {
                            return Err(path_error());
                        }
                        sheet.cuts.push((
                            hole,
                            Cut::Polygon(
                                vertices
                                    .into_iter()
                                    .map(|point| placement_point(placement, point))
                                    .collect(),
                            ),
                        ));
                    }
                }
                for entity in part.entities.iter().filter(|entity| entity.kind == "TEXT") {
                    let value = |code| {
                        entity
                            .pairs
                            .iter()
                            .find(|pair| pair.0 == code)
                            .map(|p| p.1.as_str())
                    };
                    let number = |code| value(code)?.parse::<f64>().ok();
                    if let (Some(text), Some(x), Some(y), Some(height)) =
                        (value(1), number(10), number(20), number(40))
                    {
                        sheet.labels.push(Label {
                            text: text.into(),
                            center: placement_point(placement, [x, y]),
                            height,
                            rotated: placement.rotate,
                        });
                    }
                }
            }
            pages.push(sheet);
        }
        Ok(Self {
            width,
            height,
            sheets: pages,
        })
    }

    pub(super) fn svg(&self, margin: f64, usage: &[Option<f64>]) -> Vec<u8> {
        let (w, h) = (self.width, self.height);
        let pad = (w.min(h) * 0.04).clamp(8.0, 24.0);
        let pitch = h + pad * 2.5;
        let width = w + pad * 2.0;
        let height = pitch * self.sheets.len() as f64 + pad;
        let mut svg = format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="100%" viewBox="0 0 {width} {height}" role="img"><title>Stacked slice sheet layout</title><rect width="{width}" height="{height}" fill="#eef2f6"/>"##
        );
        for (i, sheet) in self.sheets.iter().enumerate() {
            let top = i as f64 * pitch + pad * 1.5;
            let info = utilization_percent(usage[i], w * h)
                .map_or_else(String::new, |percent| format!(" | {percent:.1}% utilized"));
            write!(svg, r##"<g transform="translate({pad} {top})"><text y="{}" font-family="sans-serif" font-size="{}" fill="#192b3a">Sheet {} of {} | {w} × {h} mm{info}</text><rect width="{w}" height="{h}" fill="white" stroke="#718496" stroke-width="0.35"/><rect x="{margin}" y="{margin}" width="{}" height="{}" fill="none" stroke="#a9b5c3" stroke-width="0.35" stroke-dasharray="2 2"/>"##, -pad * 0.45, pad * 0.53, i + 1, self.sheets.len(), w - 2.0 * margin, h - 2.0 * margin).unwrap();
            for (hole, cut) in &sheet.cuts {
                let color = if *hole { "#185abd" } else { "#bd2830" };
                match cut {
                    Cut::Circle {
                        center: [x, y],
                        radius,
                    } => {
                        write!(svg, r#"<circle cx="{x}" cy="{}" r="{radius}" fill="none" stroke="{color}" stroke-width="0.35"/>"#, h-y).unwrap();
                    }
                    Cut::Polygon(points) => {
                        write!(
                            svg,
                            r#"<polygon fill="none" stroke="{color}" stroke-width="0.35" points=""#
                        )
                        .unwrap();
                        for [x, y] in points {
                            write!(svg, "{x},{} ", h - y).unwrap();
                        }
                        svg.push('"');
                        svg.push_str("/>");
                    }
                }
            }
            for Label {
                text,
                center: [x, y],
                height,
                rotated,
            } in &sheet.labels
            {
                let y = h - y;
                let angle = if *rotated { -90 } else { 0 };
                let text = text
                    .replace('&', "&amp;")
                    .replace('<', "&lt;")
                    .replace('>', "&gt;");
                write!(svg, r##"<text x="{x}" y="{y}" transform="rotate({angle} {x} {y})" text-anchor="middle" dominant-baseline="central" font-family="sans-serif" font-size="{height}" fill="#247449">{text}</text>"##).unwrap();
            }
            svg.push_str("</g>");
        }
        svg.push_str("</svg>");
        svg.into_bytes()
    }

    pub(super) fn pdf(&self) -> Result<Vec<u8>, PluginError> {
        let (width, height) = (self.width * POINTS_PER_MM, self.height * POINTS_PER_MM);
        if width.max(height) > 14_400.0 {
            return Err(invalid(
                "export_pdf",
                "PDF sheet dimensions must be at most 5,080 mm per side",
            ));
        }
        let mut objects = vec!["<< /Type /Catalog /Pages 2 0 R >>".to_string()];
        let kids = (0..self.sheets.len())
            .map(|i| format!("{} 0 R", 3 + i * 2))
            .collect::<Vec<_>>()
            .join(" ");
        objects.push(format!(
            "<< /Type /Pages /Count {} /Kids [{kids}] >>",
            self.sheets.len()
        ));
        let font_id = 3 + self.sheets.len() * 2;
        for sheet in &self.sheets {
            let content_id = objects.len() + 2;
            objects.push(format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {width:.8} {height:.8}] /Resources << /Font << /F1 {font_id} 0 R >> >> /Contents {content_id} 0 R >>"));
            let mut content = format!(
                "q
{POINTS_PER_MM:.10} 0 0 {POINTS_PER_MM:.10} 0 0 cm
0.1 w
"
            );
            for (hole, cut) in &sheet.cuts {
                content.push_str(if *hole {
                    "0 0 1 RG
"
                } else {
                    "1 0 0 RG
"
                });
                cut.write_pdf(&mut content);
            }
            for label in &sheet.labels {
                let [x, y] = label.center;
                let (text, offset_x, offset_y) = label.courier_text();
                let matrix = if label.rotated { "0 1 -1 0" } else { "1 0 0 1" };
                writeln!(
                    content,
                    "{LABEL_RGB} rg BT /F1 {:.8} Tf {matrix} {x:.8} {y:.8} Tm {offset_x:.8} {offset_y:.8} Td <{text}> Tj ET",
                    label.height
                )
                .unwrap();
            }
            content.push_str(
                "Q
",
            );
            objects.push(format!(
                "<< /Length {} >>
stream
{content}endstream",
                content.len()
            ));
        }
        objects.push("<< /Type /Font /Subtype /Type1 /BaseFont /Courier >>".into());
        let mut pdf = String::from(
            "%PDF-1.7
",
        );
        let mut offsets = Vec::new();
        for (i, object) in objects.iter().enumerate() {
            offsets.push(pdf.len());
            write!(
                pdf,
                "{} 0 obj
{object}
endobj
",
                i + 1
            )
            .unwrap();
        }
        let xref = pdf.len();
        write!(
            pdf,
            "xref
0 {}
0000000000 65535 f\x20
",
            offsets.len() + 1
        )
        .unwrap();
        for offset in offsets {
            writeln!(pdf, "{offset:010} 00000 n ").unwrap();
        }
        write!(
            pdf,
            "trailer
<< /Size {} /Root 1 0 R >>
startxref
{xref}
%%EOF
",
            objects.len() + 1
        )
        .unwrap();
        Ok(pdf.into_bytes())
    }

    pub(super) fn eps(&self) -> impl Iterator<Item = Vec<u8>> + '_ {
        let (width, height) = (self.width * POINTS_PER_MM, self.height * POINTS_PER_MM);
        self.sheets.iter().map(move |sheet| {
            let mut eps = format!(
                "%!PS-Adobe-3.0 EPSF-3.0
%%BoundingBox: 0 0 {:.0} {:.0}
%%HiResBoundingBox: 0 0 {width:.8} {height:.8}
%%EndComments
gsave
{POINTS_PER_MM:.10} {POINTS_PER_MM:.10} scale
0.1 setlinewidth
",
                width.ceil(),
                height.ceil()
            );
            for (hole, cut) in &sheet.cuts {
                eps.push_str(if *hole {
                    "0 0 1 setrgbcolor
"
                } else {
                    "1 0 0 setrgbcolor
"
                });
                eps.push_str(
                    "newpath
",
                );
                match cut {
                    Cut::Circle {
                        center: [x, y],
                        radius,
                    } => {
                        writeln!(eps, "{x:.8} {y:.8} {radius:.8} 0 360 arc").unwrap();
                    }
                    Cut::Polygon(points) => {
                        for (i, [x, y]) in points.iter().enumerate() {
                            writeln!(
                                eps,
                                "{x:.8} {y:.8} {}",
                                if i == 0 { "moveto" } else { "lineto" }
                            )
                            .unwrap();
                        }
                    }
                }
                eps.push_str(
                    "closepath stroke
",
                );
            }
            for label in &sheet.labels {
                let [x, y] = label.center;
                let angle = if label.rotated { 90 } else { 0 };
                let (text, offset_x, offset_y) = label.courier_text();
                writeln!(
                    eps,
                    "gsave {LABEL_RGB} setrgbcolor {x:.8} {y:.8} translate {angle} rotate /Courier findfont {:.8} scalefont setfont newpath {offset_x:.8} {offset_y:.8} moveto <{text}> show grestore",
                    label.height
                )
                .unwrap();
            }
            eps.push_str(
                "grestore
showpage
%%EOF
",
            );
            eps.into_bytes()
        })
    }
}

impl Cut {
    fn write_pdf(&self, out: &mut String) {
        match self {
            Self::Polygon(points) => {
                for (i, [x, y]) in points.iter().enumerate() {
                    writeln!(out, "{x:.8} {y:.8} {}", if i == 0 { "m" } else { "l" }).unwrap();
                }
            }
            Self::Circle {
                center: [x, y],
                radius: r,
            } => {
                // Eight cubic arcs keep the radial error below 0.000005 × radius.
                let angle = std::f64::consts::FRAC_PI_4;
                let tangent = (4.0 / 3.0) * (angle / 4.0).tan();
                writeln!(out, "{:.8} {y:.8} m", x + r).unwrap();
                for i in 0..8 {
                    let (sa, ca) = (angle * i as f64).sin_cos();
                    let (sb, cb) = (angle * (i + 1) as f64).sin_cos();
                    writeln!(
                        out,
                        "{:.8} {:.8} {:.8} {:.8} {:.8} {:.8} c",
                        x + r * (ca - tangent * sa),
                        y + r * (sa + tangent * ca),
                        x + r * (cb + tangent * sb),
                        y + r * (sb - tangent * cb),
                        x + r * cb,
                        y + r * sb
                    )
                    .unwrap();
                }
            }
        }
        out.push_str(
            "h S
",
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{DxfEntity, DxfPart, Placement, circle_entity, text_entity};

    #[test]
    fn layout_formats_share_closed_paths_and_sheet_sizes() {
        let path = DxfEntity {
            kind: "LWPOLYLINE".into(),
            layer: "OUTLINE".into(),
            pairs: [
                (70, "1"),
                (10, "0"),
                (20, "0"),
                (10, "100"),
                (20, "0"),
                (10, "100"),
                (20, "80"),
                (10, "0"),
                (20, "80"),
            ]
            .into_iter()
            .map(|(code, value)| (code, value.into()))
            .collect(),
        };
        let part = DxfPart {
            slice: 1,
            label: "A-1".into(),
            entities: vec![
                path,
                circle_entity([50.0, 40.0], 10.0),
                text_entity("A-1", [25.0, 40.0], 10.0),
            ],
            min_x: 0.0,
            min_y: 0.0,
            max_x: 100.0,
            max_y: 80.0,
        };
        let sheets: Vec<_> = [false, true]
            .into_iter()
            .map(|rotate| PackSheet {
                placements: vec![Placement {
                    part: part.clone(),
                    x: 5.0,
                    y: 5.0,
                    rotate,
                }],
                ..PackSheet::default()
            })
            .collect();
        let layout = Layout::new(&sheets, 400.0, 600.0).unwrap();
        let svg = layout.svg(5.0, &[Some(7900.0); 2]);
        let pdf = layout.pdf().unwrap();
        let eps: Vec<_> = layout.eps().collect();
        let svg_text = std::str::from_utf8(&svg).unwrap();
        assert_eq!(svg_text.matches("<polygon ").count(), 2);
        assert!(svg_text.contains("rotate(-90 45 570)"));
        let pdf_text = std::str::from_utf8(&pdf).unwrap();
        assert_eq!(
            pdf_text
                .matches("/MediaBox [0 0 1133.85826772 1700.78740157]")
                .count(),
            2
        );
        assert_eq!(pdf_text.matches("h S").count(), 4);
        assert_eq!(pdf_text.matches("<412D31> Tj").count(), 2);
        assert!(pdf_text.contains("1 0 0 1 30.00000000 45.00000000 Tm"));
        assert!(pdf_text.contains("0 1 -1 0 45.00000000 30.00000000 Tm"));
        for (page, angle) in eps.iter().zip([0, 90]) {
            let text = std::str::from_utf8(page).unwrap();
            assert!(text.contains("%%BoundingBox: 0 0 1134 1701"));
            assert!(text.contains("%%HiResBoundingBox: 0 0 1133.85826772 1700.78740157"));
            assert_eq!(text.matches("closepath stroke").count(), 2);
            assert!(text.contains(&format!("translate {angle} rotate /Courier")));
            assert!(text.contains("<412D31> show"));
        }
        if let Some(dir) = std::env::var_os("STACKED_SLICE_TEST_OUTPUT") {
            let dir = std::path::PathBuf::from(dir);
            std::fs::write(dir.join("layout.svg"), svg).unwrap();
            std::fs::write(dir.join("layout.pdf"), pdf).unwrap();
            for (i, page) in eps.iter().enumerate() {
                std::fs::write(dir.join(format!("sheet-{}.eps", i + 1)), page).unwrap();
            }
        }
    }
}
