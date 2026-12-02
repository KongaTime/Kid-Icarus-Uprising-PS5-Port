//! The PS5 port's own achievements. Kid Icarus has none of its own and a homebrew
//! title cannot award PlayStation trophies, so the port keeps a list
//! (`kiu/ps5/achievements.txt`), watches what the game shows and does, saves what
//! has been earned beside the game's data, and shows each unlock with a banner
//! (`ps5_menu::AchievementBanner`) and a chime (`chime`, mixed into the audio).

use std::path::{Path, PathBuf};

use crate::aim_mouse::Screen;
use crate::System;

const LIST: &str = include_str!("../../../kiu/ps5/achievements.txt");

/// one achievement as the list names it
pub(super) struct Entry {
    pub(super) id: &'static str,
    pub(super) name: &'static str,
}

pub(super) fn entries() -> Vec<Entry> {
    LIST.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .filter_map(|line| {
            let mut fields = line.splitn(3, '|');
            Some(Entry { id: fields.next()?, name: fields.next()? })
        })
        .collect()
}

/// chapters whose clear is an achievement of its own, `chapter-N`
const CHAPTERS: [u32; 6] = [1, 5, 9, 15, 20, 25];

pub(super) struct Achievements {
    entries: Vec<Entry>,
    /// the ids earned, with when (seconds since 1970)
    unlocked: Vec<(String, u64)>,
    play_seconds: f64,
    gyro_seconds: f64,
    powers: u32,
    clears: u32,
    file: PathBuf,
    since_save: f64,
    /// the chapter Chapter Select last outlined, the chapter a battle belongs to
    /// once it starts, and what the previous frame showed
    selected: Option<u32>,
    playing: Option<u32>,
    was_battle: bool,
    was_results: bool,
}

impl Achievements {
    pub(super) fn load(data_dir: &Path) -> Achievements {
        let mut achievements = Achievements {
            entries: entries(),
            unlocked: Vec::new(),
            play_seconds: 0.0,
            gyro_seconds: 0.0,
            powers: 0,
            clears: 0,
            file: data_dir.join("ps5-achievements.txt"),
            since_save: 0.0,
            selected: None,
            playing: None,
            was_battle: false,
            was_results: false,
        };
        if let Ok(text) = std::fs::read_to_string(&achievements.file) {
            for line in text.lines() {
                let Some((key, value)) = line.split_once('=') else { continue };
                match key.trim() {
                    "play" => achievements.play_seconds = value.trim().parse().unwrap_or(0.0),
                    "gyro" => achievements.gyro_seconds = value.trim().parse().unwrap_or(0.0),
                    "powers" => achievements.powers = value.trim().parse().unwrap_or(0),
                    "clears" => achievements.clears = value.trim().parse().unwrap_or(0),
                    "unlocked" => {
                        if let Some((id, at)) = value.trim().split_once('@') {
                            achievements.unlocked.push((id.to_owned(), at.parse().unwrap_or(0)));
                        }
                    }
                    _ => {}
                }
            }
        }
        achievements
    }

    /// every achievement's id, in order, with whether it has been earned
    pub(super) fn list(&self) -> Vec<(&'static str, bool)> {
        self.entries
            .iter()
            .map(|entry| (entry.id, self.unlocked.iter().any(|(id, _)| id == entry.id)))
            .collect()
    }

    pub(super) fn earned(&self) -> usize {
        self.unlocked.len()
    }

    pub(super) fn total(&self) -> usize {
        self.entries.len()
    }

    fn save(&mut self) {
        let mut text = format!(
            "play={:.0}\ngyro={:.0}\npowers={}\nclears={}\n",
            self.play_seconds, self.gyro_seconds, self.powers, self.clears
        );
        for (id, at) in &self.unlocked {
            text.push_str(&format!("unlocked={id}@{at}\n"));
        }
        if let Err(error) = std::fs::write(&self.file, text) {
            super::report(&format!("Could not save achievements: {error}"));
        }
        self.since_save = 0.0;
    }

    /// earns an achievement once; its place in the list when it is new
    fn unlock(&mut self, id: &str, new: &mut Vec<usize>) {
        if self.unlocked.iter().any(|(kept, _)| kept == id) {
            return;
        }
        let Some(index) = self.entries.iter().position(|entry| entry.id == id) else { return };
        let at = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |since| since.as_secs());
        self.unlocked.push((id.to_owned(), at));
        super::report(&format!("Achievement unlocked: {}", self.entries[index].name));
        new.push(index);
    }

    /// Looks at a frame of the game: `seconds` it lasted, whether the gyro aimed in
    /// it and whether a power was used. The achievements earned in it, by their
    /// place in the list, for the banner.
    pub(super) fn update(&mut self, system: &System, seconds: f64, gyro: bool, power: bool) -> Vec<usize> {
        let mut new = Vec::new();
        let frame = system.frames;
        let Some(aim) = system.aim_mouse.as_ref() else { return new };
        let battle = aim.in_battle(frame);
        let screen = aim.active_screen(frame);

        // a chapter is the one Chapter Select outlined when its first battle
        // starts; a new game's first battle is Chapter 1
        if screen == Some(Screen::ChapterSelect) {
            if let Some(chapter) = aim.outlined_chapter() {
                self.selected = Some(chapter);
            }
            self.playing = None;
        }
        if battle && !self.was_battle {
            self.unlock("first-flight", &mut new);
            if self.playing.is_none() {
                self.playing = Some(self.selected.unwrap_or(1));
                super::report(&format!("Chapter {} started", self.playing.unwrap_or(1)));
            }
        }
        self.was_battle = battle;

        // its results after it, once
        let results = screen == Some(Screen::ChapterResults);
        if results && !self.was_results {
            if let Some(chapter) = self.playing.take() {
                self.clears += 1;
                super::report(&format!("Chapter {chapter} cleared ({} clears)", self.clears));
                if CHAPTERS.contains(&chapter) {
                    self.unlock(&format!("chapter-{chapter}"), &mut new);
                }
                if self.clears >= 10 {
                    self.unlock("clears-10", &mut new);
                }
                if self.clears >= 25 {
                    self.unlock("clears-25", &mut new);
                }
                self.save();
            }
        }
        self.was_results = results;

        match screen {
            Some(Screen::TreasureHunt) => self.unlock("treasure", &mut new),
            Some(Screen::ArmoryFuseWeapons) => self.unlock("fuse", &mut new),
            Some(Screen::Idols) => self.unlock("idols", &mut new),
            Some(Screen::FiendsCauldron) => self.unlock("cauldron", &mut new),
            _ => {}
        }

        if battle && power {
            self.powers += 1;
            if self.powers >= 25 {
                self.unlock("powers-25", &mut new);
            }
        }
        if battle && gyro {
            self.gyro_seconds += seconds;
            if self.gyro_seconds >= 300.0 {
                self.unlock("gyro-5", &mut new);
            }
        }
        self.play_seconds += seconds;
        if self.play_seconds >= 3600.0 {
            self.unlock("hour-1", &mut new);
        }
        if self.play_seconds >= 36000.0 {
            self.unlock("hour-10", &mut new);
        }

        let others = self.entries.iter().filter(|entry| entry.id != "champion").count();
        if self.unlocked.iter().filter(|(id, _)| id != "champion").count() >= others {
            self.unlock("champion", &mut new);
        }

        self.since_save += seconds;
        if !new.is_empty() || self.since_save >= 60.0 {
            self.save();
        }
        new
    }

    /// keeps the counters when the game ends
    pub(super) fn finish(&mut self) {
        self.save();
    }
}

/// The unlock chime: an original lyre-like arpeggio (a rising C major chord
/// plucked note by note, then a soft bell on top) with a short echo, 48 kHz
/// stereo, about a second and a half.
pub(super) fn chime() -> Vec<[i16; 2]> {
    const RATE: f32 = 48_000.0;
    let length = (RATE * 1.6) as usize;
    let mut left = vec![0.0f32; length];
    let mut right = vec![0.0f32; length];
    // C6, E6, G6, C7, then E7 as the bell
    let notes: [(f32, f32, f32, f32); 5] = [
        (1046.5, 0.00, 0.30, -0.4),
        (1318.5, 0.07, 0.28, -0.15),
        (1568.0, 0.14, 0.26, 0.15),
        (2093.0, 0.21, 0.24, 0.4),
        (2637.0, 0.34, 0.20, 0.0),
    ];
    for (index, &(frequency, start, level, pan)) in notes.iter().enumerate() {
        let bell = index == notes.len() - 1;
        let first = (start * RATE) as usize;
        for i in first..length {
            let t = (i - first) as f32 / RATE;
            // a pluck: quick attack, a decay a little slower for the bell, a few
            // harmonics that fade faster than the fundamental
            let attack = (t / 0.004).min(1.0);
            let decay = (-t * if bell { 2.6 } else { 4.2 }).exp();
            let tau = std::f32::consts::TAU;
            let tone = (tau * frequency * t).sin()
                + 0.35 * (tau * frequency * 2.0 * t).sin() * (-t * 9.0).exp()
                + 0.15 * (tau * frequency * 3.0 * t).sin() * (-t * 14.0).exp()
                + if bell { 0.25 * (tau * frequency * 2.76 * t).sin() * (-t * 6.0).exp() } else { 0.0 };
            let sample = tone * attack * decay * level;
            left[i] += sample * (1.0 - pan) * 0.5 * 1.4;
            right[i] += sample * (1.0 + pan) * 0.5 * 1.4;
        }
    }
    // a faint echo a fifth of a second later, the sides crossed
    let delay = (RATE * 0.19) as usize;
    for i in (delay..length).rev() {
        let (l, r) = (left[i - delay], right[i - delay]);
        left[i] += r * 0.28;
        right[i] += l * 0.28;
    }
    let fade = (RATE * 0.25) as usize;
    left.iter()
        .zip(&right)
        .enumerate()
        .map(|(i, (&l, &r))| {
            let tail = ((length - i) as f32 / fade as f32).min(1.0);
            [(l * tail * 32767.0 * 0.55) as i16, (r * tail * 32767.0 * 0.55) as i16]
        })
        .collect()
}
