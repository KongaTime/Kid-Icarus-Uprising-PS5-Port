//! The PS5 title menu shown before the game starts: Play, Settings and Exit over the
//! title art, with the render resolution chosen in Settings. Also the in-game
//! pop-up that says whether gyro aiming (toggled with L3 + R3) is on.
//!
//! The pictures come from `kiu/ps5/menu/menu-assets.bin`, which the
//! `ps5_menu_assets` example builds from the art and a font. They are laid out
//! for 1920x1080 and scaled to the display.

use std::path::{Path, PathBuf};

use zakuro_gpu::backend::vulkan::VulkanPresenter;
use zakuro_gpu::backend::{Overlay, OverlayMesh, OverlayTexture, OverlayVertex, Presenter, ScreenImage};

use super::controls::Pad;

static ASSETS: &[u8] = include_bytes!("../../../kiu/ps5/menu/menu-assets.bin");

/// Internal render resolution, as a multiple of the 3DS's 240 lines.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Resolution {
    /// 6x, 1440 lines
    P1440,
    /// 9x, 2160 lines
    K4,
}

impl Resolution {
    pub(super) fn scale(self) -> u32 {
        match self {
            Resolution::P1440 => 6,
            Resolution::K4 => 9,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Settings {
    pub(super) resolution: Resolution,
}

impl Settings {
    fn file(data_dir: &Path) -> PathBuf {
        data_dir.join("ps5-settings.txt")
    }

    pub(super) fn load(data_dir: &Path) -> Settings {
        let mut settings = Settings { resolution: Resolution::K4 };
        if let Ok(text) = std::fs::read_to_string(Self::file(data_dir)) {
            for line in text.lines() {
                match line.trim() {
                    "resolution=1440p" => settings.resolution = Resolution::P1440,
                    "resolution=4k" => settings.resolution = Resolution::K4,
                    _ => {}
                }
            }
        }
        settings
    }

    fn save(&self, data_dir: &Path) {
        let text = format!(
            "resolution={}\n",
            match self.resolution {
                Resolution::P1440 => "1440p",
                Resolution::K4 => "4k",
            }
        );
        if let Err(error) = std::fs::write(Self::file(data_dir), text) {
            super::report(&format!("Could not save settings: {error}"));
        }
    }
}

pub(super) enum Choice {
    Play,
    Exit,
}

struct Sprite {
    id: u64,
    width: f32,
    height: f32,
}

struct Assets {
    sprites: Vec<(String, Sprite)>,
    uploads: Vec<OverlayTexture>,
}

impl Assets {
    fn parse() -> Result<Assets, &'static str> {
        let bad = "the menu pictures are damaged";
        let mut at = 0usize;
        let mut take = |count: usize| -> Result<&[u8], &'static str> {
            let bytes = ASSETS.get(at..at + count).ok_or(bad)?;
            at += count;
            Ok(bytes)
        };
        if take(4)? != b"KIUM" {
            return Err(bad);
        }
        let word = |bytes: &[u8]| u32::from_le_bytes(bytes.try_into().unwrap());
        let count = word(take(4)?);
        let mut assets = Assets { sprites: Vec::new(), uploads: Vec::new() };
        for index in 0..count {
            let length = take(1)?[0] as usize;
            let name = String::from_utf8_lossy(take(length)?).into_owned();
            let width = word(take(4)?);
            let height = word(take(4)?);
            let pixels = take(width as usize * height as usize * 4)?.to_vec();
            // ids well clear of anything else the overlay draws
            let id = 0x4B49_0000 + u64::from(index);
            assets.uploads.push(OverlayTexture { id, offset: None, size: [width, height], pixels, linear: true });
            assets.sprites.push((name, Sprite { id, width: width as f32, height: height as f32 }));
        }
        Ok(assets)
    }

    fn get(&self, name: &str) -> &Sprite {
        &self.sprites.iter().find(|(n, _)| n == name).expect("menu sprite").1
    }

    fn ids(&self) -> Vec<u64> {
        self.sprites.iter().map(|(_, sprite)| sprite.id).collect()
    }
}

/// Draws sprites in 1920x1080 units onto the display.
struct Frame<'a> {
    assets: &'a Assets,
    scale: f32,
    window: (u32, u32),
    overlay: Overlay,
}

impl Frame<'_> {
    /// `x` is the left edge, `center` the vertical middle, `alpha` the opacity.
    fn put(&mut self, name: &str, x: f32, center: f32, alpha: f32) {
        let sprite = self.assets.get(name);
        self.quad(sprite.id, x, center - sprite.height / 2.0, sprite.width, sprite.height, alpha);
    }

    fn put_centered(&mut self, name: &str, middle: f32, center: f32, alpha: f32) {
        let width = self.assets.get(name).width;
        self.put(name, middle - width / 2.0, center, alpha);
    }

    fn quad(&mut self, texture: u64, x: f32, y: f32, width: f32, height: f32, alpha: f32) {
        let s = self.scale;
        let (left, top, right, bottom) = (x * s, y * s, (x + width) * s, (y + height) * s);
        let level = (alpha.clamp(0.0, 1.0) * 255.0).round() as u8;
        let color = [level; 4];
        let vertex = |position: [f32; 2], uv: [f32; 2]| OverlayVertex { position, uv, color };
        self.overlay.meshes.push(OverlayMesh {
            texture,
            clip: [0, 0, self.window.0, self.window.1],
            vertices: vec![
                vertex([left, top], [0.0, 0.0]),
                vertex([right, top], [1.0, 0.0]),
                vertex([right, bottom], [1.0, 1.0]),
                vertex([left, bottom], [0.0, 1.0]),
            ],
            indices: vec![0, 1, 2, 0, 2, 3],
        });
    }
}

const ROW_TOP: f32 = 545.0;
const ROW_GAP: f32 = 88.0;
/// the main menu's rows, top to bottom
const MAIN_ROWS: [&str; 4] = ["play", "achievements", "settings", "exit"];
const SETTINGS_TOP: f32 = 545.0;
const SETTINGS_GAP: f32 = 100.0;

#[derive(PartialEq)]
enum Page {
    Main,
    Achievements,
    Settings,
}

/// Navigation edges from the D-pad or left stick, with a held direction repeating.
struct Navigation {
    held: [u32; 4],
}

impl Navigation {
    /// up, down, left, right: true on the frame a direction starts and while it repeats
    fn step(&mut self, buttons: u32, lx: f32, ly: f32) -> [bool; 4] {
        let down = [
            buttons & 0x10 != 0 || ly < -0.6,
            buttons & 0x40 != 0 || ly > 0.6,
            buttons & 0x80 != 0 || lx < -0.6,
            buttons & 0x20 != 0 || lx > 0.6,
        ];
        let mut fire = [false; 4];
        for i in 0..4 {
            if down[i] {
                self.held[i] += 1;
                let frames = self.held[i];
                fire[i] = frames == 1 || (frames > 24 && (frames - 24) % 8 == 0);
            } else {
                self.held[i] = 0;
            }
        }
        fire
    }
}

const CROSS: u32 = 0x4000;
const CIRCLE: u32 = 0x2000;

/// Shows the menu until Play or Exit. Settings changes are saved as they are left.
/// `achievements` lists every achievement's id, in order, with whether it is earned.
pub(super) fn run(
    presenter: &mut VulkanPresenter,
    pad: &mut Pad,
    settings: &mut Settings,
    data_dir: &Path,
    achievements: &[(&str, bool)],
) -> Result<Choice, Box<dyn std::error::Error>> {
    let mut assets = Assets::parse()?;
    let window = presenter.window_size();
    let scale = window.0 as f32 / 1920.0;
    let mut uploads = Some(std::mem::take(&mut assets.uploads));
    let mut page = Page::Main;
    let mut row = 0usize;
    let mut navigation = Navigation { held: [0; 4] };
    let mut frame = 0u32;
    // ignore whatever is held from launching the app
    let (held_at_start, _) = pad.menu_input();
    let mut ignore = held_at_start;
    let empty = || ScreenImage { width: 0, height: 0, pixels: &[], gpu: None };
    loop {
        frame += 1;
        let (held, (lx, ly)) = pad.menu_input();
        ignore &= held;
        let held = held & !ignore;
        let pressed = held & !pad.menu_previous;
        pad.menu_previous = held;
        let [up, down, left, right] = navigation.step(held, lx, ly);

        let mut chosen = None;
        match page {
            Page::Main => {
                let rows = MAIN_ROWS.len();
                if up {
                    row = (row + rows - 1) % rows;
                }
                if down {
                    row = (row + 1) % rows;
                }
                if pressed & CROSS != 0 {
                    match row {
                        0 => chosen = Some(Choice::Play),
                        1 => page = Page::Achievements,
                        2 => {
                            page = Page::Settings;
                            row = 0;
                        }
                        _ => chosen = Some(Choice::Exit),
                    }
                }
            }
            Page::Achievements => {
                if pressed & (CIRCLE | CROSS) != 0 {
                    page = Page::Main;
                    row = 1;
                }
            }
            Page::Settings => {
                if up || down {
                    row = 1 - row;
                }
                let toggle = left || right || (pressed & CROSS != 0 && row == 0);
                if toggle && row == 0 {
                    settings.resolution = match settings.resolution {
                        Resolution::P1440 => Resolution::K4,
                        Resolution::K4 => Resolution::P1440,
                    };
                }
                if pressed & CIRCLE != 0 || (pressed & CROSS != 0 && row == 1) {
                    settings.save(data_dir);
                    page = Page::Main;
                    row = 2;
                }
            }
        }

        let fade = (frame as f32 / 24.0).min(1.0);
        let mut drawing = Frame { assets: &assets, scale, window, overlay: Overlay::default() };
        if let Some(textures) = uploads.take() {
            drawing.overlay.textures = textures;
        }
        draw(&mut drawing, &page, row, settings, fade, frame, chosen.is_some(), achievements);
        presenter.present(empty(), empty(), empty(), &drawing.overlay)?;

        if let Some(choice) = chosen {
            if matches!(choice, Choice::Play) {
                // The loading frame stays on screen while the game starts up.
                let mut drawing = Frame { assets: &assets, scale, window, overlay: Overlay::default() };
                draw(&mut drawing, &page, row, settings, 1.0, frame, true, achievements);
                presenter.present(empty(), empty(), empty(), &drawing.overlay)?;
            }
            return Ok(choice);
        }
    }
}

/// The ids of the menu's textures, freed once the game draws. The gyro pop-ups stay.
pub(super) fn texture_ids() -> Vec<u64> {
    Assets::parse()
        .map(|assets| {
            assets
                .sprites
                .iter()
                .filter(|(name, _)| !["toast-", "kb-", "glyph-", "cursor", "ach-"].iter().any(|kept| name.starts_with(kept)))
                .map(|(_, sprite)| sprite.id)
                .collect()
        })
        .unwrap_or_default()
}

/// The on-screen keyboard for the game's software keyboard (a new save's name):
/// the PS5's own keyboard dialog cannot be linked from this kind of title, so it
/// is drawn here, in the title menu's style, over the game.
pub(super) struct Keyboard {
    assets: Assets,
    text: Vec<char>,
    row: usize,
    column: usize,
    shift: bool,
    open: bool,
    navigation: Navigation,
    /// frames since it opened, for the fade and the caret's blink
    age: u32,
    /// frames left of the field's shake after OK with text the game refuses
    refused: u32,
}

const KEY_ROWS: [&str; 4] = ["1234567890", "QWERTYUIOP", "ASDFGHJKL-", "ZXCVBNM.!?"];
/// the bottom row's keys
const SPECIAL: [&str; 4] = ["kb-shift", "kb-space", "kb-delete", "kb-ok"];
const SQUARE: u32 = 0x8000;
const TRIANGLE: u32 = 0x1000;
const L1: u32 = 0x0400;
const OPTIONS: u32 = 0x0008;

impl Keyboard {
    pub(super) fn new() -> Keyboard {
        let mut assets = Assets::parse().expect("menu pictures checked at the menu");
        assets.uploads.clear();
        Keyboard {
            assets,
            text: Vec::new(),
            row: 1,
            column: 0,
            shift: true,
            open: false,
            navigation: Navigation { held: [0; 4] },
            age: 0,
            refused: 0,
        }
    }

    /// Runs the keyboard for a frame while the game waits on one, and answers the
    /// game when it is done. False when the game asks for no text, so the
    /// controller drives the game as usual.
    pub(super) fn update(&mut self, pad: &mut Pad, system: &mut crate::System) -> bool {
        use crate::services::keyboard;
        let Some(request) = keyboard::request(system).cloned() else {
            self.open = false;
            return false;
        };
        if !self.open {
            self.open = true;
            self.text = request.text.chars().collect();
            self.row = 1;
            self.column = 0;
            self.shift = self.text.is_empty();
            self.age = 0;
            self.refused = 0;
            // the button that opened it may still be held
            pad.menu_previous = pad.menu_input().0;
            super::report("On-screen keyboard open");
        }
        self.age += 1;
        self.refused = self.refused.saturating_sub(1);
        let (held, (lx, ly)) = pad.menu_input();
        let pressed = held & !pad.menu_previous;
        pad.menu_previous = held;
        let [up, down, left, right] = self.navigation.step(held, lx, ly);
        let columns = |row: usize| if row == 4 { 4 } else { 10 };
        if up || down {
            let from = self.row;
            self.row = if up { (self.row + 4) % 5 } else { (self.row + 1) % 5 };
            // keep the column across the bottom row's four wide keys
            if from == 4 && self.row != 4 {
                self.column = (self.column * 10 + 5) / 4;
                self.column = self.column.min(9);
            } else if from != 4 && self.row == 4 {
                self.column = self.column * 4 / 10;
            }
        }
        if left {
            self.column = (self.column + columns(self.row) - 1) % columns(self.row);
        }
        if right {
            self.column = (self.column + 1) % columns(self.row);
        }
        let room = self.text.iter().collect::<String>().encode_utf16().count() < request.max_length;
        let type_char = |keyboard: &mut Keyboard, ch: char| {
            if room {
                keyboard.text.push(ch);
                // a capital to start, then lower case, as a name is written
                if keyboard.shift && ch.is_alphabetic() {
                    keyboard.shift = false;
                }
            }
        };
        let mut done = pressed & OPTIONS != 0;
        if pressed & CROSS != 0 {
            if self.row < 4 {
                let ch = KEY_ROWS[self.row].chars().nth(self.column).unwrap_or(' ');
                let ch = if self.shift { ch } else { ch.to_ascii_lowercase() };
                type_char(self, ch);
            } else {
                match self.column {
                    0 => self.shift = !self.shift,
                    1 => type_char(self, ' '),
                    2 => {
                        self.text.pop();
                    }
                    _ => done = true,
                }
            }
        }
        if pressed & TRIANGLE != 0 {
            type_char(self, ' ');
        }
        if pressed & L1 != 0 {
            self.shift = !self.shift;
        }
        if pressed & (CIRCLE | SQUARE) != 0 {
            if self.text.is_empty() && pressed & CIRCLE != 0 {
                super::report("On-screen keyboard cancelled");
                keyboard::answer(system, "", 0);
                self.open = false;
                return true;
            }
            self.text.pop();
        }
        if done {
            let text: String = self.text.iter().collect();
            if request.accepts(&text) {
                super::report("On-screen keyboard confirmed");
                keyboard::answer(system, &text, request.buttons.len().saturating_sub(1));
                self.open = false;
            } else {
                self.refused = 18;
            }
        }
        true
    }

    /// adds the keyboard to the frame's overlay while it is open
    pub(super) fn draw(&self, overlay: &mut Overlay, window: (u32, u32)) {
        if !self.open {
            return;
        }
        let fade = (self.age as f32 / 10.0).min(1.0);
        let mut frame = Frame { assets: &self.assets, scale: window.0 as f32 / 1920.0, window, overlay: std::mem::take(overlay) };
        let quad = |frame: &mut Frame, name: &str, x: f32, y: f32, width: f32, height: f32, alpha: f32| {
            let id = frame.assets.get(name).id;
            frame.quad(id, x, y, width, height, alpha);
        };
        quad(&mut frame, "kb-panel", 440.0, 175.0, 1040.0, 735.0, fade);
        frame.put_centered("kb-title", 960.0, 238.0, fade);
        // the field, shaken when the game refused the text
        let shake = if self.refused > 0 { ((self.refused as f32) * 1.9).sin() * 10.0 } else { 0.0 };
        quad(&mut frame, "kb-field", 540.0 + shake, 284.0, 840.0, 92.0, fade);
        let mut x = 566.0 + shake;
        for &ch in &self.text {
            if ch == ' ' {
                x += 16.0;
                continue;
            }
            let name = format!("glyph-{:02X}", ch as u32);
            if self.assets.sprites.iter().any(|(n, _)| *n == name) {
                let width = self.assets.get(&name).width;
                frame.put(&name, x - 15.0, 330.0, fade);
                x += width - 30.0;
            }
        }
        if (self.age / 30) % 2 == 0 {
            frame.put("glyph-7C", x - 15.0, 330.0, fade * 0.8);
        }
        // the character keys
        for (row, keys) in KEY_ROWS.iter().enumerate() {
            let center = 432.0 + row as f32 * 94.0;
            for (column, ch) in keys.chars().enumerate() {
                let left = 495.0 + column as f32 * 94.0;
                let lit = self.row == row && self.column == column;
                quad(&mut frame, if lit { "kb-key-lit" } else { "kb-key" }, left, center - 42.0, 84.0, 84.0, fade);
                let ch = if self.shift { ch } else { ch.to_ascii_lowercase() };
                frame.put_centered(&format!("glyph-{:02X}", ch as u32), left + 42.0, center, fade);
            }
        }
        // Shift, Space, Delete, OK
        let center = 432.0 + 4.0 * 94.0;
        for (column, label) in SPECIAL.iter().enumerate() {
            let left = 495.0 + column as f32 * 236.0;
            let lit = self.row == 4 && self.column == column;
            quad(&mut frame, if lit { "kb-wide-lit" } else { "kb-wide" }, left, center - 42.0, 222.0, 84.0, fade);
            let alpha = if column == 0 && self.shift { 1.0 } else { 0.9 };
            frame.put_centered(label, left + 111.0, center, fade * alpha);
        }
        frame.put_centered("kb-hint", 960.0, 872.0, fade * 0.85);
        *overlay = frame.overlay;
    }
}

/// The touchpad pointer's ring, drawn where the finger points in menus.
pub(super) struct Cursor {
    sprite: (u64, f32, f32),
}

impl Cursor {
    pub(super) fn new() -> Cursor {
        let assets = Assets::parse().expect("menu pictures checked at the menu");
        let sprite = assets.get("cursor");
        Cursor { sprite: (sprite.id, sprite.width, sprite.height) }
    }

    /// draws it at a point in display pixels, at an opacity
    pub(super) fn draw(&self, overlay: &mut Overlay, window: (u32, u32), at: (f32, f32), alpha: f32, pressed: bool) {
        if alpha <= 0.0 {
            return;
        }
        let assets = Assets { sprites: Vec::new(), uploads: Vec::new() };
        let mut frame = Frame { assets: &assets, scale: window.0 as f32 / 1920.0, window, overlay: std::mem::take(overlay) };
        let (id, width, height) = self.sprite;
        let size = if pressed { 0.8 } else { 1.0 };
        let (x, y) = (at.0 / window.0 as f32 * 1920.0, at.1 / window.1.max(1) as f32 * 1080.0);
        frame.quad(id, x - width * size / 2.0, y - height * size / 2.0, width * size, height * size, alpha);
        *overlay = frame.overlay;
    }
}

/// The achievement banner: slides down at the top of the screen with the
/// achievement's name and what earned it, holds, and slides away; unlocks that
/// come together wait their turn.
pub(super) struct AchievementBanner {
    assets: Assets,
    /// achievement ids waiting, the first one showing for `age` frames
    queue: std::collections::VecDeque<String>,
    age: u32,
}

const BANNER_IN: u32 = 18;
const BANNER_HOLD: u32 = 270;
const BANNER_OUT: u32 = 22;

impl AchievementBanner {
    pub(super) fn new() -> AchievementBanner {
        let mut assets = Assets::parse().expect("menu pictures checked at the menu");
        assets.uploads.clear();
        AchievementBanner { assets, queue: std::collections::VecDeque::new(), age: 0 }
    }

    /// queues an achievement's banner; true when it starts now, for the chime
    pub(super) fn show(&mut self, id: &str) -> bool {
        self.queue.push_back(id.to_owned());
        self.queue.len() == 1
    }

    /// adds this frame's banner to the overlay; true when the next one in the
    /// queue starts this frame (its chime plays then)
    pub(super) fn draw(&mut self, overlay: &mut Overlay, window: (u32, u32)) -> bool {
        let Some(id) = self.queue.front().cloned() else { return false };
        let total = BANNER_IN + BANNER_HOLD + BANNER_OUT;
        if self.age >= total {
            self.queue.pop_front();
            self.age = 0;
            return !self.queue.is_empty();
        }
        let age = self.age;
        self.age += 1;
        // eased in and out from above the screen
        let ease = |x: f32| 1.0 - (1.0 - x.clamp(0.0, 1.0)).powi(3);
        let shown = if age < BANNER_IN {
            ease(age as f32 / BANNER_IN as f32)
        } else if age < BANNER_IN + BANNER_HOLD {
            1.0
        } else {
            1.0 - ease((age - BANNER_IN - BANNER_HOLD) as f32 / BANNER_OUT as f32)
        };
        let banner = self.assets.get("ach-banner");
        let (width, height) = (banner.width, banner.height);
        let left = (1920.0 - width) / 2.0;
        let top = -height + (height + 36.0) * shown;
        let mut frame = Frame { assets: &self.assets, scale: window.0 as f32 / 1920.0, window, overlay: std::mem::take(overlay) };
        let alpha = shown.min(1.0);
        frame.put("ach-banner", left, top + height / 2.0, alpha);
        let icon = format!("ach-icon-{id}");
        if self.assets.sprites.iter().any(|(n, _)| *n == icon) {
            let picture = self.assets.get(&icon).id;
            frame.quad(picture, left + 17.0, top + 11.0, 150.0, 150.0, alpha);
        }
        let text = left + 196.0;
        frame.put("ach-header", text, top + 44.0, alpha);
        let name = format!("ach-name-{id}");
        let description = format!("ach-desc-{id}");
        if self.assets.sprites.iter().any(|(n, _)| *n == name) {
            frame.put(&name, text, top + 92.0, alpha);
        }
        if self.assets.sprites.iter().any(|(n, _)| *n == description) {
            frame.put(&description, text, top + 136.0, alpha);
        }
        *overlay = frame.overlay;
        false
    }
}

/// Frames a gyro pop-up shows for: fading in, holding, fading out.
const TOAST_IN: u32 = 8;
const TOAST_HOLD: u32 = 70;
const TOAST_OUT: u32 = 22;

/// The in-game "GYRO ON" / "GYRO OFF" pop-up, drawn at the top of the screen over the
/// game. Its pictures were uploaded with the menu's and kept.
pub(super) struct Toast {
    /// the pop-ups' pictures: gyro on, gyro off, both screens, top screen
    sprites: [(u64, f32, f32); 4],
    shown: Option<(usize, u32)>,
}

impl Toast {
    pub(super) fn new() -> Toast {
        let assets = Assets::parse().expect("menu pictures checked at the menu");
        let pick = |name: &str| {
            let sprite = assets.get(name);
            (sprite.id, sprite.width, sprite.height)
        };
        Toast {
            sprites: [pick("toast-gyro-on"), pick("toast-gyro-off"), pick("toast-both-screens"), pick("toast-top-screen")],
            shown: None,
        }
    }

    /// starts the pop-up for gyro aiming turned on or off
    pub(super) fn show(&mut self, on: bool) {
        self.shown = Some((if on { 0 } else { 1 }, 0));
    }

    /// starts the pop-up for the bottom screen shown below the top one, or hidden
    pub(super) fn show_screens(&mut self, both: bool) {
        self.shown = Some((if both { 2 } else { 3 }, 0));
    }

    /// adds this frame's pop-up, if one is showing, to the overlay, and moves it on a frame
    pub(super) fn draw(&mut self, overlay: &mut Overlay, window: (u32, u32)) {
        let Some((which, age)) = self.shown else { return };
        if age >= TOAST_IN + TOAST_HOLD + TOAST_OUT {
            self.shown = None;
            return;
        }
        self.shown = Some((which, age + 1));
        let alpha = if age < TOAST_IN {
            age as f32 / TOAST_IN as f32
        } else if age < TOAST_IN + TOAST_HOLD {
            1.0
        } else {
            1.0 - (age - TOAST_IN - TOAST_HOLD) as f32 / TOAST_OUT as f32
        };
        // eases down a little as it appears
        let drop = (1.0 - (age as f32 / TOAST_IN as f32).min(1.0)) * 18.0;
        let (id, width, height) = self.sprites[which];
        let assets = Assets { sprites: Vec::new(), uploads: Vec::new() };
        let mut frame = Frame { assets: &assets, scale: window.0 as f32 / 1920.0, window, overlay: std::mem::take(overlay) };
        frame.quad(id, (1920.0 - width) / 2.0, 70.0 - drop, width, height, alpha);
        *overlay = frame.overlay;
    }
}

/// text made of the keyboard's glyph sprites (44 px), from x, centred on y, at a scale
fn glyph_text(frame: &mut Frame, text: &str, x: f32, center: f32, scale: f32, alpha: f32) {
    let mut at = x;
    for ch in text.chars() {
        if ch == ' ' {
            at += 16.0 * scale;
            continue;
        }
        let name = format!("glyph-{:02X}", ch as u32);
        if !frame.assets.sprites.iter().any(|(n, _)| *n == name) {
            continue;
        }
        let sprite = frame.assets.get(&name);
        let (id, width, height) = (sprite.id, sprite.width, sprite.height);
        frame.quad(id, at - 15.0 * scale, center - height * scale / 2.0, width * scale, height * scale, alpha);
        at += (width - 30.0) * scale;
    }
}

/// a sprite drawn at a scale, from x, centred on y
fn put_scaled(frame: &mut Frame, name: &str, x: f32, center: f32, scale: f32, alpha: f32) {
    if !frame.assets.sprites.iter().any(|(n, _)| n == name) {
        return;
    }
    let sprite = frame.assets.get(name);
    let (id, width, height) = (sprite.id, sprite.width * scale, sprite.height * scale);
    frame.quad(id, x, center - height / 2.0, width, height, alpha);
}

/// every achievement in two columns, earned ones bright with a gold emblem
fn draw_achievements(frame: &mut Frame, achievements: &[(&str, bool)], fade: f32) {
    let panel = frame.assets.get("kb-panel").id;
    frame.quad(panel, 60.0, 50.0, 1800.0, 980.0, fade);
    frame.put_centered("ach-title", 960.0, 118.0, fade);
    let earned = achievements.iter().filter(|(_, earned)| *earned).count();
    glyph_text(frame, &format!("{earned} / {}", achievements.len()), 1650.0, 118.0, 0.9, fade);
    let per_column = achievements.len().div_ceil(2);
    for (index, &(id, earned)) in achievements.iter().enumerate() {
        let (column, line) = (index / per_column, index % per_column);
        let x = 130.0 + column as f32 * 880.0;
        let y = 215.0 + line as f32 * 86.0;
        let alpha = fade * if earned { 1.0 } else { 0.45 };
        let own = format!("{}-{id}", if earned { "ach-icon" } else { "ach-locked" });
        let fallback = if earned { "ach-icon" } else { "ach-icon-locked" };
        let name = if frame.assets.sprites.iter().any(|(n, _)| *n == own) { own.as_str() } else { fallback };
        let icon = frame.assets.get(name).id;
        frame.quad(icon, x - 4.0, y - 38.0, 76.0, 76.0, fade);
        put_scaled(frame, &format!("ach-name-{id}"), x + 84.0, y - 15.0, 0.72, alpha);
        put_scaled(frame, &format!("ach-desc-{id}"), x + 86.0, y + 19.0, 0.9, alpha);
    }
    frame.put_centered("ach-back-hint", 960.0, 990.0, fade * 0.85);
}

fn draw(frame: &mut Frame, page: &Page, row: usize, settings: &Settings, fade: f32, tick: u32, loading: bool, achievements: &[(&str, bool)]) {
    frame.quad(frame.assets.get("background").id, 0.0, 0.0, 1920.0, 1080.0, fade);
    if loading {
        frame.put("loading", 150.0, ROW_TOP + ROW_GAP, fade);
        return;
    }
    // a gentle pulse on the highlight
    let pulse = 0.88 + 0.12 * ((tick as f32) * 0.08).sin();
    match page {
        Page::Main => {
            for (index, name) in MAIN_ROWS.into_iter().enumerate() {
                let center = ROW_TOP + ROW_GAP * index as f32;
                if index == row {
                    frame.put("bar", 75.0, center, fade * pulse);
                    frame.put("marker", 95.0, center, fade);
                }
                frame.put(name, 150.0, center, fade);
            }
            frame.put("hint-main", 85.0, 860.0, fade * 0.85);
        }
        Page::Achievements => draw_achievements(frame, achievements, fade),
        Page::Settings => {
            let values = [match settings.resolution {
                Resolution::P1440 => "res-1440p",
                Resolution::K4 => "res-4k",
            }];
            for (index, name) in ["resolution", "back"].into_iter().enumerate() {
                let center = SETTINGS_TOP + SETTINGS_GAP * index as f32;
                if index == row {
                    frame.put("bar", 75.0, center, fade * pulse);
                }
                frame.put(name, 105.0, center, fade);
                if let Some(value) = values.get(index) {
                    frame.put_centered("left", 445.0, center, fade * if index == row { 1.0 } else { 0.5 });
                    frame.put_centered(value, 590.0, center, fade);
                    frame.put_centered("right", 735.0, center, fade * if index == row { 1.0 } else { 0.5 });
                }
            }
            frame.put("note-gyro", 85.0, 760.0, fade * 0.8);
            frame.put("hint-settings", 85.0, 852.0, fade * 0.85);
        }
    }
}
