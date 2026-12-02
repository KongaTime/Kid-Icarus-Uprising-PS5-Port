//! Builds the PS5 title menu's pictures into one file the PS5 build embeds.
//!
//! cargo run --example ps5_menu_assets -- kiu/ps5/menu/title.webp C:/Windows/Fonts/palabi.ttf kiu/ps5/menu/menu-assets.bin
//!
//! Sprites are RGBA, premultiplied, in sRGB. The layout is drawn for a 1920x1080 screen
//! and scaled to the display at run time. The file is: "KIUM", a u32 count, then per
//! sprite a u8 name length, the name, u32 width, u32 height and the pixels.

use ab_glyph::{Font, FontRef, PxScale, ScaleFont};
use image::{imageops, Rgba, RgbaImage};

const WIDTH: u32 = 1920;
const HEIGHT: u32 = 1080;
/// The glass panel the rows are drawn on, covering the menu in the art: left, top, right, bottom.
pub const PANEL: [u32; 4] = [40, 455, 770, 890];

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let [_, art, font, out] = &args[..] else {
        eprintln!("usage: ps5_menu_assets <art> <font.ttf> <out.bin>");
        std::process::exit(2);
    };
    // the title art, or a plain navy-to-sky gradient when there is none
    let art = match image::open(art) {
        Ok(image) => image.to_rgba8(),
        Err(error) => {
            eprintln!("no title art ({error}); using a plain backdrop");
            RgbaImage::from_fn(WIDTH, HEIGHT, |_, y| {
                let t = y as f32 / HEIGHT as f32;
                Rgba([(18.0 + 60.0 * t) as u8, (34.0 + 90.0 * t) as u8, (90.0 + 120.0 * t) as u8, 255])
            })
        }
    };
    let font_data = std::fs::read(font).expect("read the font");
    let font = FontRef::try_from_slice(&font_data).expect("parse the font");

    let mut sprites: Vec<(String, RgbaImage)> = Vec::new();
    sprites.push(("background".into(), background(&art)));
    sprites.push(("bar".into(), bar(660, 86)));
    for (name, text, size) in [
        ("play", "PLAY", 64.0),
        ("settings", "SETTINGS", 64.0),
        ("exit", "EXIT", 64.0),
        ("marker", ">", 64.0),
        ("resolution", "RESOLUTION", 44.0),
        ("aiming", "AIMING", 44.0),
        ("back", "BACK", 44.0),
        ("res-4k", "4K", 44.0),
        ("res-1440p", "1440p", 44.0),
        ("left", "<", 44.0),
        ("right", ">", 44.0),
        ("loading", "LOADING...", 60.0),
        ("hint-main", "CROSS  SELECT", 30.0),
        ("hint-settings", "LEFT / RIGHT  CHANGE      CIRCLE  BACK", 30.0),
        ("note-gyro", "In battle, press L3 + R3 together to turn gyro aiming on or off", 27.0),
    ] {
        sprites.push((name.into(), text_sprite(&font, text, size)));
    }
    sprites.push(("toast-gyro-on".into(), toast(&font, "GYRO ON", true)));
    sprites.push(("toast-gyro-off".into(), toast(&font, "GYRO OFF", false)));
    sprites.push(("toast-both-screens".into(), toast(&font, "BOTH SCREENS", true)));
    sprites.push(("toast-top-screen".into(), toast(&font, "TOP SCREEN", false)));
    // the on-screen keyboard: a panel, the text field, keys plain and lit,
    // labels, and a sprite per character it types (glyph-XX, the code in hex,
    // drawn at 44 px so a glyph's advance is its width less 30)
    let navy = ([40.0, 70.0, 140.0], [16.0, 30.0, 74.0]);
    let gold = ([252.0, 214.0, 112.0], [214.0, 150.0, 40.0]);
    sprites.push(("kb-panel".into(), tile(1040, 660, 34.0, navy, [190.0, 215.0, 255.0], 0.93)));
    sprites.push(("kb-field".into(), tile(840, 92, 22.0, ([10.0, 18.0, 44.0], [20.0, 34.0, 70.0]), [250.0, 208.0, 96.0], 0.97)));
    sprites.push(("kb-key".into(), tile(84, 84, 16.0, navy, [150.0, 180.0, 235.0], 0.97)));
    sprites.push(("kb-key-lit".into(), tile(84, 84, 16.0, gold, [255.0, 245.0, 200.0], 1.0)));
    sprites.push(("kb-wide".into(), tile(262, 84, 18.0, navy, [150.0, 180.0, 235.0], 0.97)));
    sprites.push(("kb-wide-lit".into(), tile(262, 84, 18.0, gold, [255.0, 245.0, 200.0], 1.0)));
    for (name, text, size) in [
        ("kb-title", "ENTER TEXT", 50.0),
        ("kb-hint", "CROSS TYPE    CIRCLE DELETE    TRIANGLE SPACE    L1 SHIFT    OPTIONS DONE", 22.0),
        ("kb-shift", "SHIFT", 34.0),
        ("kb-space", "SPACE", 34.0),
        ("kb-delete", "DELETE", 34.0),
        ("kb-ok", "OK", 34.0),
    ] {
        sprites.push((name.into(), text_sprite(&font, text, size)));
    }
    sprites.push(("cursor".into(), cursor(56)));
    // the achievement banner, its header, and each achievement's name and description
    let banner = achievement_banner(900, 172);
    // the emblem alone for the list: gold when earned, grey and dark when not
    let emblem = imageops::crop_imm(&banner, 12, 6, 160, 160).to_image();
    let mut locked = emblem.clone();
    for pixel in locked.pixels_mut() {
        let grey = (pixel[0] as f32 * 0.3 + pixel[1] as f32 * 0.59 + pixel[2] as f32 * 0.11) * 0.55;
        for c in 0..3 {
            pixel[c] = grey.round() as u8;
        }
    }
    sprites.push(("ach-icon".into(), emblem));
    sprites.push(("ach-icon-locked".into(), locked));
    sprites.push(("ach-banner".into(), banner));
    // each achievement's own picture, from two 3x3 grids in the list's order
    // (kiu/ps5/menu/achievement-icons-1.webp and -2.webp): bright when earned,
    // grey and dark while locked
    let ids: Vec<&str> = include_str!("../../../kiu/ps5/achievements.txt")
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .filter_map(|line| line.split('|').next())
        .collect();
    let art_dir = std::path::Path::new(&args[1]).parent().expect("the art is in kiu/ps5/menu");
    // without the grids the banner and list keep the heart emblem
    let grids: Vec<RgbaImage> = ["achievement-icons-1.webp", "achievement-icons-2.webp"]
        .iter()
        .filter_map(|name| image::open(art_dir.join(name)).ok().map(|image| image.to_rgba8()))
        .collect();
    for (index, id) in ids.iter().enumerate() {
        let Some(grid) = grids.get(index / 9) else { continue };
        let tile = grid.width() / 3;
        let (column, row) = ((index % 9) as u32 % 3, (index % 9) as u32 / 3);
        // a few pixels in from each side, past the lines between the tiles
        let inset = 4;
        let cut = imageops::crop_imm(grid, column * tile + inset, row * tile + inset, tile - 2 * inset, tile - 2 * inset).to_image();
        let icon = imageops::resize(&cut, 160, 160, imageops::FilterType::Lanczos3);
        let mut locked = icon.clone();
        for pixel in locked.pixels_mut() {
            let grey = (pixel[0] as f32 * 0.3 + pixel[1] as f32 * 0.59 + pixel[2] as f32 * 0.11) * 0.5;
            for c in 0..3 {
                pixel[c] = grey.round() as u8;
            }
        }
        sprites.push((format!("ach-icon-{id}"), icon));
        sprites.push((format!("ach-locked-{id}"), locked));
    }
    sprites.push(("ach-title".into(), text_sprite(&font, "ACHIEVEMENTS", 56.0)));
    sprites.push(("ach-back-hint".into(), text_sprite(&font, "CIRCLE  BACK", 26.0)));
    sprites.push(("achievements".into(), text_sprite(&font, "ACHIEVEMENTS", 64.0)));
    sprites.push(("ach-header".into(), tint(&text_sprite(&font, "ACHIEVEMENT UNLOCKED", 26.0), [255.0, 214.0, 104.0])));
    for line in include_str!("../../../kiu/ps5/achievements.txt").lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let fields: Vec<&str> = line.splitn(3, '|').collect();
        let [id, name, description] = fields[..] else { continue };
        sprites.push((format!("ach-name-{id}"), text_sprite(&font, name, 44.0)));
        sprites.push((format!("ach-desc-{id}"), tint(&text_sprite(&font, description, 26.0), [200.0, 222.0, 255.0])));
    }
    for ch in "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-.!?'&|/".chars() {
        sprites.push((format!("glyph-{:02X}", ch as u32), text_sprite(&font, &ch.to_string(), 44.0)));
    }

    let mut bytes = b"KIUM".to_vec();
    bytes.extend((sprites.len() as u32).to_le_bytes());
    for (name, image) in &sprites {
        bytes.push(name.len() as u8);
        bytes.extend(name.as_bytes());
        bytes.extend(image.width().to_le_bytes());
        bytes.extend(image.height().to_le_bytes());
        bytes.extend(image.as_raw());
    }
    std::fs::write(out, &bytes).expect("write the assets");
    eprintln!("wrote {} sprites, {} bytes, to {out}", sprites.len(), bytes.len());
    // A preview of the main menu for checking the layout on a PC.
    let preview = std::path::Path::new(out).with_extension("preview.png");
    preview_main(&sprites).save(&preview).expect("write the preview");
    // the pop-ups over the art's sky, as they show in game
    let mut toasts = imageops::crop_imm(&sprites[0].1, 680, 60, 640, 300).to_image();
    for (name, top) in [("toast-gyro-on", 20i64), ("toast-gyro-off", 160)] {
        let sprite = &sprites.iter().find(|(n, _)| n == name).unwrap().1;
        for (sx, sy, pixel) in sprite.enumerate_pixels() {
            let dest = toasts.get_pixel_mut(40 + sx, (top + sy as i64) as u32);
            let a = pixel[3] as f32 / 255.0;
            for c in 0..3 {
                dest[c] = (pixel[c] as f32 + dest[c] as f32 * (1.0 - a)).round().min(255.0) as u8;
            }
        }
    }
    toasts.save(std::path::Path::new(out).with_extension("toasts.png")).expect("write the toast preview");
    preview_keyboard(&sprites).save(std::path::Path::new(out).with_extension("keyboard.png")).expect("write the keyboard preview");
    if grids.len() == 2 { preview_achievement(&sprites, "chapter-9").save(std::path::Path::new(out).with_extension("achievement.png")).expect("write the achievement preview"); }
    eprintln!("preview: {}", preview.display());
}

/// The art at 1920x1080 with a frosted glass panel in place of the menu painted in it.
fn background(art: &RgbaImage) -> RgbaImage {
    let mut image = imageops::resize(art, WIDTH, HEIGHT, imageops::FilterType::Lanczos3);
    let [left, top, right, bottom] = PANEL;
    let pad = 40;
    let region = imageops::crop_imm(&image, left - pad.min(left), top - pad, right - left + 2 * pad, bottom - top + 2 * pad).to_image();
    let blurred = imageops::blur(&region, 22.0);
    let radius = 30.0f32;
    for y in top..bottom {
        for x in left..right {
            // signed distance to the rounded rectangle, negative inside
            let dx = (x as f32 + 0.5 - (left as f32 + right as f32) / 2.0).abs() - ((right - left) as f32 / 2.0 - radius);
            let dy = (y as f32 + 0.5 - (top as f32 + bottom as f32) / 2.0).abs() - ((bottom - top) as f32 / 2.0 - radius);
            let distance = dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - radius;
            let inside = (0.5 - distance).clamp(0.0, 1.0);
            if inside <= 0.0 {
                continue;
            }
            let source = blurred.get_pixel(x - left + pad.min(left), y - top + pad);
            // navy glass, a little lighter at the top
            let shade = (y - top) as f32 / (bottom - top) as f32;
            let tint = [16.0 + 10.0 * (1.0 - shade), 34.0 + 18.0 * (1.0 - shade), 84.0 + 26.0 * (1.0 - shade)];
            let mut glass = [0.0f32; 3];
            for c in 0..3 {
                glass[c] = source[c] as f32 * 0.22 + tint[c] * 0.78;
            }
            // a thin light edge
            let edge = (1.0 - (distance + 2.0).abs() / 1.5).clamp(0.0, 1.0) * 0.75;
            for c in 0..3 {
                glass[c] = glass[c] * (1.0 - edge) + [190.0, 215.0, 255.0][c] * edge;
            }
            let pixel = image.get_pixel_mut(x, y);
            for c in 0..3 {
                pixel[c] = (pixel[c] as f32 * (1.0 - inside) + glass[c] * inside).round() as u8;
            }
        }
    }
    image
}

/// The gold bar behind the selected row, fading out to the right like the art's.
fn bar(width: u32, height: u32) -> RgbaImage {
    let mut image = RgbaImage::new(width, height);
    let radius = height as f32 / 2.0 - 4.0;
    for y in 0..height {
        for x in 0..width {
            let cx = x as f32 + 0.5;
            let cy = y as f32 + 0.5;
            let dx = (cx - width as f32 / 2.0).abs() - (width as f32 / 2.0 - radius - 4.0);
            let dy = (cy - height as f32 / 2.0).abs() - (height as f32 / 2.0 - radius - 4.0);
            let distance = dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - radius;
            let coverage = (0.5 - distance).clamp(0.0, 1.0);
            let along = cx / width as f32;
            let fade = (1.0 - along * 0.85).clamp(0.12, 1.0);
            let vertical = cy / height as f32;
            // bright gold on top, deeper below
            let gold = [
                252.0 - 40.0 * vertical,
                212.0 - 70.0 * vertical,
                110.0 - 80.0 * vertical,
            ];
            let rim = (1.0 - (distance + 2.5).abs() / 2.0).clamp(0.0, 1.0);
            let alpha = (coverage * fade * 0.92).max(rim * 0.9 * fade.max(0.35));
            let color = gold.map(|c| c * (1.0 - rim * 0.5) + 255.0 * rim * 0.5);
            image.put_pixel(x, y, premultiply(color, alpha));
        }
    }
    image
}

/// The in-game pop-up: a navy banner with a gold rim, gold wings of light either
/// side, and the words in white (on) or a cooler blue-grey (off).
fn toast(font: &FontRef, text: &str, on: bool) -> RgbaImage {
    let (width, height) = (560u32, 116u32);
    let mut image = RgbaImage::new(width, height);
    let radius = 40.0f32;
    let (w, h) = (width as f32, height as f32);
    for y in 0..height {
        for x in 0..width {
            let cx = x as f32 + 0.5;
            let cy = y as f32 + 0.5;
            // the banner, inset from the edges to leave room for the glow
            let dx = (cx - w / 2.0).abs() - (w / 2.0 - 14.0 - radius);
            let dy = (cy - h / 2.0).abs() - (h / 2.0 - 14.0 - radius);
            let distance = dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - radius;
            let inside = (0.5 - distance).clamp(0.0, 1.0);
            let shade = cy / h;
            let navy = [18.0 + 22.0 * (1.0 - shade), 34.0 + 34.0 * (1.0 - shade), 82.0 + 50.0 * (1.0 - shade)];
            let rim = (1.0 - (distance + 3.0).abs() / 2.5).clamp(0.0, 1.0);
            let gold = [250.0, 208.0, 96.0];
            let glow = (1.0 - distance.max(0.0) / 12.0).clamp(0.0, 1.0).powi(2) * 0.45 * (1.0 - inside);
            let mut color = [0.0f32; 3];
            for c in 0..3 {
                color[c] = navy[c] * (1.0 - rim) + gold[c] * rim;
            }
            let alpha = (inside * 0.94).max(rim).max(glow);
            let color = if inside > 0.0 || rim > 0.0 { color } else { gold };
            image.put_pixel(x, y, premultiply(color, alpha));
        }
    }
    let label = text_sprite(font, text, 58.0);
    let tint = if on { [255.0, 236.0, 170.0] } else { [176.0, 196.0, 228.0] };
    let left = (width - label.width()) as i64 / 2;
    let top = (height - label.height()) as i64 / 2;
    for (sx, sy, pixel) in label.enumerate_pixels() {
        let (px, py) = (left + sx as i64, top + sy as i64);
        if px < 0 || py < 0 || px >= width as i64 || py >= height as i64 {
            continue;
        }
        let dest = image.get_pixel_mut(px as u32, py as u32);
        let a = pixel[3] as f32 / 255.0;
        for c in 0..3 {
            // the label is white ink over a dark shadow, premultiplied: tint the ink
            let ink = pixel[c] as f32 / 255.0 * tint[c];
            dest[c] = (ink + dest[c] as f32 * (1.0 - a)).round().min(255.0) as u8;
        }
        dest[3] = (pixel[3] as f32 + dest[3] as f32 * (1.0 - a)).round().min(255.0) as u8;
    }
    image
}

/// White premultiplied text (and its dark shadow) with the white turned to a colour.
fn tint(image: &RgbaImage, color: [f32; 3]) -> RgbaImage {
    let mut out = image.clone();
    for pixel in out.pixels_mut() {
        // the white ink is where the colour channels are lit; the shadow stays dark
        for c in 0..3 {
            pixel[c] = (pixel[c] as f32 * color[c] / 255.0).round() as u8;
        }
    }
    out
}

/// The achievement banner: a navy panel with a gold rim and a soft sheen, and on
/// its left a gold laurel ring around a white heart, Kid Icarus's currency.
fn achievement_banner(width: u32, height: u32) -> RgbaImage {
    let mut image = RgbaImage::new(width, height);
    let (w, h) = (width as f32, height as f32);
    let radius = 30.0f32;
    let emblem = (92.0f32, h / 2.0);
    for y in 0..height {
        for x in 0..width {
            let (cx, cy) = (x as f32 + 0.5, y as f32 + 0.5);
            // the panel
            let dx = (cx - w / 2.0).abs() - (w / 2.0 - radius - 4.0);
            let dy = (cy - h / 2.0).abs() - (h / 2.0 - radius - 4.0);
            let distance = dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - radius;
            let inside = (0.5 - distance).clamp(0.0, 1.0);
            let shade = cy / h;
            let mut color = [14.0 + 26.0 * (1.0 - shade), 26.0 + 36.0 * (1.0 - shade), 70.0 + 52.0 * (1.0 - shade)];
            // a diagonal sheen across the upper half
            let sheen = (1.0 - ((cx * 0.35 + cy - 40.0) / 70.0).abs()).clamp(0.0, 1.0) * 0.10 * (1.0 - shade);
            for c in 0..3 {
                color[c] += 255.0 * sheen;
            }
            let rim = (1.0 - (distance + 3.0).abs() / 2.2).clamp(0.0, 1.0);
            let inner = (1.0 - (distance + 9.0).abs() / 0.9).clamp(0.0, 1.0) * 0.35;
            let gold = [250.0, 206.0, 92.0];
            for c in 0..3 {
                color[c] = color[c] * (1.0 - rim) + gold[c] * rim;
                color[c] = color[c] * (1.0 - inner) + [200.0, 220.0, 255.0][c] * inner;
            }
            let glow = (1.0 - distance.max(0.0) / 10.0).clamp(0.0, 1.0).powi(2) * 0.4 * (1.0 - inside);
            let mut alpha = (inside * 0.95).max(rim).max(glow);
            let mut out = if inside > 0.0 || rim > 0.0 { color } else { gold };

            // the emblem: a gold ring, a dark well, a white heart, laurel leaves
            let (ex, ey) = (cx - emblem.0, cy - emblem.1);
            let r = ex.hypot(ey);
            let ring = (1.0 - (r - 52.0).abs() / 5.0).clamp(0.0, 1.0);
            let well = (49.0 - r).clamp(0.0, 1.0);
            if well > 0.0 {
                let mix = well * 0.85;
                for c in 0..3 {
                    out[c] = out[c] * (1.0 - mix) + [8.0, 14.0, 40.0][c] * mix;
                }
            }
            // the heart's implicit curve, (x² + y² − 1)³ − x² y³ ≤ 0, scaled to the well
            let (hx, hy) = (ex / 25.0, -(ey - 3.0) / 25.0 + 0.1);
            let heart = (hx * hx + hy * hy - 1.0).powi(3) - hx * hx * hy.powi(3);
            let heart_cover = (-heart * 60.0 + 0.5).clamp(0.0, 1.0);
            if heart_cover > 0.0 {
                // lighter towards the top, as the game's hearts are
                let pink = [255.0, 120.0 + 70.0 * hy.clamp(0.0, 1.0), 178.0 + 40.0 * hy.clamp(0.0, 1.0)];
                for c in 0..3 {
                    out[c] = out[c] * (1.0 - heart_cover) + pink[c] * heart_cover;
                }
            }
            // leaves: small ellipses along the lower two thirds of the ring, both sides
            let mut leaf = 0.0f32;
            for k in 0..7 {
                for side in [-1.0f32, 1.0] {
                    let angle = std::f32::consts::FRAC_PI_2 + side * (0.45 + k as f32 * 0.32);
                    let (lx, ly) = (angle.cos() * 62.0, angle.sin() * 62.0);
                    // each leaf points along the ring
                    let (tx, ty) = (-angle.sin(), angle.cos());
                    let (px, py) = (ex - lx, ey - ly);
                    let along = px * tx + py * ty;
                    let across = -px * ty + py * tx;
                    let e = (along / 8.0).powi(2) + (across / 3.6).powi(2);
                    leaf = leaf.max((1.0 - e).clamp(0.0, 1.0) * 3.0).min(1.0);
                }
            }
            let gold_mark = ring.max(leaf);
            if gold_mark > 0.0 {
                let bright = [255.0, 222.0, 120.0];
                for c in 0..3 {
                    out[c] = out[c] * (1.0 - gold_mark) + bright[c] * gold_mark;
                }
                alpha = alpha.max(gold_mark);
            }
            image.put_pixel(x, y, premultiply(out, alpha));
        }
    }
    image
}

/// The touchpad pointer: a gold ring with a dark edge and a bright centre dot,
/// its centre the point it touches.
fn cursor(size: u32) -> RgbaImage {
    let mut image = RgbaImage::new(size, size);
    let middle = size as f32 / 2.0;
    for y in 0..size {
        for x in 0..size {
            let r = (x as f32 + 0.5 - middle).hypot(y as f32 + 0.5 - middle);
            let ring = (1.0 - (r - 18.0).abs() / 4.0).clamp(0.0, 1.0);
            let edge = (1.0 - (r - 18.0).abs() / 7.0).clamp(0.0, 1.0) * 0.6;
            let dot = (4.5 - r).clamp(0.0, 1.0);
            let gold = [255.0, 214.0, 96.0];
            let alpha = ring.max(edge).max(dot);
            let lit = ring.max(dot);
            let color = gold.map(|c| c * lit / alpha.max(1e-3));
            image.put_pixel(x, y, premultiply(color, alpha));
        }
    }
    image
}

/// A rounded panel or key: a vertical gradient (top, bottom), a light rim, at an opacity.
fn tile(width: u32, height: u32, radius: f32, fill: ([f32; 3], [f32; 3]), rim_color: [f32; 3], opacity: f32) -> RgbaImage {
    let mut image = RgbaImage::new(width, height);
    let (w, h) = (width as f32, height as f32);
    for y in 0..height {
        for x in 0..width {
            let cx = x as f32 + 0.5;
            let cy = y as f32 + 0.5;
            let dx = (cx - w / 2.0).abs() - (w / 2.0 - radius - 1.0);
            let dy = (cy - h / 2.0).abs() - (h / 2.0 - radius - 1.0);
            let distance = dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - radius;
            let inside = (0.5 - distance).clamp(0.0, 1.0);
            if inside <= 0.0 {
                continue;
            }
            let shade = cy / h;
            let mut color = [0.0f32; 3];
            for c in 0..3 {
                color[c] = fill.0[c] * (1.0 - shade) + fill.1[c] * shade;
            }
            let rim = (1.0 - (distance + 2.0).abs() / 1.6).clamp(0.0, 1.0);
            for c in 0..3 {
                color[c] = color[c] * (1.0 - rim) + rim_color[c] * rim;
            }
            image.put_pixel(x, y, premultiply(color, inside * opacity.max(rim)));
        }
    }
    image
}

/// White text with a soft dark shadow, trimmed to its ink plus a margin.
fn text_sprite(font: &FontRef, text: &str, size: f32) -> RgbaImage {
    let scaled = font.as_scaled(PxScale::from(size));
    let margin = (size * 0.25).ceil() as i32;
    let mut caret = 0.0f32;
    let mut previous = None;
    let mut glyphs = Vec::new();
    for ch in text.chars() {
        let id = scaled.glyph_id(ch);
        if let Some(previous) = previous {
            caret += scaled.kern(previous, id);
        }
        glyphs.push(id.with_scale_and_position(PxScale::from(size), ab_glyph::point(caret, scaled.ascent())));
        caret += scaled.h_advance(id);
        previous = Some(id);
    }
    let width = caret.ceil() as i32 + 2 * margin + (size * 0.2) as i32;
    let height = (scaled.ascent() - scaled.descent()).ceil() as i32 + 2 * margin;
    let mut ink = vec![0.0f32; (width * height) as usize];
    for glyph in glyphs {
        if let Some(outline) = font.outline_glyph(glyph) {
            let bounds = outline.px_bounds();
            outline.draw(|x, y, coverage| {
                let px = bounds.min.x as i32 + x as i32 + margin;
                let py = bounds.min.y as i32 + y as i32 + margin;
                if px >= 0 && py >= 0 && px < width && py < height {
                    let cell = &mut ink[(py * width + px) as usize];
                    *cell = (*cell + coverage).min(1.0);
                }
            });
        }
    }
    // shadow: the ink blurred and offset
    let mut shadow = RgbaImage::new(width as u32, height as u32);
    let offset = (size / 22.0).round() as i32;
    for y in 0..height {
        for x in 0..width {
            let sx = x - offset;
            let sy = y - offset;
            if sx >= 0 && sy >= 0 {
                let value = ink[(sy * width + sx) as usize];
                shadow.put_pixel(x as u32, y as u32, Rgba([0, 0, 0, (value * 255.0) as u8]));
            }
        }
    }
    let shadow = imageops::blur(&shadow, size / 18.0);
    let mut image = RgbaImage::new(width as u32, height as u32);
    for y in 0..height {
        for x in 0..width {
            let text = ink[(y * width + x) as usize];
            let shade = shadow.get_pixel(x as u32, y as u32)[3] as f32 / 255.0 * 0.7;
            let alpha = text + shade * (1.0 - text);
            // premultiplied: white text over black shadow
            let value = (text * 255.0).round() as u8;
            image.put_pixel(x as u32, y as u32, Rgba([value, value, value, (alpha * 255.0).round() as u8]));
        }
    }
    image
}

fn premultiply(color: [f32; 3], alpha: f32) -> Rgba<u8> {
    let alpha = alpha.clamp(0.0, 1.0);
    Rgba([
        (color[0] * alpha).round() as u8,
        (color[1] * alpha).round() as u8,
        (color[2] * alpha).round() as u8,
        (alpha * 255.0).round() as u8,
    ])
}

/// Composites premultiplied sprites the way the PS5 overlay does, for a preview.
fn preview_main(sprites: &[(String, RgbaImage)]) -> RgbaImage {
    let find = |name: &str| &sprites.iter().find(|(n, _)| n == name).unwrap().1;
    let mut canvas = find("background").clone();
    let put = |canvas: &mut RgbaImage, name: &str, x: i64, y: i64| {
        let sprite = find(name);
        for (sx, sy, pixel) in sprite.enumerate_pixels() {
            let (px, py) = (x + sx as i64, y + sy as i64);
            if px < 0 || py < 0 || px >= WIDTH as i64 || py >= HEIGHT as i64 {
                continue;
            }
            let dest = canvas.get_pixel_mut(px as u32, py as u32);
            let a = pixel[3] as f32 / 255.0;
            for c in 0..3 {
                dest[c] = (pixel[c] as f32 + dest[c] as f32 * (1.0 - a)).round().min(255.0) as u8;
            }
        }
    };
    // the same rows as the runtime layout: bar and marker on the first
    let rows = [("play", 0), ("achievements", 1), ("settings", 2), ("exit", 3)];
    for (name, row) in rows {
        let center = 545 + row * 88;
        if row == 0 {
            put(&mut canvas, "bar", 75, center - 43);
            put(&mut canvas, "marker", 95, center - 52);
        }
        put(&mut canvas, name, 150, center - 52);
    }
    put(&mut canvas, "hint-main", 85, 848);
    canvas
}

/// The on-screen keyboard as the PS5 build lays it out (ps5_menu.rs, Keyboard::draw),
/// with "Pit" typed and the K key lit, over the art dimmed like a game frame.
fn preview_keyboard(sprites: &[(String, RgbaImage)]) -> RgbaImage {
    let find = |name: &str| &sprites.iter().find(|(n, _)| n == name).unwrap().1;
    let mut canvas = find("background").clone();
    for pixel in canvas.pixels_mut() {
        for c in 0..3 {
            pixel[c] = (pixel[c] as f32 * 0.55) as u8;
        }
    }
    let quad = |canvas: &mut RgbaImage, name: &str, x: f32, y: f32, w: f32, h: f32| {
        let sprite = imageops::resize(find(name), w.round() as u32, h.round() as u32, imageops::FilterType::Triangle);
        for (sx, sy, pixel) in sprite.enumerate_pixels() {
            let (px, py) = (x as i64 + sx as i64, y as i64 + sy as i64);
            if px < 0 || py < 0 || px >= WIDTH as i64 || py >= HEIGHT as i64 {
                continue;
            }
            let dest = canvas.get_pixel_mut(px as u32, py as u32);
            let a = pixel[3] as f32 / 255.0;
            for c in 0..3 {
                dest[c] = (pixel[c] as f32 + dest[c] as f32 * (1.0 - a)).round().min(255.0) as u8;
            }
        }
    };
    let put = |canvas: &mut RgbaImage, name: &str, x: f32, center: f32| {
        let s = find(name);
        quad(canvas, name, x, center - s.height() as f32 / 2.0, s.width() as f32, s.height() as f32);
    };
    let put_centered = |canvas: &mut RgbaImage, name: &str, middle: f32, center: f32| {
        let s = find(name);
        put(canvas, name, middle - s.width() as f32 / 2.0, center);
    };
    quad(&mut canvas, "kb-panel", 440.0, 175.0, 1040.0, 735.0);
    put_centered(&mut canvas, "kb-title", 960.0, 238.0);
    quad(&mut canvas, "kb-field", 540.0, 284.0, 840.0, 92.0);
    let mut x = 566.0;
    for ch in "Pit|".chars() {
        let name = format!("glyph-{:02X}", ch as u32);
        put(&mut canvas, &name, x - 15.0, 330.0);
        x += find(&name).width() as f32 - 30.0;
    }
    let rows = ["1234567890", "QWERTYUIOP", "ASDFGHJKL-", "ZXCVBNM.!?"];
    for (row, keys) in rows.iter().enumerate() {
        let center = 432.0 + row as f32 * 94.0;
        for (column, ch) in keys.chars().enumerate() {
            let left = 495.0 + column as f32 * 94.0;
            let lit = row == 2 && column == 7;
            quad(&mut canvas, if lit { "kb-key-lit" } else { "kb-key" }, left, center - 42.0, 84.0, 84.0);
            put_centered(&mut canvas, &format!("glyph-{:02X}", ch.to_ascii_lowercase() as u32), left + 42.0, center);
        }
    }
    let center = 432.0 + 4.0 * 94.0;
    for (column, label) in ["kb-shift", "kb-space", "kb-delete", "kb-ok"].iter().enumerate() {
        let left = 495.0 + column as f32 * 236.0;
        quad(&mut canvas, "kb-wide", left, center - 42.0, 222.0, 84.0);
        put_centered(&mut canvas, label, left + 111.0, center);
    }
    put_centered(&mut canvas, "kb-hint", 960.0, 872.0);
    canvas
}

/// The achievement banner as the PS5 build lays it out (ps5_menu.rs,
/// AchievementBanner::draw), fully shown, over the top of the art.
fn preview_achievement(sprites: &[(String, RgbaImage)], id: &str) -> RgbaImage {
    let find = |name: &str| &sprites.iter().find(|(n, _)| n == name).unwrap().1;
    let mut canvas = find("background").clone();
    let put = |canvas: &mut RgbaImage, name: &str, x: f32, center: f32| {
        let sprite = find(name);
        let y = center - sprite.height() as f32 / 2.0;
        for (sx, sy, pixel) in sprite.enumerate_pixels() {
            let (px, py) = (x as i64 + sx as i64, y as i64 + sy as i64);
            if px < 0 || py < 0 || px >= WIDTH as i64 || py >= HEIGHT as i64 {
                continue;
            }
            let dest = canvas.get_pixel_mut(px as u32, py as u32);
            let a = pixel[3] as f32 / 255.0;
            for c in 0..3 {
                dest[c] = (pixel[c] as f32 + dest[c] as f32 * (1.0 - a)).round().min(255.0) as u8;
            }
        }
    };
    let banner = find("ach-banner");
    let (width, height) = (banner.width() as f32, banner.height() as f32);
    let left = (1920.0 - width) / 2.0;
    let top = 36.0;
    put(&mut canvas, "ach-banner", left, top + height / 2.0);
    let icon = imageops::resize(find(&format!("ach-icon-{id}")), 150, 150, imageops::FilterType::Triangle);
    imageops::overlay(&mut canvas, &icon, (left + 17.0) as i64, (top + 11.0) as i64);
    let text = left + 196.0;
    put(&mut canvas, "ach-header", text, top + 44.0);
    put(&mut canvas, &format!("ach-name-{id}"), text, top + 92.0);
    put(&mut canvas, &format!("ach-desc-{id}"), text, top + 136.0);
    imageops::crop_imm(&canvas, 400, 0, 1120, 300).to_image()
}
