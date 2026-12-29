//! Linux-only test adapter. Windows packages never load libjpeg-turbo CLI
//! tools. Reference comparisons and WIC qualification are separate test lanes.
use super::Raster;
use mirelle_core::{Code, Result, checked_buffer};
use std::{
    io::{Read, Write},
    process::{Command, Stdio},
};

// Read the PNM prefix separately so no raster has to be shifted in memory.
// Own the reader here. An early return closes the pipe before we join the
// stdin writer, including when the decoder produces malformed output.
fn read_rgb(mut source: impl Read, header: &[u8], size: usize) -> Result<Vec<u8>> {
    let mut prefix = vec![0; header.len()];
    source.read_exact(&mut prefix).map_err(|_| Code::Codec)?;
    if prefix != header {
        return Err(Code::Invalid);
    }
    let limit = size.checked_add(1).ok_or(Code::ImageLimit)?;
    let mut bytes = Vec::with_capacity(limit);
    source
        .take(limit as u64)
        .read_to_end(&mut bytes)
        .map_err(|_| Code::Codec)?;
    if bytes.len() > size {
        return Err(Code::Limit);
    }
    if bytes.len() != size {
        return Err(Code::Codec);
    }
    Ok(bytes)
}

fn run(args: &[&str], input: &[u8], header: &[u8], size: usize) -> Result<Vec<u8>> {
    let mut child = Command::new("djpeg")
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| Code::Worker)?;
    let mut stdin = child.stdin.take().ok_or(Code::Worker)?;
    let stdout = child.stdout.take().ok_or(Code::Worker)?;
    let (pixels, write) = std::thread::scope(|scope| {
        let writer = scope.spawn(move || stdin.write_all(input));
        let pixels = read_rgb(stdout, header, size);
        (pixels, writer.join())
    });
    let status = child.wait().map_err(|_| Code::Worker)?;
    let bytes = pixels?;
    // libjpeg-turbo stops consuming stdin as soon as the requested scanlines
    // have been decoded. This is legal only for a successful -crop with the
    // exact PNM byte count. Full validation still consumes every input byte.
    let complete = match write {
        Ok(Ok(())) => true,
        Ok(Err(e)) => args.contains(&"-crop") && e.kind() == std::io::ErrorKind::BrokenPipe,
        Err(_) => false,
    };
    if !status.success() || !complete {
        return Err(Code::Codec);
    }
    Ok(bytes)
}
pub(super) fn decode(
    bytes: &[u8],
    full_width: u32,
    full_height: u32,
    region: super::raster::Region,
) -> Result<Raster> {
    let super::raster::Region {
        x,
        y,
        width,
        height,
    } = region;
    let mut args = vec!["-strict", "-rgb", "-pnm"];
    let crop = format!("{width}x{height}+{x}+{y}");
    if (width, height) != (full_width, full_height) {
        args.extend(["-crop", crop.as_str()]);
    }
    let header = format!("P6\n{width} {height}\n255\n");
    let stride = width.checked_mul(3).ok_or(Code::ImageLimit)?;
    let size = checked_buffer(width, height, stride, 3, usize::MAX)?;
    let v = run(&args, bytes, header.as_bytes(), size)?;
    Ok(Raster {
        width,
        height,
        channels: 3,
        key: None,
        blue_first: false,
        bytes: v,
    })
}
pub(super) fn encode(r: &Raster, q: u8) -> Result<Vec<u8>> {
    super::jpeg::software_encode(r, q)
}

#[cfg(test)]
#[path = "turbo_tests.rs"]
mod tests;
