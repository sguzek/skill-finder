use ab_glyph::{Font, FontRef, PxScale, ScaleFont, point};
use std::fs::File;
use std::io::BufWriter;
use std::path::Path;

const WIDTH: usize = 1280;
const HEIGHT: usize = 720;

fn main() {
    let mut args = std::env::args().skip(1);
    if let Some(flag) = args.next() {
        if flag == "--screenshot" {
            let Some(path) = args.next() else {
                eprintln!("Give --screenshot a PNG file path.");
                std::process::exit(2);
            };
            if let Err(error) = screenshot(Path::new(&path)) {
                eprintln!("Cannot save screenshot at {path}: {error}");
                std::process::exit(1);
            }
            return;
        }
        eprintln!("Unknown option: {flag}. Use --screenshot <file.png>.");
        std::process::exit(2);
    }
    print!("{}", include_str!("../TYPES.md"));
}

fn screenshot(path: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let font = FontRef::try_from_slice(epaint_default_fonts::HACK_REGULAR)?;
    let mut pixels = vec![248_u8; WIDTH * HEIGHT * 3];
    fill_rect(&mut pixels, 0, 0, WIDTH, 100, [22, 36, 58]);
    draw_text(
        &mut pixels,
        &font,
        38.0,
        48,
        65,
        "Rust types for your JSON files",
        [255, 255, 255],
    );
    draw_text(&mut pixels, &font, 23.0, 50, 145, "Config", [24, 79, 125]);
    draw_text(
        &mut pixels,
        &font,
        18.0,
        50,
        180,
        "SkillsConfig + EmbeddingConfig + OutputConfig",
        [34, 44, 59],
    );
    draw_text(
        &mut pixels,
        &font,
        16.0,
        50,
        209,
        "A struct groups named values. An enum limits provider choices.",
        [67, 77, 89],
    );
    draw_text(
        &mut pixels,
        &font,
        23.0,
        50,
        270,
        "skills.json",
        [24, 79, 125],
    );
    draw_text(
        &mut pixels,
        &font,
        18.0,
        50,
        305,
        "Vec<SkillRecord>  =  an array of skill records",
        [34, 44, 59],
    );
    draw_text(
        &mut pixels,
        &font,
        16.0,
        50,
        334,
        "Each record has name, description, file, embedding, nested, duplicate.",
        [67, 77, 89],
    );
    draw_text(
        &mut pixels,
        &font,
        23.0,
        50,
        395,
        "manifest.json",
        [24, 79, 125],
    );
    draw_text(
        &mut pixels,
        &font,
        18.0,
        50,
        430,
        "Manifest  =  version, model settings, time, counts, MD5 hashes",
        [34, 44, 59],
    );
    draw_text(
        &mut pixels,
        &font,
        16.0,
        50,
        459,
        "BTreeMap<String, String> pairs source paths with MD5 hashes.",
        [67, 77, 89],
    );
    draw_text(
        &mut pixels,
        &font,
        18.0,
        50,
        535,
        "Option<T>: optional    Vec<T>: array    f32: decimal number",
        [34, 44, 59],
    );
    draw_text(
        &mut pixels,
        &font,
        16.0,
        50,
        573,
        "Serde reads and writes JSON. SearchResult has score, but no embedding.",
        [67, 77, 89],
    );
    draw_text(
        &mut pixels,
        &font,
        15.0,
        50,
        654,
        "Full definitions and example: app/TYPES.md",
        [24, 79, 125],
    );

    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let file = BufWriter::new(File::create(path)?);
    let mut encoder = png::Encoder::new(file, WIDTH as u32, HEIGHT as u32);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header()?.write_image_data(&pixels)?;
    Ok(())
}

fn fill_rect(
    pixels: &mut [u8],
    left: usize,
    top: usize,
    width: usize,
    height: usize,
    rgb: [u8; 3],
) {
    for y in top..(top + height).min(HEIGHT) {
        for x in left..(left + width).min(WIDTH) {
            let i = (y * WIDTH + x) * 3;
            pixels[i..i + 3].copy_from_slice(&rgb);
        }
    }
}

fn draw_text(
    pixels: &mut [u8],
    font: &FontRef<'_>,
    size: f32,
    x: i32,
    baseline: i32,
    text: &str,
    color: [u8; 3],
) {
    let scaled = font.as_scaled(PxScale::from(size));
    let mut cursor = x as f32;
    for character in text.chars() {
        let id = scaled.glyph_id(character);
        let glyph = id.with_scale_and_position(size, point(cursor, baseline as f32));
        if let Some(outlined) = font.outline_glyph(glyph) {
            let bounds = outlined.px_bounds();
            outlined.draw(|gx, gy, coverage| {
                let px = bounds.min.x as i32 + gx as i32;
                let py = bounds.min.y as i32 + gy as i32;
                if px < 0 || py < 0 || px >= WIDTH as i32 || py >= HEIGHT as i32 {
                    return;
                }
                let offset = (py as usize * WIDTH + px as usize) * 3;
                for channel in 0..3 {
                    let background = pixels[offset + channel] as f32;
                    pixels[offset + channel] =
                        (background * (1.0 - coverage) + color[channel] as f32 * coverage) as u8;
                }
            });
        }
        cursor += scaled.h_advance(id);
    }
}
