//! Metadata is bounded, inspected and carried as bytes. Never use user profiles
//! to select a COM component, path, command, or plug-in.
use mirelle_core::{Code, METADATA_BYTES, Result};

pub(super) fn be32(data: &[u8]) -> Result<u32> {
    Ok(u32::from_be_bytes(
        data.get(..4).ok_or(Code::Metadata)?.try_into().unwrap(),
    ))
}

pub(super) fn profile(data: &[u8]) -> Result<()> {
    if !(132..=METADATA_BYTES).contains(&data.len())
        || be32(data)? as usize != data.len()
        || &data[36..40] != b"acsp"
        || &data[16..20] != b"RGB "
    {
        return Err(Code::Metadata);
    }
    let count = be32(&data[128..])? as usize;
    if count > (data.len() - 132) / 12 {
        return Err(Code::Metadata);
    }
    for tag in data[132..].as_chunks::<12>().0.iter().take(count) {
        let start = be32(&tag[4..])? as usize;
        let len = be32(&tag[8..])? as usize;
        if start < 132 + count * 12 || start > data.len() || len > data.len() - start {
            return Err(Code::Metadata);
        }
    }
    Ok(())
}

struct Tiff<'a> {
    bytes: &'a [u8],
    little: bool,
}
impl Tiff<'_> {
    fn field(&self, offset: usize, n: usize) -> Result<&[u8]> {
        self.bytes
            .get(offset..offset.checked_add(n).ok_or(Code::Metadata)?)
            .ok_or(Code::Metadata)
    }
    fn u16(&self, start: usize) -> Result<u16> {
        let v = self.field(start, 2)?.try_into().unwrap();
        Ok(if self.little {
            u16::from_le_bytes(v)
        } else {
            u16::from_be_bytes(v)
        })
    }
    fn u32(&self, start: usize) -> Result<u32> {
        let v = self.field(start, 4)?.try_into().unwrap();
        Ok(if self.little {
            u32::from_le_bytes(v)
        } else {
            u32::from_be_bytes(v)
        })
    }
}

/// Support IFD0 plus Exif, GPS and interoperability directories. A nonzero
/// next directory can carry an embedded thumbnail, so never silently drop it.
pub(super) fn exif(data: &[u8]) -> Result<u8> {
    if data.len() < 14 || data.len() > METADATA_BYTES || !matches!(&data[..2], b"II" | b"MM") {
        return Err(Code::Metadata);
    }
    let t = Tiff {
        bytes: data,
        little: &data[..2] == b"II",
    };
    if t.u16(2)? != 42 {
        return Err(Code::Metadata);
    }
    let mut stack = vec![(t.u32(4)? as usize, true)];
    let mut seen = Vec::new();
    let mut orientation = None;
    let mut remaining = 2048usize;
    while let Some((offset, primary)) = stack.pop() {
        if offset < 8 || seen.len() >= 8 || seen.contains(&offset) {
            return Err(Code::Metadata);
        }
        seen.push(offset);
        let entries = t.u16(offset)? as usize;
        remaining = remaining.checked_sub(entries).ok_or(Code::Metadata)?;
        let end = offset + 2 + 12 * entries;
        if t.u32(end)? != 0 {
            return Err(Code::Metadata);
        }
        let mut tags = std::collections::BTreeSet::new();
        for i in 0..entries {
            let pos = offset + 2 + 12 * i;
            let tag = t.u16(pos)?;
            if !tags.insert(tag) {
                return Err(Code::Metadata);
            }
            let kind = t.u16(pos + 2)?;
            let count = t.u32(pos + 4)? as usize;
            let size = match kind {
                1 | 2 | 6 | 7 => 1,
                3 | 8 => 2,
                4 | 9 | 11 => 4,
                5 | 10 | 12 => 8,
                _ => return Err(Code::Metadata),
            };
            let len = count.checked_mul(size).ok_or(Code::Metadata)?;
            if len == 0 {
                return Err(Code::Metadata);
            }
            let value = if len <= 4 {
                pos + 8
            } else {
                t.u32(pos + 8)? as usize
            };
            t.field(value, len)?;
            match tag {
                0x0112 => {
                    if !primary || kind != 3 || count != 1 || orientation.is_some() {
                        return Err(Code::Metadata);
                    }
                    let n = t.u16(value)?;
                    if !(1..=8).contains(&n) {
                        return Err(Code::Metadata);
                    }
                    orientation = Some(n as u8);
                }
                0x8769 | 0x8825 | 0xa005 => {
                    if kind != 4 || count != 1 {
                        return Err(Code::Metadata);
                    }
                    stack.push((t.u32(value)? as usize, false));
                }
                0x0201 | 0x0202 | 0x014a | 0x0111 | 0x0117 => return Err(Code::Metadata),
                _ => {}
            }
        }
    }
    Ok(orientation.unwrap_or(1))
}

#[cfg(test)]
#[path = "metadata_tests.rs"]
mod tests;
