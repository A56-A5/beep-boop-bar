use std::fs;
use std::io::Write;
use std::path::Path;

pub fn color_hex(color: &str) -> &'static str {
    match color {
        "green" | "idle" | "sleeping" | "done" => "#4ed944",
        "yellow" | "waiting" | "coffee" => "#ffd24a",
        _ => "#e14b4b",
    }
}

// Pixel-art circle used by the original single-light assets. Kept as rects so
// a lone instance still looks like the hand-drawn traffic light.
const PIXEL_RECTS: [(i64, i64, i64, i64); 16] = [
    (5, 1, 6, 1),
    (3, 2, 10, 1),
    (2, 3, 12, 2),
    (1, 5, 14, 6),
    (2, 11, 12, 2),
    (3, 13, 10, 1),
    (5, 14, 6, 1),
    (5, 3, 6, 1),
    (4, 4, 8, 1),
    (3, 5, 10, 1),
    (3, 6, 10, 4),
    (3, 10, 10, 1),
    (4, 11, 8, 1),
    (5, 12, 6, 1),
    (5, 5, 6, 5),
    (6, 4, 1, 1),
];

fn document(inner: &str) -> String {
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"16\" height=\"16\" \
         viewBox=\"0 0 16 16\">\n{}\n</svg>\n",
        inner
    )
}

fn pixel_circle(color: &str) -> String {
    let fill = color_hex(color);
    let rects: Vec<String> = PIXEL_RECTS
        .iter()
        .map(|(x, y, w, h)| {
            format!("  <rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" fill=\"{}\"/>", x, y, w, h, fill)
        })
        .collect();
    document(&rects.join("\n"))
}

/// One wedge per instance, starting at the top and going clockwise.
fn pie(colors: &[&str]) -> String {
    let count = colors.len() as f64;
    let center = 8.0f64;
    let radius = 7.0f64;
    let step = 360.0 / count;
    let gap = (20.0f64).min(step * 0.22);
    let half_gap = (gap / 2.0).to_radians();
    let span = step - gap;

    let mut wedges = Vec::with_capacity(colors.len());
    for (index, color) in colors.iter().enumerate() {
        let start = (-90.0 + step * index as f64).to_radians() + half_gap;
        let end = (-90.0 + step * (index as f64 + 1.0)).to_radians() - half_gap;
        let start_x = center + radius * start.cos();
        let start_y = center + radius * start.sin();
        let end_x = center + radius * end.cos();
        let end_y = center + radius * end.sin();
        let large_arc = if span > 180.0 { 1 } else { 0 };
        let path = format!(
            "M 8 8 L {:.4} {:.4} A 7 7 0 {} 1 {:.4} {:.4} Z",
            start_x, start_y, large_arc, end_x, end_y
        );
        wedges.push(format!("  <path d=\"{}\" fill=\"{}\"/>", path, color_hex(color)));
    }
    document(&wedges.join("\n"))
}

pub fn render_svg(colors: &[&str]) -> String {
    if colors.is_empty() {
        return document("");
    }
    if colors.len() == 1 {
        return pixel_circle(colors[0]);
    }
    pie(colors)
}

pub fn write_svg(path: &Path, colors: &[&str]) {
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let content = render_svg(colors);
    let tmp = path.with_extension(format!("svg.tmp-{}", std::process::id()));
    match fs::File::create(&tmp) {
        Ok(mut handle) => {
            if handle.write_all(content.as_bytes()).is_ok() {
                let _ = fs::rename(&tmp, path);
            } else {
                let _ = fs::remove_file(&tmp);
            }
        }
        Err(_) => {}
    }
}
