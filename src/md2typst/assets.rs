use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{self, Read, Seek},
    path::Path,
};

fn fingerprint(mut data: impl Read) -> io::Result<[u8; 32]> {
    let mut hash = Sha256::new();
    io::copy(&mut data, &mut hash)?;
    Ok(hash.finalize().into())
}

// The output directory may already contain source images. Never truncate them,
// even if another image or a generated diagram wants the same filename.
pub(super) fn store_image(
    dir: &Path,
    preferred: &str,
    mut data: impl Read + Seek,
) -> io::Result<String> {
    let mut name = preferred.to_owned();
    if dir.join(&name).try_exists()? {
        let digest = fingerprint(&mut data)?;
        let matches = |name: &str| {
            File::open(dir.join(name))
                .and_then(fingerprint)
                .is_ok_and(|previous| previous == digest)
        };
        if matches(&name) {
            return Ok(name);
        }
        let (stem, ext) = preferred
            .rsplit_once('.')
            .ok_or(io::ErrorKind::InvalidInput)?;
        let suffix = u64::from_be_bytes(digest[..8].try_into().unwrap());
        name = format!("{stem}-{suffix:016x}.{ext}");
        if matches(&name) {
            return Ok(name);
        }
        data.rewind()?;
    }
    let mut stage = tempfile::NamedTempFile::new_in(dir)?;
    io::copy(&mut data, &mut stage)?;
    stage.persist_noclobber(dir.join(&name))?;
    Ok(name)
}
