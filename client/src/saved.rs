//! What the game remembers until it is started again.
//!
//! None of it is needed to play. Whatever is wrong with the file, the game
//! starts without it.

use serde::{Deserialize, Serialize};
use shared::protocol::{clean_address, clean_name, PLAYERS_PER_GAME};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, Write};
use std::path::Path;
use uuid::Uuid;

/// How many games can run on one computer and still remember something.
const MOST_FILES: usize = *PLAYERS_PER_GAME.end();

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Saved {
    /// The server that the player chose last. Empty if they never did.
    pub(crate) address: String,
    /// The name that they chose last. Empty if they never did.
    pub(crate) name: String,
    /// What this server needs to let them back into their game. Only there
    /// while they are in one.
    pub(crate) token: Option<Uuid>,
}

impl Saved {
    /// Drops what can't be right. Someone may have changed the file.
    fn clean(self) -> Self {
        let address = clean_address(&self.address).unwrap_or_default();
        let name = clean_name(&self.name).unwrap_or_default().to_owned();
        let is_complete = !address.is_empty() && !name.is_empty();
        Saved {
            token: self.token.filter(|_| is_complete),
            address,
            name,
        }
    }
}

/// Where [`Saved`] is kept.
///
/// Two games on one computer must not use the same token: the server would think
/// that they are the same player. So each of them takes a file that no other one
/// uses, and locks it. The system unlocks it when the game ends, even if it
/// crashes, and the next one that is started continues with it.
#[derive(Debug)]
pub(crate) struct SaveFile {
    /// Without a file, everything is forgotten when the game ends.
    file: Option<File>,
    saved: Saved,
}

impl SaveFile {
    /// Takes the first file in this folder that is free.
    pub(crate) fn open(folder: Option<&Path>) -> Self {
        let mut file = folder.and_then(free_file);
        let saved = file.as_mut().map(read).unwrap_or_default();
        SaveFile { file, saved }
    }

    pub(crate) fn saved(&self) -> &Saved {
        &self.saved
    }

    /// Changes what is remembered, and writes it down if it is something new.
    pub(crate) fn update(&mut self, change: impl FnOnce(&mut Saved)) {
        let before = self.saved.clone();
        change(&mut self.saved);
        if self.saved == before {
            return;
        }
        if let Some(Err(e)) = self.file.as_mut().map(|file| write(file, &self.saved)) {
            log::warn!("Can't remember this for the next time: {e}");
        }
    }
}

fn free_file(folder: &Path) -> Option<File> {
    if let Err(e) = fs::create_dir_all(folder) {
        log::warn!("Nothing is remembered without {}: {e}", folder.display());
        return None;
    }
    (1..=MOST_FILES).find_map(|number| {
        let path = folder.join(format!("player-{number}.json"));
        match open_locked(&path) {
            Ok(file) => Some(file),
            Err(e) => {
                log::info!("Can't use {}: {e}", path.display());
                None
            }
        }
    })
}

fn open_locked(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    let options = options.read(true).write(true).create(true).truncate(false);
    let file = options.open(path)?;
    file.try_lock()?;
    Ok(file)
}

fn read(file: &mut File) -> Saved {
    let mut text = String::new();
    let result = file.read_to_string(&mut text).and_then(|_| {
        if text.is_empty() {
            return Ok(Saved::default()); // It was just created.
        }
        Ok(serde_json::from_str::<Saved>(&text)?)
    });
    result.map(Saved::clean).unwrap_or_else(|e| {
        log::warn!("What was remembered from the last time can't be read: {e}");
        Saved::default()
    })
}

fn write(file: &mut File, saved: &Saved) -> io::Result<()> {
    let text = serde_json::to_string_pretty(saved)?;
    file.rewind()?;
    file.set_len(0)?;
    file.write_all(text.as_bytes())
}

#[cfg(test)]
pub(crate) mod tests;
