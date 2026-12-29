//! All qpdf invocations use private ASCII aliases. User filenames and selection
//! text cannot become options, response files or shell fragments.
use mirelle_core::{
    Code, Document, Format, INSPECTION_BYTES, PAGE_COUNT, PATH_UNITS, Recipe, Result,
};
use mirelle_wire::{candidate, input};
use serde_json::Value;
use std::{
    collections::BTreeMap,
    io::Read,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

#[derive(Debug, PartialEq)]
struct Geometry {
    media: [f64; 4],
    crop: [f64; 4],
    rotation: i64,
    scale: f64,
}

#[cfg(windows)]
fn tool() -> Result<PathBuf> {
    Ok(std::env::current_exe()?
        .parent()
        .ok_or(Code::Worker)?
        .join("qpdf.exe"))
}
#[cfg(not(windows))]
fn tool() -> Result<PathBuf> {
    Ok("qpdf".into())
}

// AppContainer denies access to the NUL device used by Stdio::null.
// Anonymous pipes keep all three streams private to the worker and qpdf.
#[cfg(windows)]
fn capture() -> Result<(std::fs::File, Stdio)> {
    use std::os::windows::io::FromRawHandle;
    use windows_sys::Win32::System::Pipes::CreatePipe;
    let mut reader = std::ptr::null_mut();
    let mut writer = std::ptr::null_mut();
    // SAFETY: on success CreatePipe returns two distinct owned handles.
    unsafe {
        if CreatePipe(&mut reader, &mut writer, std::ptr::null(), 0) == 0 {
            return Err(Code::Worker);
        }
        Ok((
            std::fs::File::from_raw_handle(reader),
            Stdio::from(std::fs::File::from_raw_handle(writer)),
        ))
    }
}

fn run(args: &[&str], limit: usize) -> Result<(i32, Vec<u8>)> {
    let exe = tool()?;
    // All generated arguments are ASCII without spaces, quotes or trailing slashes.
    if exe.as_os_str().len() + 3 + args.iter().map(|s| s.len() + 1).sum::<usize>() > PATH_UNITS {
        return Err(Code::Limit);
    }
    let mut process = Command::new(exe);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        process.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    #[cfg(windows)]
    let (output, errors) = {
        let (input, eof) = capture()?;
        drop(eof);
        let (output, sink) = capture()?;
        let (errors, diagnostics) = capture()?;
        process.stdin(input).stdout(sink).stderr(diagnostics);
        (output, errors)
    };
    #[cfg(not(windows))]
    process
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped());
    let mut child = process.args(args).spawn().map_err(|_| Code::Worker)?;
    let mut bytes = Vec::new();
    // Release the parent copies of the writers before waiting for EOF.
    drop(process);
    #[cfg(windows)]
    let drain = std::thread::Builder::new()
        .spawn(move || std::io::copy(&mut { errors }, &mut std::io::sink()))
        .map_err(|_| Code::Worker)?;
    #[cfg(not(windows))]
    let output = child.stdout.take().ok_or(Code::Worker)?;
    let mut stdout = output.take((limit + 1) as u64);
    let read = stdout.read_to_end(&mut bytes);
    drop(stdout);
    if read.is_err() || bytes.len() > limit {
        let _ = child.kill();
        let _ = child.wait();
        return Err(Code::Limit);
    }
    let status = child.wait().map_err(|_| Code::Worker)?;
    #[cfg(windows)]
    drain.join().map_err(|_| Code::Worker)??;
    Ok((status.code().ok_or(Code::Worker)?, bytes))
}

fn ok(exit: i32) -> Result<()> {
    match exit {
        0 => Ok(()),
        3 => Err(Code::PdfWarning),
        2 => Err(Code::Codec),
        _ => Err(Code::Worker),
    }
}

fn encryption(exit: i32) -> Result<()> {
    match exit {
        0 => Err(Code::Protected),
        2 => Ok(()),
        _ => ok(exit),
    }
}

fn checked(args: &[&str], limit: usize) -> Result<Vec<u8>> {
    let (exit, data) = run(args, limit)?;
    ok(exit)?;
    Ok(data)
}

/// Check structural keys, including dictionaries nested inside other objects.
/// qpdf v2 distinguishes strings from PDF names and normalizes escaped names.
fn policy(objects: &Value, tagged: &mut bool) -> Result<()> {
    scan(objects, objects, tagged)
}

fn scan(objects: &Value, node: &Value, tagged: &mut bool) -> Result<()> {
    match node {
        Value::Array(a) => {
            for item in a {
                scan(objects, item, tagged)?;
            }
        }
        Value::Object(dict) => {
            for (key, child) in dict {
                // Names, flags and even empty annotation arrays can be indirect.
                // Inspect the resolved value only for these keys. Traverse the raw
                // JSON tree once so recursive PDF object graphs cannot cause recursion.
                let v = match key.as_str() {
                    "/Type" | "/FT" | "/S" | "/Marked" | "/Annots" => resolve(objects, child)?,
                    _ => child,
                };
                match key.as_str() {
                    "/Encrypt" | "/ByteRange" | "/DocMDP" | "/FieldMDP" | "/SigFlags"
                    | "/Perms" => return Err(Code::Protected),
                    "/Type" | "/FT" if matches!(v.as_str(), Some("/Sig" | "/DocTimeStamp")) => {
                        return Err(Code::Protected);
                    }
                    "/StructTreeRoot" => *tagged = true,
                    "/Marked" if v.as_bool() == Some(true) => *tagged = true,
                    "/Annots" if !v.as_array().is_some_and(Vec::is_empty) => {
                        return Err(Code::Complex);
                    }
                    "/OpenAction" | "/AA" | "/JavaScript" | "/JS" | "/XFA" | "/EmbeddedFiles"
                    | "/EF" | "/AF" | "/Collection" | "/RichMediaContent" | "/AcroForm" => {
                        return Err(Code::Complex);
                    }
                    "/Type"
                        if matches!(v.as_str(), Some("/EmbeddedFile" | "/Annot" | "/Action")) =>
                    {
                        return Err(Code::Complex);
                    }
                    "/S" if matches!(
                        v.as_str(),
                        Some(
                            "/JavaScript"
                                | "/Launch"
                                | "/GoToR"
                                | "/URI"
                                | "/SubmitForm"
                                | "/ImportData"
                                | "/Rendition"
                                | "/GoToE"
                                | "/Sound"
                                | "/Movie"
                        )
                    ) =>
                    {
                        return Err(Code::Complex);
                    }
                    _ => {}
                }
                scan(objects, child, tagged)?;
            }
        }
        _ => {}
    }
    Ok(())
}

fn resolve<'a>(objects: &'a Value, mut value: &'a Value) -> Result<&'a Value> {
    for _ in 0..128 {
        let Some(name) = value.as_str() else {
            return Ok(value);
        };
        if name.starts_with('/') {
            return Ok(value);
        }
        if !name.ends_with(" R") || name.len() > 36 {
            return Err(Code::Complex);
        }
        value = objects
            .get(format!("obj:{name}"))
            .and_then(|obj| obj.get("value"))
            .ok_or(Code::Complex)?;
    }
    Err(Code::Complex)
}

fn inherited<'a>(objects: &'a Value, mut node: &'a Value, key: &str) -> Result<Option<&'a Value>> {
    for _ in 0..128 {
        if let Some(value) = node.get(key) {
            return resolve(objects, value).map(Some);
        }
        let Some(parent) = node.get("/Parent") else {
            return Ok(None);
        };
        node = resolve(objects, parent)?;
    }
    Err(Code::Complex)
}

fn rectangle(objects: &Value, node: &Value) -> Result<[f64; 4]> {
    let fields = node
        .as_array()
        .filter(|v| v.len() == 4)
        .ok_or(Code::Complex)?;
    let mut result = [0.; 4];
    for (i, v) in fields.iter().enumerate() {
        result[i] = resolve(objects, v)?
            .as_f64()
            .filter(|v| v.is_finite())
            .ok_or(Code::Complex)?;
    }
    if result[0] >= result[2] || result[1] >= result[3] {
        return Err(Code::Complex);
    }
    Ok(result)
}

fn geometry(objects: &Value, page: &Value) -> Result<Geometry> {
    let node = resolve(objects, page.get("object").ok_or(Code::Codec)?)?;
    let media = rectangle(
        objects,
        inherited(objects, node, "/MediaBox")?.ok_or(Code::Complex)?,
    )?;
    let crop = inherited(objects, node, "/CropBox")?
        .map(|v| rectangle(objects, v))
        .transpose()?
        .unwrap_or(media);
    let rotation = match inherited(objects, node, "/Rotate")? {
        None => 0,
        Some(v) => v
            .as_i64()
            .filter(|n| n % 90 == 0)
            .ok_or(Code::Complex)?
            .rem_euclid(360),
    };
    let scale = match inherited(objects, node, "/UserUnit")? {
        None => 1.,
        Some(v) => v
            .as_f64()
            .filter(|s| *s > 0. && *s <= 75000.)
            .ok_or(Code::Complex)?,
    };
    Ok(Geometry {
        media,
        crop,
        rotation,
        scale,
    })
}

fn parse(json: &Value) -> Result<(Document, Vec<Geometry>)> {
    if json["version"].as_u64() != Some(2) || json["qpdf"][0]["jsonversion"].as_u64() != Some(2) {
        return Err(Code::Codec);
    }
    if json["encrypt"]["encrypted"].as_bool() != Some(false) {
        return Err(Code::Protected);
    }
    if json["acroform"]["hasacroform"].as_bool() != Some(false)
        || !json["attachments"]
            .as_object()
            .is_some_and(|o| o.is_empty())
    {
        return Err(Code::Complex);
    }
    let objects = &json["qpdf"][1];
    let trailer = objects["trailer"]["value"]
        .as_object()
        .ok_or(Code::Complex)?;
    if trailer.contains_key("/Prev") || !trailer.contains_key("/Root") {
        return Err(Code::Complex);
    }
    let mut tagged = false;
    policy(objects, &mut tagged)?;
    let pages = json["pages"].as_array().ok_or(Code::Codec)?;
    if pages.is_empty() || pages.len() > PAGE_COUNT as usize {
        return Err(Code::PageLimit);
    }
    let boxes = pages
        .iter()
        .map(|page| geometry(objects, page))
        .collect::<Result<Vec<_>>>()?;
    Ok((
        Document::Pdf {
            pages: pages.len() as u32,
            tagged,
        },
        boxes,
    ))
}

fn inspect_pages(path: &Path, verification: bool) -> Result<(Document, Vec<Geometry>)> {
    let name = path.to_str().ok_or(Code::Internal)?;
    let mut file = std::fs::File::open(path)?;
    let mut magic = [0u8; 5];
    if file.read_exact(&mut magic).is_err() || &magic != b"%PDF-" {
        return Err(Code::Unsupported);
    }
    encryption(run(&["--is-encrypted", name], 4096)?.0)?;
    checked(&["--check", name], 16_384)?;
    // Multiple revisions can hide a signature from the latest object graph.
    // Be conservative even for otherwise readable linearized files.
    let mut buf = [0u8; 65536];
    let mut hits = 0;
    let mut matched = 0;
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        for &byte in &buf[..n] {
            if byte == b"startxref"[matched] {
                matched += 1;
                if matched == 9 {
                    hits += 1;
                    if hits > 1 {
                        return Err(Code::Complex);
                    }
                    matched = 0;
                }
            } else {
                matched = usize::from(byte == b's');
            }
        }
    }
    if hits != 1 {
        return Err(Code::Complex);
    }
    let data = checked(
        &[
            "--json=2",
            "--json-key=qpdf",
            "--json-key=pages",
            "--json-key=encrypt",
            "--json-key=acroform",
            "--json-key=attachments",
            "--json-stream-data=none",
            name,
        ],
        INSPECTION_BYTES,
    )?;
    let json: Value = serde_json::from_slice(&data).map_err(|_| Code::Codec)?;
    let (doc, boxes) = parse(&json)?;
    if verification {
        let count = checked(&["--show-npages", name], 64)?;
        if std::str::from_utf8(&count)
            .ok()
            .and_then(|s| s.trim().parse::<u32>().ok())
            != Some(doc.page_count())
        {
            return Err(Code::Invalid);
        }
    }
    Ok((doc, boxes))
}

pub fn inspect() -> Result<Document> {
    Ok(inspect_pages(&input(0, Format::Pdf), false)?.0)
}

fn alias(slot: u16) -> String {
    input(slot as usize, Format::Pdf)
        .to_string_lossy()
        .into_owned()
}

fn arguments(recipe: &Recipe) -> Result<Vec<String>> {
    let mut args = Vec::new();
    match recipe {
        Recipe::Assemble(spans) if !spans.is_empty() => {
            let single = spans.iter().all(|s| s.slot == spans[0].slot);
            args.push(if single {
                alias(spans[0].slot)
            } else {
                "--empty".into()
            });
            args.push("--pages".into());
            if single {
                args.push(".".into());
                args.push(
                    spans
                        .iter()
                        .map(|s| s.range())
                        .collect::<Vec<_>>()
                        .join(","),
                );
            } else {
                for &s in spans {
                    args.push(alias(s.slot));
                    args.push(s.range());
                }
            }
            args.push("--".into());
        }
        Recipe::Compress { slot, lossy } => {
            args.extend([
                alias(*slot),
                "--object-streams=generate".into(),
                "--recompress-flate".into(),
            ]);
            if *lossy {
                args.extend(["--optimize-images".into(), "--jpeg-quality=75".into()]);
            }
        }
        _ => return Err(Code::Protocol),
    }
    args.push(candidate(Format::Pdf, true).to_string_lossy().into_owned());
    Ok(args)
}

pub fn create(recipe: &Recipe) -> Result<()> {
    let args = arguments(recipe)?;
    checked(&args.iter().map(String::as_str).collect::<Vec<_>>(), 4096)?;
    Ok(())
}

pub fn validate(recipe: &Recipe, sources: &[Document]) -> Result<()> {
    let (actual, geometry) = inspect_pages(&candidate(Format::Pdf, false), true)?;
    if actual != recipe.validate(sources)? {
        return Err(Code::Invalid);
    }
    let mut originals = BTreeMap::new();
    for i in recipe.slots() {
        let (doc, boxes) = inspect_pages(&input(i, Format::Pdf), false)?;
        if doc != sources[i] {
            return Err(Code::Invalid);
        }
        originals.insert(i, boxes);
    }
    let valid = match recipe {
        Recipe::Assemble(spans) => {
            let mut cursor = 0;
            for span in spans {
                let expected = originals
                    .get(&(span.slot as usize))
                    .and_then(|boxes| boxes.get(span.first as usize - 1..span.last as usize))
                    .ok_or(Code::Invalid)?;
                if geometry.get(cursor..cursor + expected.len()) != Some(expected) {
                    return Err(Code::Invalid);
                }
                cursor += expected.len();
            }
            cursor == geometry.len()
        }
        Recipe::Compress { slot, .. } => originals.get(&(*slot as usize)) == Some(&geometry),
        _ => false,
    };
    if valid { Ok(()) } else { Err(Code::Invalid) }
}

#[cfg(test)]
#[path = "pdf_tests.rs"]
mod tests;
