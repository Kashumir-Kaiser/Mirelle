//! A private scratch file for just the selected pair. Each block is hashed
//! after the fit worker exits. A new process gets only authenticated rows.
//! No JPEG parser or full-sized image buffer runs in the desktop process.
use super::*;
use crate::process::Receipt;
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{Seek, SeekFrom, Write},
    path::Path,
};

pub(super) struct Rows {
    folder: files::Folder,
    stamp: files::Fingerprint,
    offset: u64,
    block: usize,
    digests: [Vec<files::Hash>; 2],
}

pub(in crate::review) fn eligible(
    cache: &Path,
    doc: Document,
    crop: Crop,
    payload: &[Payload<'_>],
) -> bool {
    let Ok(total) = crop.indexed_bytes(doc) else {
        return false;
    };
    // Avoid consuming the minimum reserve or displacing a staged save.
    payload.len() == 2
        && payload.iter().all(|p| p.size <= 16 << 20)
        && files::space(cache, total + (128 << 20)).is_ok()
}

impl Rows {
    pub(super) fn open(
        receipt: Receipt,
        doc: Document,
        crop: Crop,
        budget: &Budget<'_>,
    ) -> Result<(Preview, Detail)> {
        let size = crop.indexed_bytes(doc)?;
        let mut file = files::checked_file(&receipt.folder.path.join(wire::PIXELS), size)?;
        let stamp = files::fingerprint(&file)?;
        if stamp.bytes != size {
            return Err(Code::Invalid);
        }
        let offset = crop.response_bytes(doc)? as u64;
        let (view, detail) = read_pair((&mut file).take(offset), doc, crop)?;
        let Document::Jpeg { width, .. } = doc else {
            return Err(Code::Protocol);
        };
        let block = (width * wire::BLOCK_ROWS * 3) as usize;
        let mut digests = [vec![], vec![]];
        let mut buf = vec![0; block];
        for side in &mut digests {
            let mut left = wire::raster_bytes(doc)? as usize;
            while left > 0 {
                budget.check()?;
                let n = left.min(block);
                file.read_exact(&mut buf[..n])?;
                side.push(Sha256::digest(&buf[..n]).into());
                left -= n;
            }
        }
        if files::fingerprint(&file)? != stamp {
            return Err(Code::Invalid);
        }
        let rows = Self {
            folder: receipt.folder,
            stamp,
            offset,
            block,
            digests,
        };
        Ok((
            view,
            Detail {
                row: 0,
                pair: detail.ok_or(Code::Invalid)?,
                first: None,
                rows: Some(rows),
            },
        ))
    }
    pub(super) fn stage(
        &self,
        root: &Path,
        doc: Document,
        view: Crop,
        budget: &Budget<'_>,
    ) -> Result<()> {
        let band = wire::Band::new(doc, view)?;
        let mut file = files::checked_file(&self.folder.path.join(wire::PIXELS), self.stamp.bytes)?;
        if files::fingerprint(&file)? != self.stamp {
            return Err(Code::Invalid);
        }
        let mut target =
            std::io::BufWriter::with_capacity(65536, File::create_new(root.join(wire::ROWS))?);
        let stride = self.block / wire::BLOCK_ROWS as usize;
        let col = band.x as usize * 3;
        let end = col + band.width as usize * 3;
        let mut buf = vec![0; self.block];
        let first = (band.y / wire::BLOCK_ROWS) as usize;
        for (i, digests) in self.digests.iter().enumerate() {
            let start =
                self.offset + i as u64 * wire::raster_bytes(doc)? + (first * self.block) as u64;
            file.seek(SeekFrom::Start(start))?;
            let mut left = stride * band.rows as usize;
            for hash in digests.iter().skip(first) {
                if left == 0 {
                    break;
                }
                budget.check()?;
                let n = left.min(self.block);
                file.read_exact(&mut buf[..n])?;
                let actual: files::Hash = Sha256::digest(&buf[..n]).into();
                if actual != *hash {
                    return Err(Code::Invalid);
                }
                // Authenticate full blocks, then transfer only the requested columns.
                for row in buf[..n].chunks_exact(stride) {
                    target.write_all(&row[col..end])?;
                }
                left -= n;
            }
            if left != 0 {
                return Err(Code::Invalid);
            }
        }
        if files::fingerprint(&file)? != self.stamp {
            return Err(Code::Invalid);
        }
        target.flush()?;
        budget.check()
    }
}
