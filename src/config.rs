//! Réglages persistants, sauvegardés en JSON dans `%APPDATA%\Clickr\config.json`.

use serde::{Deserialize, Serialize};
use std::{fs, path::PathBuf, time::Duration};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Button {
    Left,
    Right,
    Middle,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ClickKind {
    Single,
    Double,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Repeat {
    UntilStopped,
    Count,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Position {
    Cursor,
    Fixed,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub hours: u32,
    pub minutes: u32,
    pub seconds: u32,
    pub millis: u32,
    /// Variation aléatoire appliquée à chaque intervalle (± ms).
    pub jitter_ms: u32,
    pub button: Button,
    pub kind: ClickKind,
    pub repeat: Repeat,
    pub repeat_count: u32,
    pub position: Position,
    pub x: i32,
    pub y: i32,
    /// Code de touche virtuelle Windows du raccourci global.
    pub hotkey_vk: u32,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            hours: 0,
            minutes: 0,
            seconds: 0,
            millis: 100,
            jitter_ms: 0,
            button: Button::Left,
            kind: ClickKind::Single,
            repeat: Repeat::UntilStopped,
            repeat_count: 100,
            position: Position::Cursor,
            x: 0,
            y: 0,
            hotkey_vk: 0x75, // F6
        }
    }
}

/// Intervalle minimal entre deux clics.
pub const MIN_INTERVAL: Duration = Duration::from_millis(1);

impl Config {
    pub fn interval(&self) -> Duration {
        let ms = self.hours as u64 * 3_600_000
            + self.minutes as u64 * 60_000
            + self.seconds as u64 * 1_000
            + self.millis as u64;
        Duration::from_millis(ms).max(MIN_INTERVAL)
    }

    pub fn set_interval_ms(&mut self, ms: u64) {
        self.hours = (ms / 3_600_000) as u32;
        self.minutes = (ms / 60_000 % 60) as u32;
        self.seconds = (ms / 1_000 % 60) as u32;
        self.millis = (ms % 1_000) as u32;
    }

    fn path() -> Option<PathBuf> {
        std::env::var_os("APPDATA").map(|d| PathBuf::from(d).join("Clickr").join("config.json"))
    }

    pub fn load() -> Self {
        Self::path()
            .and_then(|p| fs::read(p).ok())
            .and_then(|bytes| {
                // Tolère un BOM UTF-8 (fichier retouché avec un éditeur Windows).
                let json = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&bytes);
                serde_json::from_slice(json).ok()
            })
            .unwrap_or_default()
    }

    pub fn save(&self) {
        let Some(path) = Self::path() else { return };
        if let Some(dir) = path.parent() {
            let _ = fs::create_dir_all(dir);
        }
        if let Ok(json) = serde_json::to_vec_pretty(self) {
            // Écriture atomique : fichier temporaire puis renommage.
            let tmp = path.with_extension("json.tmp");
            if fs::write(&tmp, json).is_ok() {
                let _ = fs::rename(tmp, path);
            }
        }
    }
}
