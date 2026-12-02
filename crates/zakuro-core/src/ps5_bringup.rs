use std::ffi::{c_char, c_int, CStr, CString};
use std::path::Path;

#[cfg(any(feature = "ps5-display", feature = "ps5-renderer"))]
use zakuro_gpu::backend::vulkan::{PFN_vkGetInstanceProcAddr, VulkanPresenter};
#[cfg(any(feature = "ps5-display", feature = "ps5-renderer"))]
use zakuro_gpu::backend::{Overlay, Presenter, ScreenImage};

use crate::aim_mouse;
#[cfg(any(
    all(feature = "ps5-headless", not(feature = "ps5-display")),
    feature = "ps5-renderer"
))]
use crate::{loader, Config, FrameOutcome};

/// Native PS5 bring-up entry.
///
/// # Safety
/// Both paths must be valid C strings.
#[no_mangle]
pub unsafe extern "C" fn zakuro_ps5_bringup(rom: *const c_char, data_dir: *const c_char) -> c_int {
    let result = std::panic::catch_unwind(|| {
        let rom = unsafe { CStr::from_ptr(rom) }.to_str()?;
        let data_dir = unsafe { CStr::from_ptr(data_dir) }.to_str()?;
        run(Path::new(rom), Path::new(data_dir))
    });
    match result {
        Ok(Ok(())) => 0,
        Ok(Err(error)) => {
            report(&format!("Zakuro PS5 bring-up: {error}"));
            1
        }
        Err(_) => {
            report("Rust panic during bring-up");
            2
        }
    }
}

struct ProbeLog;

impl log::Log for ProbeLog {
    fn enabled(&self, metadata: &log::Metadata<'_>) -> bool {
        metadata.level() <= log::Level::Info
            && (!metadata.target().starts_with("cranelift") || metadata.level() <= log::Level::Warn)
    }

    fn log(&self, record: &log::Record<'_>) {
        if self.enabled(record.metadata()) {
            report(&format!("{}: {}", record.target(), record.args()));
        }
    }

    fn flush(&self) {}
}

static PROBE_LOG: ProbeLog = ProbeLog;

fn report(message: &str) {
    extern "C" {
        fn zakuro_ps5_log(message: *const c_char);
    }
    if let Ok(message) = CString::new(message) {
        unsafe { zakuro_ps5_log(message.as_ptr()) };
    }
}

fn run(rom: &Path, _data_dir: &Path) -> Result<(), Box<dyn std::error::Error>> {
    if log::set_logger(&PROBE_LOG).is_ok() {
        log::set_max_level(log::LevelFilter::Info);
    }
    check_rom(rom)?;
    #[cfg(feature = "ps5-renderer")]
    return render(rom, _data_dir);
    #[cfg(all(feature = "ps5-display", not(feature = "ps5-renderer")))]
    return display_probe();
    #[cfg(all(
        feature = "ps5-headless",
        not(any(feature = "ps5-display", feature = "ps5-renderer"))
    ))]
    return run_headless(rom, _data_dir);
    #[cfg(not(any(
        feature = "ps5-headless",
        feature = "ps5-display",
        feature = "ps5-renderer"
    )))]
    {
        report("File check complete; GPU and guest execution were not started");
        Ok(())
    }
}

fn check_rom(rom: &Path) -> Result<(), Box<dyn std::error::Error>> {
    report("Opening cartridge with bounded reads");
    let title = zakuro_fs::Title::load_streamed(rom)?;
    if title.program_id() != aim_mouse::PROGRAM_ID {
        return Err("expected the USA release of Kid Icarus: Uprising".into());
    }
    let romfs = title
        .romfs
        .as_ref()
        .ok_or("cartridge has no readable RomFS")?;
    let root = romfs.root()?;
    let mut dirs = vec![root];
    let file = loop {
        let dir = dirs.pop().ok_or("RomFS has no readable files")?;
        if let Some((_, file)) = romfs
            .files(&dir)
            .into_iter()
            .find(|(_, file)| file.data_size > 0)
        {
            break file;
        }
        dirs.extend(romfs.subdirs(&dir).into_iter().map(|(_, child)| child));
    };
    let offset = file.data_size.saturating_sub(64);
    let sample = title
        .read_romfs(&file, offset, 64)
        .ok_or("could not read sample asset")?;
    if sample.is_empty() {
        return Err("asset probe read no bytes".into());
    }
    report(&format!(
        "Cartridge and RomFS verified ({} image bytes)",
        title.image().len()
    ));
    Ok(())
}

#[cfg(all(
    feature = "ps5-headless",
    not(any(feature = "ps5-display", feature = "ps5-renderer"))
))]
fn run_headless(rom: &Path, data_dir: &Path) -> Result<(), Box<dyn std::error::Error>> {
    report("Booting guest with graphics and audio output disabled");
    let mut system = loader::load_streamed(
        rom,
        Config {
            clock: Some(3_900_000_000_000),
            data_dir: Some(data_dir.to_path_buf()),
            ..Config::default()
        },
    )?;
    report("Guest boot completed");
    for frame in 1..=60 {
        if !matches!(system.run_frame(), FrameOutcome::Completed) {
            return Err(format!("guest exited or faulted at frame {frame}").into());
        }
        if frame % 15 == 0 {
            report(&format!("Guest frame {frame}/60 completed"));
        }
    }
    Ok(())
}

#[cfg(any(feature = "ps5-display", feature = "ps5-renderer"))]
fn direct_presenter() -> Result<VulkanPresenter, Box<dyn std::error::Error>> {
    report("Initializing Vulkan direct display");
    extern "C" {
        fn zakuro_ps5_resolver() -> PFN_vkGetInstanceProcAddr;
    }
    let presenter = unsafe { VulkanPresenter::new_direct_display(zakuro_ps5_resolver()) }?;
    report("Vulkan presenter ready");
    Ok(presenter)
}

#[cfg(all(feature = "ps5-display", not(feature = "ps5-renderer")))]
fn display_probe() -> Result<(), Box<dyn std::error::Error>> {
    let mut presenter = direct_presenter()?;
    const WIDTH: u32 = 400;
    const HEIGHT: u32 = 240;
    let colors = [
        [30, 53, 104, 255],
        [47, 198, 176, 255],
        [235, 185, 70, 255],
        [239, 115, 96, 255],
        [217, 232, 251, 255],
    ];
    let mut pixels = Vec::with_capacity((WIDTH * HEIGHT * 4) as usize);
    for _ in 0..HEIGHT {
        for x in 0..WIDTH {
            pixels.extend_from_slice(&colors[x as usize * colors.len() / WIDTH as usize]);
        }
    }
    let empty = || ScreenImage {
        width: 0,
        height: 0,
        pixels: &[],
        gpu: None,
    };
    let overlay = Overlay::default();
    report("Presenting first test pattern");
    for frame in 1..=60 {
        let top = ScreenImage {
            width: WIDTH,
            height: HEIGHT,
            pixels: &pixels,
            gpu: None,
        };
        presenter.present(top, empty(), empty(), &overlay)?;
        if frame == 1 {
            report("First test pattern submitted");
        }
    }
    report("Presented 60 test pattern frames; shutting down Vulkan");
    drop(presenter);
    report("Vulkan shutdown completed");
    Ok(())
}

#[cfg(feature = "ps5-playtest")]
#[allow(dead_code)]
#[path = "ps5_menu.rs"]
mod menu;

#[cfg(feature = "ps5-aot")]
#[path = "ps5_achievements.rs"]
mod achievements;

/// The PC port's menu layout (`kiu/menu-layout.toml`, the menu editor's saved
/// rules): where each Scripted Menu's parts go on the single wide screen, which
/// are hidden, and the Pause, Dialog, Cauldron and Loading rules. The PC frontend
/// applies the same file at every launch; without it parts of menus such as the
/// Treasure Hunt and the Powers grid sit where the 3DS's two screens had them.
#[cfg(feature = "ps5-renderer")]
mod layout {
    use crate::aim_mouse::{AimMouse, CauldronRules, DialogRules, LoadingRules, NavigationLink, PauseRules};

    const LAYOUT: &str = include_str!("../../../kiu/menu-layout.toml");
    /// the Treasure Hunt's row in the Screen registry
    const TREASURE_HUNT: usize = 23;

    #[derive(serde::Deserialize)]
    struct Layer {
        screen: usize,
        part: usize,
        to: [f32; 4],
    }

    #[derive(serde::Deserialize)]
    struct Order {
        screen: usize,
        parts: Vec<usize>,
    }

    /// the parts of the editor's file the game uses; the editor's own folders
    /// and names are left out
    #[derive(serde::Deserialize)]
    struct Saved {
        #[serde(default)]
        hidden: Vec<(usize, usize)>,
        #[serde(default)]
        layers: Vec<Layer>,
        #[serde(default)]
        orders: Vec<Order>,
        #[serde(default)]
        pause: Option<PauseRules>,
        #[serde(default)]
        dialog: Option<DialogRules>,
        #[serde(default)]
        navigation: Vec<NavigationLink>,
        #[serde(default)]
        cauldron: Option<CauldronRules>,
        #[serde(default)]
        loading: Option<LoadingRules>,
    }

    /// applies the layout as the PC frontend does at launch
    pub(super) fn apply(aim: &mut AimMouse) -> Result<usize, String> {
        let saved: Saved = toml::from_str(LAYOUT).map_err(|error| error.to_string())?;
        let layers = saved.layers.len();
        let mut overrides: Vec<(usize, usize, [f32; 4])> =
            saved.layers.into_iter().map(|layer| (layer.screen, layer.part, layer.to)).collect();
        // PS5 placements for the Treasure Hunt (23), in the editor's 400-wide
        // terms: the tile grid's six layers sat over the description paper and
        // hid the challenge's text, so the grid goes between the reward model,
        // shrunk to the left edge, and the paper; the reward bar along the
        // bottom (part 8) is smaller than the editor's full-width one.
        let mut place = |part: usize, to: [f32; 4]| {
            overrides.retain(|&(screen, kept, _)| !(screen == TREASURE_HUNT && kept == part));
            overrides.push((TREASURE_HUNT, part, to));
        };
        for part in [0, 1, 2, 4, 6, 7] {
            place(part, [96.0, 34.0, 128.0, 96.0]);
        }
        place(8, [70.0, 204.0, 260.0, 32.5]);
        // the reward model and its stand
        place(14, [-20.0, 10.0, 240.0, 144.0]);
        aim.set_editor_overrides(overrides);
        aim.set_pause_rules(saved.pause.unwrap_or_default());
        aim.set_dialog_rules(saved.dialog.unwrap_or_default());
        aim.set_cauldron_rules(saved.cauldron.unwrap_or_default());
        aim.set_loading_rules(saved.loading.unwrap_or_default());
        aim.set_editor_navigation(saved.navigation);
        aim.set_editor_hidden_layers(saved.hidden);
        aim.set_editor_orders(saved.orders.into_iter().map(|order| (order.screen, order.parts)).collect());
        Ok(layers)
    }
}

#[cfg(feature = "ps5-playtest")]
mod controls {
    use crate::services::hid::{InputState, PadState};
    use crate::System;

    #[repr(C)]
    struct Sample {
        buttons: u32,
        lx: u8,
        ly: u8,
        rx: u8,
        ry: u8,
        l2: u8,
        r2: u8,
        /// angular velocity in radians a second: pitch, yaw, roll
        gyro: [f32; 3],
        /// the first finger on the touchpad, in its 1920x1080 grid, when touches > 0
        touch_x: u16,
        touch_y: u16,
        touches: u8,
    }

    extern "C" {
        fn zakuro_ps5_pad_open() -> i32;
        fn zakuro_ps5_pad_poll(handle: i32, sample: *mut Sample);
        fn zakuro_ps5_pad_close(handle: i32);
    }

    pub(super) struct Pad {
        handle: i32,
        sample: Sample,
        held: u32,
        /// the menu's buttons last frame, for its presses
        pub(super) menu_previous: u32,
        /// gyro aiming, which L3 + R3 together turn on and off
        pub(super) gyro: bool,
        /// set when L3 + R3 turned gyro aiming on (true) or off, for the pop-up
        pub(super) toggled: Option<bool>,
        /// a power was used this frame, for the achievements
        pub(super) power_used: bool,
    }

    impl Pad {
        pub(super) fn open() -> Result<Self, &'static str> {
            let handle = unsafe { zakuro_ps5_pad_open() };
            if handle < 0 {
                return Err("could not open the DualSense controller");
            }
            Ok(Self {
                handle,
                sample: Sample {
                    buttons: 0,
                    lx: 128,
                    ly: 128,
                    rx: 128,
                    ry: 128,
                    l2: 0,
                    r2: 0,
                    gyro: [0.0; 3],
                    touch_x: 0,
                    touch_y: 0,
                    touches: 0,
                },
                held: 0,
                menu_previous: 0,
                gyro: false,
                toggled: None,
                power_used: false,
            })
        }

        /// the buttons held and the left stick, for the title menu
        pub(super) fn menu_input(&mut self) -> (u32, (f32, f32)) {
            unsafe { zakuro_ps5_pad_poll(self.handle, &mut self.sample) };
            let stick = (axis(self.sample.lx), axis(self.sample.ly));
            (self.sample.buttons, stick)
        }

        pub(super) fn update(&mut self, system: &mut System) -> bool {
            unsafe { zakuro_ps5_pad_poll(self.handle, &mut self.sample) };
            let held = self.sample.buttons;
            let pressed = held & !self.held;
            self.held = held;
            const OPTIONS: u32 = 0x000008;
            const TOUCHPAD: u32 = 0x100000;
            if held & (OPTIONS | TOUCHPAD) == OPTIONS | TOUCHPAD {
                return false;
            }
            const L3: u32 = 0x000002;
            const R3: u32 = 0x000004;
            // L3 + R3 turn gyro aiming on and off
            if held & (L3 | R3) == L3 | R3 && pressed & (L3 | R3) != 0 {
                self.gyro = !self.gyro;
                self.toggled = Some(self.gyro);
            }
            let mut input = InputState {
                circle_x: axis(self.sample.lx),
                circle_y: -axis(self.sample.ly),
                ..InputState::default()
            };
            // In battle, Triangle uses the power (below) and the touchpad click is
            // the 3DS X button, the first-person view; Triangle as X did both at
            // once. Outside battle Triangle stays X for the menus (the Category
            // list) and the touchpad is Select.
            const TRIANGLE: u32 = 0x001000;
            let battle = system.aim_mouse.as_ref().is_some_and(|aim| aim.in_battle(system.frames));
            let (x_button, select_button) = if battle { (TOUCHPAD, 0) } else { (TRIANGLE, TOUCHPAD) };
            for (button, guest) in [
                (OPTIONS, PadState::START),
                (select_button, PadState::SELECT),
                (0x000010, PadState::UP),
                (0x000020, PadState::RIGHT),
                (0x000040, PadState::DOWN),
                (0x000080, PadState::LEFT),
                (0x000400, PadState::L),
                (0x000800, PadState::R),
                (x_button, PadState::X),
                (0x002000, PadState::B),
                (0x004000, PadState::A),
                (0x008000, PadState::Y),
            ] {
                input.buttons.set(guest, held & button != 0);
            }
            input.buttons.set(
                PadState::L,
                input.buttons.contains(PadState::L) || self.sample.l2 >= 64,
            );
            input.buttons.set(
                PadState::R,
                input.buttons.contains(PadState::R) || self.sample.r2 >= 64,
            );
            for (active, direction) in [
                (input.circle_x > 0.5, PadState::CIRCLE_RIGHT),
                (input.circle_x < -0.5, PadState::CIRCLE_LEFT),
                (input.circle_y > 0.5, PadState::CIRCLE_UP),
                (input.circle_y < -0.5, PadState::CIRCLE_DOWN),
            ] {
                input.buttons.set(direction, active);
            }
            let frame = system.frames;
            if let Some(aim) = system.aim_mouse.as_mut() {
                aim.captured = aim.in_battle(frame);
                if aim.captured {
                    aim.add(axis(self.sample.rx) * 12.0, axis(self.sample.ry) * 12.0);
                    // Gyro aiming moves the reticle like the right stick does, which needs
                    // no game patch: about 8 aim units per degree turned, so a 90 degree a
                    // second turn matches the stick held all the way. Yaw aims across,
                    // pitch up and down; readings under half a degree a second are drift.
                    if self.gyro {
                        let [pitch, yaw, _] = self.sample.gyro.map(|rate| {
                            let degrees = rate.to_degrees();
                            if degrees.abs() < 0.5 { 0.0 } else { degrees }
                        });
                        const UNITS_PER_DEGREE: f32 = 8.0;
                        aim.add(
                            -yaw * UNITS_PER_DEGREE / 60.0,
                            -pitch * UNITS_PER_DEGREE / 60.0,
                        );
                    }
                    if pressed & 0x001000 != 0 {
                        aim.use_power(frame);
                        self.power_used = true;
                    }
                }
            }
            system.set_input(input);
            true
        }
    }

    fn axis(raw: u8) -> f32 {
        let value = (f32::from(raw) - 128.0) / 127.0;
        let magnitude = (value.abs() - 0.15).max(0.0) / 0.85;
        magnitude.min(1.0) * value.signum()
    }

    impl Drop for Pad {
        fn drop(&mut self) {
            unsafe { zakuro_ps5_pad_close(self.handle) };
        }
    }
}

#[cfg(feature = "ps5-audio")]
mod audio {
    extern "C" {
        fn zakuro_ps5_audio_start() -> i32;
        fn zakuro_ps5_audio_push(samples: *const i16, count: usize);
        fn zakuro_ps5_audio_stop();
        fn zakuro_ps5_audio_status(underruns: *mut u32) -> u32;
        fn zakuro_ps5_audio_queued() -> u32;
    }

    /// Output frames the queue aims to hold, a little above the start threshold.
    const TARGET_QUEUED: f64 = 3600.0;

    pub(super) struct Output {
        previous: Option<[i16; 2]>,
        phase: f64,
        buffer: Vec<[i16; 2]>,
        /// a sound over the game's (the achievement chime), and how far it has played
        cue: Vec<[i16; 2]>,
        cue_at: usize,
    }

    impl Output {
        pub(super) fn start() -> Result<Self, i32> {
            let status = unsafe { zakuro_ps5_audio_start() };
            if status < 0 {
                return Err(status);
            }
            Ok(Self {
                previous: None,
                phase: 0.0,
                buffer: Vec::with_capacity(1024),
                cue: Vec::new(),
                cue_at: 0,
            })
        }

        /// (frames queued, underruns since the last call)
        pub(super) fn status(&self) -> (u32, u32) {
            let mut underruns = 0;
            let queued = unsafe { zakuro_ps5_audio_status(&mut underruns) };
            (queued, underruns)
        }

        pub(super) fn push(&mut self, samples: &[[i16; 2]]) {
            // The guest refreshes in step with the TV, not exactly at the 3DS rate, so nudge
            // the resampling rate by up to 0.5% to hold the queue near its target.
            let queued = unsafe { zakuro_ps5_audio_queued() };
            let error = ((f64::from(queued) - TARGET_QUEUED) / TARGET_QUEUED).clamp(-1.0, 1.0);
            let step = 32728.498 / 48000.0 * (1.0 + 0.005 * error);
            self.buffer.clear();
            for &next in samples {
                if let Some(previous) = self.previous {
                    while self.phase < 1.0 {
                        self.buffer.push(std::array::from_fn(|channel| {
                            let start = f64::from(previous[channel]);
                            (start + (f64::from(next[channel]) - start) * self.phase).round() as i16
                        }));
                        self.phase += step;
                    }
                    self.phase -= 1.0;
                }
                self.previous = Some(next);
            }
            // the cue, mixed in over the game's sound as it goes out
            for sample in &mut self.buffer {
                let Some(cue) = self.cue.get(self.cue_at) else { break };
                for channel in 0..2 {
                    sample[channel] = (i32::from(sample[channel]) + i32::from(cue[channel]))
                        .clamp(i16::MIN.into(), i16::MAX.into()) as i16;
                }
                self.cue_at += 1;
            }
            if !self.buffer.is_empty() {
                unsafe { zakuro_ps5_audio_push(self.buffer.as_ptr().cast(), self.buffer.len()) };
            }
        }

        /// plays a sound over the game's from the next frame on, the one before cut short
        pub(super) fn play(&mut self, cue: &[[i16; 2]]) {
            self.cue = cue.to_vec();
            self.cue_at = 0;
        }
    }

    impl Drop for Output {
        fn drop(&mut self) {
            unsafe { zakuro_ps5_audio_stop() };
        }
    }
}

#[cfg(feature = "ps5-aot")]
fn linked_game_code() -> crate::recompiled::Linked {
    use std::ffi::c_void;
    use std::ptr::addr_of;

    extern "C" {
        static recomp_abi: u32;
        static recomp_generation: u32;
        static recomp_entry_count: u32;
        static recomp_entries: u8;
        static recomp_module_count: u32;
        static recomp_modules: u8;
        static recomp_origins: u8;
    }

    // These pointers refer to the tables built together with the local AOT archive.
    unsafe {
        crate::recompiled::Linked::new(
            aim_mouse::PROGRAM_ID,
            recomp_abi,
            addr_of!(recomp_entries).cast::<c_void>(),
            recomp_entry_count,
            addr_of!(recomp_modules).cast::<c_void>(),
            recomp_module_count,
        )
        .with_origins(recomp_generation, addr_of!(recomp_origins).cast::<c_void>())
    }
}

/// One line of per-frame host times for the last 120 frames, the busiest services first.
/// `interpreted` is the guest instructions the interpreter ran in that time.
#[cfg(feature = "ps5-renderer")]
fn guest_breakdown(timing: &crate::HostTimings, interpreted: u64) -> String {
    let ms = |span: &crate::HostSpan| span.elapsed.as_secs_f64() * 1000.0 / 120.0;
    let (reads, read_ms, writes, write_ms) = crate::GPU_SYNC_TIMES.take();
    let svc: f64 = timing.syscalls.values().map(ms).sum();
    let mut services: Vec<_> = timing.services.iter().collect();
    services.sort_by(|a, b| b.1.elapsed.cmp(&a.1.elapsed));
    let top: Vec<String> = services
        .iter()
        .take(8)
        .map(|((name, command), span)| format!("{name} {command:04X} {:.2}/{}", ms(span), span.calls))
        .collect();
    let probes: Vec<String> = zakuro_gpu::probe::take()
        .iter()
        .zip(zakuro_gpu::probe::NAMES)
        .map(|((spent, calls), name)| format!("{name} {:.2}/{calls}", spent / 120.0))
        .collect();
    format!(
        "  per frame ms: all svcs {svc:.2}, gpu cmds {:.2}, audio {:.2}, vblank {:.2}; cpu-sync depth {:.2} ({reads}), writeback {:.2} ({writes}); {} interpreted instrs; {}; services {}",
        ms(&timing.gpu_commands), ms(&timing.audio), ms(&timing.frame),
        read_ms / 120.0, write_ms / 120.0, interpreted / 120, probes.join(", "), top.join(", ")
    )
}

/// Internal render scale for the diagnostic builds: 1x unless
/// `zakuro-resolution.txt` next to the app (a number from 1 to 9) says otherwise.
/// The playable build takes it from the title menu's settings instead.
#[cfg(all(feature = "ps5-renderer", not(feature = "ps5-aot")))]
fn render_scale(data_dir: &Path) -> u32 {
    let default = 1;
    let file = data_dir
        .parent()
        .unwrap_or(data_dir)
        .join("zakuro-resolution.txt");
    let scale = std::fs::read_to_string(&file)
        .ok()
        .and_then(|text| text.trim().parse::<u32>().ok())
        .filter(|scale| (1..=9).contains(scale));
    match scale {
        Some(scale) => {
            report(&format!("Render scale {scale}x from {}", file.display()));
            scale
        }
        None => {
            report(&format!("Render scale {default}x (default)"));
            default
        }
    }
}

/// The top screen's width at its 240 lines, widened to the display's 16:9.
#[cfg(feature = "ps5-renderer")]
const TOP_WIDTH: f32 = 240.0 * 16.0 / 9.0;

#[cfg(feature = "ps5-renderer")]
fn render(rom: &Path, data_dir: &Path) -> Result<(), Box<dyn std::error::Error>> {
    // RADV reports the PS5's APU as an integrated GPU, which would make the renderer shade
    // 3DS vertices on the CPU inside guest time. The PS5 GPU handles them far faster.
    #[cfg(feature = "ps5-aot")]
    #[allow(unused_unsafe)]
    unsafe {
        std::env::set_var("ZAKURO_GPU_SHADERS", "1");
        // The renderer keeps its compiled pipelines under XDG_CACHE_HOME (or HOME),
        // neither of which a PS5 title has: without this every run compiled them all
        // again, a stutter at each new stage and effect. They go beside the saves.
        std::env::set_var("XDG_CACHE_HOME", data_dir.join("cache"));
        // GPU work and readback diagnostics, logged every 600 batches, while the
        // 4K stalls are being tracked down. An empty `zakuro-gpu-times.txt` next to
        // the app turns them on.
        if data_dir.parent().is_some_and(|app| app.join("zakuro-gpu-times.txt").exists()) {
            std::env::set_var("ZAKURO_GPU_TIMES", "1");
        }
    }
    // The PS5 driver's vkQueueSubmit lasts about as long as the GPU work it hands
    // over, so submissions and presents go to a thread of their own and the guest
    // runs on while the GPU works.
    #[cfg(feature = "ps5-aot")]
    zakuro_gpu::submit::enable();
    let mut presenter = direct_presenter()?;
    #[cfg(feature = "ps5-playtest")]
    let mut pad = {
        let pad = controls::Pad::open()?;
        report("DualSense open; hold Options and press the touchpad to exit");
        pad
    };
    #[cfg(feature = "ps5-aot")]
    let mut achievements = achievements::Achievements::load(data_dir);
    #[cfg(feature = "ps5-aot")]
    let resolution = {
        let mut settings = menu::Settings::load(data_dir);
        report("Showing the title menu");
        match menu::run(&mut presenter, &mut pad, &mut settings, data_dir, &achievements.list())? {
            menu::Choice::Exit => {
                report("Exit chosen from the title menu");
                return Ok(());
            }
            menu::Choice::Play => {}
        }
        report(&format!(
            "Play chosen: {:?} ({}x); L3 + R3 toggles gyro aiming",
            settings.resolution,
            settings.resolution.scale()
        ));
        settings.resolution.scale()
    };
    #[cfg(not(feature = "ps5-aot"))]
    let resolution = render_scale(data_dir);
    let device = presenter
        .shared_device()
        .ok_or("shared Vulkan device unavailable")?;
    let config = Config {
        device: Some(device),
        hardware_renderer: true,
        kiu_60fps: cfg!(feature = "ps5-60fps"),
        resolution,
        // the console owner's name the game shows
        username: "Konga".into(),
        #[cfg(feature = "ps5-aot")]
        linked: Some(linked_game_code()),
        clock: Some(3_900_000_000_000),
        texture_packs: false,
        data_dir: Some(data_dir.to_path_buf()),
        ..Config::default()
    };
    report("Opening ROM in place");
    let mut system = loader::load_streamed(rom, config)?;
    report("ROM loaded");
    if !system.gpu.draws_on_gpu() {
        return Err("game renderer failed to initialize on the shared Vulkan device".into());
    }
    #[cfg(feature = "ps5-aot")]
    {
        let library = system
            .recompiled
            .as_mut()
            .ok_or("native game code did not load")?;
        let unmarked = aim_mouse::PLACES
            .iter()
            .filter(|&&address| library.interpret_at(address) == 0)
            .count();
        if unmarked != 0 {
            return Err(format!(
                "{unmarked} single-screen/input hooks could not be routed to the interpreter"
            )
            .into());
        }
        report("Native game code active; single-screen/input hooks use the interpreter");
    }
    presenter.set_top_width(TOP_WIDTH);
    let mut layout = aim_mouse::AimMouse::new(0.7, true, 0.5, true, true, false);
    layout.cauldron_on_top = true;
    layout.menus_on_top = true;
    layout.widen = TOP_WIDTH / 400.0;
    // the PC Preferences' default camera, as the PC port starts with
    layout.land_camera_distance = 1.25;
    layout.field_of_view = 1.0;
    match self::layout::apply(&mut layout) {
        Ok(layers) => report(&format!("Menu layout applied ({layers} placed layers)")),
        Err(error) => report(&format!("Menu layout could not be read: {error}")),
    }
    system.aim_mouse = Some(layout);
    #[cfg(feature = "ps5-aot")]
    let mut keyboard = menu::Keyboard::new();
    let empty = || ScreenImage {
        width: 0,
        height: 0,
        pixels: &[],
        gpu: None,
    };
    // The first game frame also frees the title menu's pictures.
    let mut overlay = Overlay::default();
    #[cfg(feature = "ps5-aot")]
    {
        overlay.free = menu::texture_ids();
    }
    #[cfg(feature = "ps5-aot")]
    let mut toast = menu::Toast::new();
    #[cfg(feature = "ps5-aot")]
    let mut banner = menu::AchievementBanner::new();
    #[cfg(feature = "ps5-aot")]
    let chime = achievements::chime();
    #[cfg(feature = "ps5-aot")]
    report(&format!("Achievements: {} of {} earned", achievements.earned(), achievements.total()));
    #[cfg(feature = "ps5-aot")]
    let mut last_frame = std::time::Instant::now();
    let window = presenter.window_size();
    report("Starting guest frames");
    let mut presented = 0;
    // The native build is the playable one: it runs until the controller exit shortcut.
    let frame_limit: u32 = if cfg!(feature = "ps5-aot") {
        u32::MAX
    } else if cfg!(feature = "ps5-playtest") {
        1800
    } else {
        120
    };
    #[cfg(feature = "ps5-audio")]
    let mut audio = match audio::Output::start() {
        Ok(output) => {
            report("PS5 audio started at 48 kHz stereo");
            Some(output)
        }
        Err(error) => {
            report(&format!(
                "PS5 audio could not start (0x{:08X}); continuing without audio",
                error as u32
            ));
            None
        }
    };
    // Per-path host times, reported with each 120-frame sample to show what guest time is made of.
    system.host_timings = Some(crate::HostTimings::default());
    crate::GPU_SYNC_TIMES.take();
    let mut interpreted_before = system.interpreted_instructions;
    let mut previous_picture = None;
    let mut fresh = 0u32;
    let mut sample_start = std::time::Instant::now();
    let mut sample_ms = Vec::with_capacity(120);
    let mut guest_seconds = 0.0;
    let mut display_seconds = 0.0;
    for frame in 1..=frame_limit {
        let frame_start = std::time::Instant::now();
        // while the game waits on its keyboard, the controller types on the
        // on-screen one and the game sees no buttons
        #[cfg(feature = "ps5-aot")]
        let typing = keyboard.update(&mut pad, &mut system);
        #[cfg(not(feature = "ps5-aot"))]
        let typing = false;
        if typing {
            system.set_input(crate::services::hid::InputState::default());
        }
        #[cfg(feature = "ps5-playtest")]
        if !typing && !pad.update(&mut system) {
            report("Playtest exit requested from the controller");
            break;
        }
        let guest_start = std::time::Instant::now();
        if !matches!(system.run_frame(), FrameOutcome::Completed) {
            return Err(format!("guest exited or faulted at frame {frame}").into());
        }
        guest_seconds += guest_start.elapsed().as_secs_f64();
        let samples = system.take_audio();
        #[cfg(feature = "ps5-audio")]
        if let Some(output) = &mut audio {
            output.push(&samples);
        }
        #[cfg(not(feature = "ps5-audio"))]
        drop(samples);
        #[cfg(feature = "ps5-aot")]
        if let Some(on) = pad.toggled.take() {
            report(if on { "Gyro aiming on" } else { "Gyro aiming off" });
            toast.show(on);
        }
        overlay.meshes.clear();
        #[cfg(feature = "ps5-aot")]
        toast.draw(&mut overlay, window);
        #[cfg(feature = "ps5-aot")]
        {
            let seconds = last_frame.elapsed().as_secs_f64().min(0.25);
            last_frame = std::time::Instant::now();
            let used = std::mem::take(&mut pad.power_used);
            let entries = achievements::entries();
            for index in achievements.update(&system, seconds, pad.gyro, used) {
                if banner.show(entries[index].id) {
                    #[cfg(feature = "ps5-audio")]
                    if let Some(output) = &mut audio {
                        output.play(&chime);
                    }
                }
            }
            if banner.draw(&mut overlay, window) {
                #[cfg(feature = "ps5-audio")]
                if let Some(output) = &mut audio {
                    output.play(&chime);
                }
            }
        }
        #[cfg(feature = "ps5-aot")]
        keyboard.draw(&mut overlay, window);
        let display_start = std::time::Instant::now();
        let picture = system.screen_ref(zakuro_common::Screen::Top, false);
        if let Some(gpu) = picture.and_then(|picture| system.gpu.screen_image(picture)) {
            if picture != previous_picture {
                fresh += 1;
                previous_picture = picture;
            }
            let top = ScreenImage {
                width: 400,
                height: 240,
                pixels: &[],
                gpu: Some(gpu),
            };
            if presented == 0 {
                report(&format!(
                    "Submitting the first shared GPU frame at guest frame {frame}"
                ));
            }
            presenter.present(top, empty(), empty(), &overlay)?;
            overlay.free.clear();
            presented += 1;
        }
        display_seconds += display_start.elapsed().as_secs_f64();
        sample_ms.push(frame_start.elapsed().as_secs_f64() * 1000.0);
        if frame % 120 == 0 {
            let seconds = sample_start.elapsed().as_secs_f64().max(f64::EPSILON);
            sample_ms.sort_unstable_by(f64::total_cmp);
            let p95_ms = sample_ms[113];
            report(&format!(
                "Guest frame {frame}: {:.1} guest Hz, {:.1} new game FPS, {p95_ms:.1} ms P95; guest {:.1} ms and display {:.1} ms per refresh",
                120.0 / seconds, f64::from(fresh) / seconds,
                guest_seconds * 1000.0 / 120.0, display_seconds * 1000.0 / 120.0
            ));
            if let Some(timing) = system.host_timings.replace(crate::HostTimings::default()) {
                let interpreted = system.interpreted_instructions - interpreted_before;
                interpreted_before = system.interpreted_instructions;
                report(&guest_breakdown(&timing, interpreted));
            }
            #[cfg(feature = "ps5-audio")]
            if let Some(output) = &audio {
                let (queued, underruns) = output.status();
                if underruns != 0 {
                    report(&format!("  audio: {underruns} underruns, {queued} frames queued"));
                }
            }
            fresh = 0;
            guest_seconds = 0.0;
            display_seconds = 0.0;
            sample_ms.clear();
            sample_start = std::time::Instant::now();
        }
    }
    if presented == 0 {
        return Err("no top-screen frames from the shared GPU renderer".into());
    }
    report(&format!(
        "Presented {presented} shared GPU frames; shutting down"
    ));
    #[cfg(feature = "ps5-audio")]
    drop(audio);
    #[cfg(feature = "ps5-aot")]
    achievements.finish();
    drop(system);
    drop(presenter);
    report("Guest and Vulkan shutdown completed");
    Ok(())
}
