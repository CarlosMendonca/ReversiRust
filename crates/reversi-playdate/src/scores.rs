//! High score storage, Playdate file persistence (`highscores.bin`), and RTC date stamping.

use core::ffi::*;

use pd::ffi::*;
use reversi_core::GameMode;

use crate::app::Difficulty;

/// Number of tracked `(GameMode, AI Difficulty)` combinations: 2 modes x 5 AI tiers.
pub(crate) const NUM_SCORE_SLOTS: usize = 10;

const MAGIC: &[u8; 8] = b"RVHS\x01\x00\x00\x00";
const ENTRY_BYTES: usize = 5;
const FILE_BYTES: usize = MAGIC.len() + NUM_SCORE_SLOTS * ENTRY_BYTES; // 58 bytes
const SCORES_FILENAME: &CStr = c"highscores.bin";

const AI_DIFFICULTIES: [Difficulty; 5] = [
    Difficulty::Random,
    Difficulty::Easy,
    Difficulty::Medium,
    Difficulty::Hard,
    Difficulty::Master,
];

/// Calendar date retrieved from Playdate's real-time clock.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct DateStamp {
    pub(crate) year: u16,
    pub(crate) month: u8,
    pub(crate) day: u8,
}

/// Best player winning disc count (`1..=64`) and the date it was achieved (`score == 0` = unset).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct HighScoreEntry {
    pub(crate) score: u8,
    pub(crate) date: DateStamp,
}

impl HighScoreEntry {
    pub(crate) fn is_set(self) -> bool {
        self.score > 0
    }
}

/// Fixed-size high score table for all `(GameMode, AI Difficulty)` combinations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct HighScoreTable {
    entries: [HighScoreEntry; NUM_SCORE_SLOTS],
}

impl Default for HighScoreTable {
    fn default() -> Self {
        Self {
            entries: [HighScoreEntry::default(); NUM_SCORE_SLOTS],
        }
    }
}

impl HighScoreTable {
    /// Map `(GameMode, Difficulty)` to its slot index (`None` for 2P Hot-Seat).
    pub(crate) fn slot_index(mode: GameMode, difficulty: Difficulty) -> Option<usize> {
        let diff_idx = match difficulty {
            Difficulty::HotSeat => return None,
            Difficulty::Random => 0,
            Difficulty::Easy => 1,
            Difficulty::Medium => 2,
            Difficulty::Hard => 3,
            Difficulty::Master => 4,
        };
        let mode_offset = match mode {
            GameMode::Ollehto => 0,
            GameMode::Reversi => 5,
        };
        Some(mode_offset + diff_idx)
    }

    /// Return `(GameMode, Difficulty)` metadata for a row index in `0..NUM_SCORE_SLOTS`.
    pub(crate) fn row_meta(idx: usize) -> (GameMode, Difficulty) {
        let mode = if idx < 5 {
            GameMode::Ollehto
        } else {
            GameMode::Reversi
        };
        let difficulty = AI_DIFFICULTIES[idx % 5];
        (mode, difficulty)
    }

    pub(crate) fn entry(&self, idx: usize) -> HighScoreEntry {
        self.entries[idx]
    }

    /// Record a player win with `player_discs`. Returns `true` if it beat the previous high score.
    pub(crate) fn record_win(
        &mut self,
        mode: GameMode,
        difficulty: Difficulty,
        player_discs: u8,
        date: DateStamp,
    ) -> bool {
        let Some(idx) = Self::slot_index(mode, difficulty) else {
            return false;
        };
        if player_discs == 0 || player_discs > 64 {
            return false;
        }
        if player_discs > self.entries[idx].score {
            self.entries[idx] = HighScoreEntry {
                score: player_discs,
                date,
            };
            true
        } else {
            false
        }
    }

    /// Clear all stored high scores.
    pub(crate) fn reset(&mut self) {
        self.entries = [HighScoreEntry::default(); NUM_SCORE_SLOTS];
    }

    fn encode(&self) -> [u8; FILE_BYTES] {
        let mut buf = [0u8; FILE_BYTES];
        buf[..8].copy_from_slice(MAGIC);
        for (i, entry) in self.entries.iter().enumerate() {
            let off = 8 + i * ENTRY_BYTES;
            buf[off] = entry.score;
            let year_bytes = entry.date.year.to_le_bytes();
            buf[off + 1] = year_bytes[0];
            buf[off + 2] = year_bytes[1];
            buf[off + 3] = entry.date.month;
            buf[off + 4] = entry.date.day;
        }
        buf
    }

    fn decode(buf: &[u8]) -> Option<Self> {
        if buf.len() < FILE_BYTES || &buf[..8] != MAGIC {
            return None;
        }
        let mut table = Self::default();
        for i in 0..NUM_SCORE_SLOTS {
            let off = 8 + i * ENTRY_BYTES;
            let score = buf[off];
            let year = u16::from_le_bytes([buf[off + 1], buf[off + 2]]);
            let month = buf[off + 3];
            let day = buf[off + 4];
            if score <= 64 {
                table.entries[i] = HighScoreEntry {
                    score,
                    date: DateStamp { year, month, day },
                };
            }
        }
        Some(table)
    }

    /// Load persisted high scores from Playdate's per-game Data directory.
    /// Falls back to an empty table on first launch or corrupt data.
    pub(crate) fn load_from_playdate() -> Self {
        let file = unsafe {
            api!(file.open)(SCORES_FILENAME.as_ptr(), FileOptions::kFileReadData)
        };
        if file.is_null() {
            return Self::default();
        }

        let mut buf = [0u8; FILE_BYTES];
        let read_bytes = unsafe {
            api!(file.read)(file, buf.as_mut_ptr() as *mut c_void, FILE_BYTES as c_uint)
        };
        unsafe {
            let _ = api!(file.close)(file);
        }

        if read_bytes as usize == FILE_BYTES {
            Self::decode(&buf).unwrap_or_default()
        } else {
            Self::default()
        }
    }

    /// Persist the high score table to Playdate's per-game Data directory.
    pub(crate) fn save_to_playdate(&self) {
        let file = unsafe {
            api!(file.open)(SCORES_FILENAME.as_ptr(), FileOptions::kFileWrite)
        };
        if file.is_null() {
            println!("reversi-playdate: failed to open highscores.bin for writing");
            return;
        }

        let buf = self.encode();
        let written = unsafe {
            api!(file.write)(file, buf.as_ptr() as *const c_void, FILE_BYTES as c_uint)
        };
        if written as usize != FILE_BYTES {
            println!("reversi-playdate: short write saving highscores.bin");
        }
        unsafe {
            let _ = api!(file.close)(file);
        }
    }
}

/// Read the current local calendar date from Playdate's hardware RTC.
pub(crate) fn current_date() -> DateStamp {
    let utc_secs = unsafe { api!(system.getSecondsSinceEpoch)(core::ptr::null_mut()) };
    let tz_offset = unsafe { api!(system.getTimezoneOffset)() };
    let local_secs = ((utc_secs as i64) + (tz_offset as i64)).max(0) as u32;

    let mut dt = PDDateTime {
        year: 2000,
        month: 1,
        day: 1,
        weekday: 1,
        hour: 0,
        minute: 0,
        second: 0,
    };
    unsafe {
        api!(system.convertEpochToDateTime)(local_secs, &mut dt);
    }

    DateStamp {
        year: dt.year,
        month: dt.month,
        day: dt.day,
    }
}
