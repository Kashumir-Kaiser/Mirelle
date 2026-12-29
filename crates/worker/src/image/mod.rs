//! Restricted image codecs, structural metadata checks and paired previews.
//! No image or profile is sent to a parser in the desktop process.
#[cfg(not(windows))]
#[path = "turbo.rs"]
mod backend;
#[cfg(windows)]
#[path = "wic.rs"]
mod backend;
mod jpeg;
mod lossless;
mod metadata;
mod preview;
mod raster;
use mirelle_core::{Code, Document, FILE_BYTES, Format, Recipe, Result};
use mirelle_wire::{self as wire, Outcome, Task};
use raster::Raster;
use std::{
    fs::File,
    io::{Read, Write},
    path::Path,
};

struct Staged {
    file: File,
    size: usize,
}

impl Staged {
    fn open(path: impl AsRef<Path>) -> Result<Self> {
        let file = File::open(path)?;
        let size = file.metadata()?.len();
        if size == 0 || size > FILE_BYTES {
            return Err(Code::FileSize);
        }
        Ok(Self {
            file,
            size: size as usize,
        })
    }

    fn read(&self) -> Result<Vec<u8>> {
        let mut bytes = Vec::with_capacity(self.size);
        (&self.file)
            .take(self.size as u64 + 1)
            .read_to_end(&mut bytes)?;
        if self.size != bytes.len() {
            return Err(Code::Invalid);
        }
        Ok(bytes)
    }
}

fn read(path: impl AsRef<Path>) -> Result<Vec<u8>> {
    Staged::open(path)?.read()
}

fn write(path: impl AsRef<Path>, bytes: &[u8]) -> Result<()> {
    if bytes.is_empty() || bytes.len() as u64 > FILE_BYTES {
        return Err(Code::Limit);
    }
    let mut target = File::create_new(path)?;
    target.write_all(bytes)?;
    target.flush()?;
    Ok(())
}

fn decode(bytes: &[u8], format: Format) -> Result<(Document, Raster)> {
    match format {
        Format::Png => lossless::decode(bytes),
        Format::Jpeg => jpeg::decode(bytes),
        _ => Err(Code::Protocol),
    }
}
fn load(recipe: &Recipe, sources: &[Document]) -> Result<(Document, Vec<u8>)> {
    let expected = recipe.validate(sources)?;
    let slot = match recipe {
        Recipe::Optimize { slot } | Recipe::Jpeg { slot, .. } => *slot as usize,
        _ => return Err(Code::Protocol),
    };
    Ok((expected, read(wire::input(slot, recipe.format()))?))
}
pub(super) fn process(task: &Task) -> Result<Outcome> {
    match task {
        Task::Inspect(fmt) => {
            let bytes = read(wire::input(0, *fmt))?;
            let (doc, _) = decode(&bytes, *fmt)?;
            Ok(Outcome::Inspected(doc))
        }
        Task::Create { recipe, sources } => {
            let (expected, bytes) = load(recipe, sources)?;
            let encoded = match recipe {
                Recipe::Jpeg { quality, .. } => jpeg::encode(&bytes, expected, *quality)?,
                Recipe::Optimize { .. } => lossless::optimize(&bytes, expected)?,
                _ => return Err(Code::Protocol),
            };
            write(wire::candidate(expected.format(), true), &encoded)?;
            Ok(Outcome::Created)
        }
        Task::Validate { recipe, sources } => {
            let (expected, bytes) = load(recipe, sources)?;
            let after = read(wire::candidate(expected.format(), false))?;
            match recipe {
                Recipe::Jpeg { .. } => jpeg::validate(&bytes, &after, expected)?,
                Recipe::Optimize { .. } => lossless::validate(&bytes, &after, expected)?,
                _ => return Err(Code::Protocol),
            };
            Ok(Outcome::Verified)
        }
        Task::ValidateFit {
            recipe,
            source,
            crop,
        } => {
            let (expected, bytes) = load(recipe, &[*source])?;
            let after = read(wire::candidate(expected.format(), false))?;
            jpeg::validate_metadata(&bytes, &after, expected)?;
            let inputs = [bytes, after];
            // Only the full fit is legal here. A regional decode could
            // miss damaged data elsewhere in the candidate.
            if crop.fit_detail(expected)?.is_none() {
                return Err(Code::Protocol);
            }
            let pixels = preview::compose(
                expected,
                *crop,
                [inputs[0].len(), inputs[1].len()],
                |index| Ok(&inputs[index]),
            )?;
            write(wire::PIXELS, &pixels)?;
            Ok(Outcome::Verified)
        }
        Task::IndexedFit {
            source,
            crop,
            validate,
        } => {
            let files = [
                Staged::open(wire::input(0, Format::Jpeg))?,
                Staged::open(wire::candidate(Format::Jpeg, false))?,
            ];
            if files.iter().any(|f| f.size > 16 << 20) {
                return Err(Code::Limit);
            }
            let inputs = [files[0].read()?, files[1].read()?];
            if validate.is_some() {
                jpeg::validate_metadata(&inputs[0], &inputs[1], *source)?;
            }
            preview::indexed(*source, *crop, inputs)?;
            Ok(if validate.is_some() {
                Outcome::Verified
            } else {
                Outcome::Preview
            })
        }
        Task::BandPreview { source, crop } => {
            let pixels = preview::band(*source, *crop, File::open(wire::ROWS)?)?;
            write(wire::PIXELS, &pixels)?;
            Ok(Outcome::Preview)
        }
        Task::Preview { source, crop } => {
            let buffer = preview::pixels(*source, *crop)?;
            write(wire::PIXELS, &buffer)?;
            Ok(Outcome::Preview)
        }
    }
}

#[cfg(test)]
mod tests;
