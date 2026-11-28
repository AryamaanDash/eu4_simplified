//! Versioned save files: magic, format version, definitions hash, then a
//! zstd-compressed postcard encoding of the world.

use crate::state::World;
use serde::{Deserialize, Serialize};

pub const MAGIC: &[u8; 8] = b"AOPSAVE\0";
pub const VERSION: u32 = 1;

#[derive(Serialize, Deserialize)]
struct SaveV1 {
    world: World,
}

pub struct Loaded {
    pub world: World,
    /// False when the save was made with different data files.
    pub defs_match: bool,
}

pub fn encode(world: &World, defs_hash: u64) -> Result<Vec<u8>, String> {
    let body = postcard::to_allocvec(&SaveV1 {
        world: world.clone(),
    })
    .map_err(|e| e.to_string())?;
    let packed = zstd::encode_all(body.as_slice(), 3).map_err(|e| e.to_string())?;
    let mut out = Vec::with_capacity(packed.len() + 20);
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&VERSION.to_le_bytes());
    out.extend_from_slice(&defs_hash.to_le_bytes());
    out.extend_from_slice(&packed);
    Ok(out)
}

pub fn decode(bytes: &[u8], defs_hash: u64) -> Result<Loaded, String> {
    if bytes.len() < 20 || &bytes[..8] != MAGIC {
        return Err("not a save file".into());
    }
    let version = u32::from_le_bytes(bytes[8..12].try_into().expect("4 bytes"));
    let hash = u64::from_le_bytes(bytes[12..20].try_into().expect("8 bytes"));
    let body = zstd::decode_all(&bytes[20..]).map_err(|e| format!("corrupt save: {e}"))?;
    let world = match version {
        1 => {
            postcard::from_bytes::<SaveV1>(&body)
                .map_err(|e| format!("corrupt save: {e}"))?
                .world
        }
        // Future: `2 => migrate_v1_to_v2(...)`.
        v => {
            return Err(format!(
                "unsupported save version {v} (this build reads up to {VERSION})"
            ))
        }
    };
    Ok(Loaded {
        world,
        defs_match: hash == defs_hash,
    })
}
