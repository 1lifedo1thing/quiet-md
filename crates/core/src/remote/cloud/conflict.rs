//! Conflict records (cloud-sync.md §6.5): where cloud sync puts "theirs"
//! when both devices changed the same block, instead of the conflict copy
//! GitHub sync writes next to the file. A record lives only on the device
//! that found the conflict, in the app's data (never in the folder, so it is
//! never synced); the editor shows a bar over the blocks it names and the
//! record is deleted once the person picks.
//!
//! `<app data>/roots/<folder key>/conflicts/<document id>/<time>.json`

use super::super::{Error, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Conflict {
    /// The document's path in the folder when the conflict was found.
    pub path: String,
    /// The other device's whole document, as it was.
    #[serde(with = "b64")]
    pub theirs: Vec<u8>,
    pub theirs_device: String,
    /// The blocks that differ, by id in the merged document (ours kept there).
    pub regions: Vec<Region>,
    /// Milliseconds since 1970.
    pub time: u64,
}

/// One place where ours was kept over theirs: a run of top-level blocks.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Region {
    /// Ids of our blocks in the merged document (empty: theirs added blocks there, after `after`).
    pub ours: Vec<String>,
    /// Ids of their blocks in `theirs`.
    pub theirs: Vec<String>,
    /// The block before the region in the merged document, for placing the bar when `ours` is empty.
    pub after: Option<String>,
}

/// The folder that holds one root's conflict records.
pub fn dir(app_data: &Path, root_key: &str) -> PathBuf { app_data.join("roots").join(root_key).join("conflicts") }

/// Writes a record for document `doc_id`; returns its file.
pub fn save(app_data: &Path, root_key: &str, doc_id: &str, c: &Conflict) -> Result<PathBuf> {
    let d = dir(app_data, root_key).join(doc_id);
    crate::vfs::create_dir_all(&d).map_err(|e| Error::Local(format!("{}: {e}", d.display())))?;
    let p = d.join(format!("{}.json", c.time));
    let bytes = serde_json::to_vec_pretty(c).map_err(|e| Error::Local(e.to_string()))?;
    crate::store::write_atomic(&p, &bytes).map_err(|e| Error::Local(format!("{}: {e}", p.display())))?;
    Ok(p)
}

/// A document's records, oldest first, with their files.
pub fn load(app_data: &Path, root_key: &str, doc_id: &str) -> Vec<(PathBuf, Conflict)> {
    let d = dir(app_data, root_key).join(doc_id);
    let mut out: Vec<(PathBuf, Conflict)> = crate::vfs::read_dir(&d).into_iter().flatten().flatten()
        .filter_map(|e| { let p = e.path(); let c = serde_json::from_slice(&crate::vfs::read(&p).ok()?).ok()?; Some((p, c)) })
        .collect();
    out.sort_by_key(|(_, c)| c.time);
    out
}

/// How many records a root has, for the folder's status.
pub fn count(app_data: &Path, root_key: &str) -> usize {
    crate::vfs::read_dir(dir(app_data, root_key)).into_iter().flatten().flatten()
        .map(|e| crate::vfs::read_dir(e.path()).into_iter().flatten().flatten().count()).sum()
}

/// The person picked: the record is done with.
pub fn resolve(file: &Path) -> Result<()> {
    match crate::vfs::remove_file(file) {
        Ok(()) => { if let Some(d) = file.parent() { let _ = crate::vfs::remove_dir(d); } Ok(()) }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(Error::Local(format!("{}: {e}", file.display()))),
    }
}

mod b64 {
    use base64::Engine;
    use serde::{Deserialize, Deserializer, Serializer};
    pub fn serialize<S: Serializer>(b: &[u8], s: S) -> Result<S::Ok, S::Error> { s.serialize_str(&base64::engine::general_purpose::STANDARD.encode(b)) }
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<u8>, D::Error> {
        let s = String::deserialize(d)?;
        base64::engine::general_purpose::STANDARD.decode(s).map_err(serde::de::Error::custom)
    }
}
