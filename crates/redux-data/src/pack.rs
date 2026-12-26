use std::path::Path;

use redux_core::Game;

use crate::{Error, GameDataPack, Result};

const MAGIC: &[u8; 8] = b"REDUXPAK";
pub const PACK_VERSION: u32 = 1;
const HEADER_LEN: usize = 20;

pub fn write_pack_bytes(pack: &GameDataPack) -> Result<Vec<u8>> {
    let payload = serde_json::to_vec(pack)?;
    let compressed = zstd::encode_all(payload.as_slice(), 3)?;
    let crc = crc32fast::hash(&compressed);
    let game_byte: u8 = match pack.game {
        Game::Poe1 => 1,
        Game::Poe2 => 2,
    };

    let mut out = Vec::with_capacity(HEADER_LEN + compressed.len());
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&PACK_VERSION.to_le_bytes());
    out.push(game_byte);
    out.extend_from_slice(&[0u8; 3]);
    out.extend_from_slice(&crc.to_le_bytes());
    out.extend_from_slice(&compressed);
    Ok(out)
}

pub fn read_pack_bytes(bytes: &[u8]) -> Result<GameDataPack> {
    if bytes.len() < HEADER_LEN {
        return Err(Error::InvalidPack("pack shorter than header".into()));
    }
    if &bytes[0..8] != MAGIC {
        return Err(Error::InvalidPack("bad pack magic".into()));
    }
    let version = u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]);
    if version != PACK_VERSION {
        return Err(Error::InvalidPack(format!(
            "unsupported pack version {version}, expected {PACK_VERSION}"
        )));
    }
    let expected_game = match bytes[12] {
        1 => Game::Poe1,
        2 => Game::Poe2,
        other => return Err(Error::InvalidPack(format!("unknown game id {other}"))),
    };
    let expected_crc = u32::from_le_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
    let compressed = &bytes[HEADER_LEN..];
    let actual_crc = crc32fast::hash(compressed);
    if actual_crc != expected_crc {
        return Err(Error::InvalidPack("pack checksum mismatch".into()));
    }
    let payload = zstd::decode_all(compressed)?;
    let pack: GameDataPack = serde_json::from_slice(&payload)?;
    if pack.game != expected_game {
        return Err(Error::InvalidPack("header game mismatch".into()));
    }
    Ok(pack)
}

pub fn write_pack(path: &Path, pack: &GameDataPack) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let bytes = write_pack_bytes(pack)?;
    std::fs::write(path, bytes)?;
    Ok(())
}

pub fn read_pack(path: &Path) -> Result<GameDataPack> {
    let bytes = std::fs::read(path)?;
    read_pack_bytes(&bytes)
}
