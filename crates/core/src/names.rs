use crate::{Action, Code, Format, Result};
use std::path::Path;

fn misleading(c: char) -> bool {
    matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'|'\u{200e}'|'\u{200f}'|'\u{061c}')
}

pub fn display(s: &str) -> String {
    let mut text = String::with_capacity(s.len());
    for ch in s.chars() {
        if misleading(ch) || ch.is_control() {
            text.push_str(&format!("[U+{:04X}]", ch as u32));
        } else {
            text.push(ch);
        }
    }
    text
}

pub fn validate(leaf: &str, expected: Option<Format>) -> Result<()> {
    if leaf.is_empty()
        || leaf.encode_utf16().count() > 255
        || leaf.ends_with(['.', ' '])
        || leaf
            .chars()
            .any(|c| c.is_control() || misleading(c) || "<>:\"/\\|?*".contains(c))
    {
        return Err(Code::BadName);
    }
    let device = leaf
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end()
        .to_ascii_uppercase();
    if matches!(
        device.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$" | "CLOCK$"
    ) || ["LPT", "COM"].iter().any(|prefix| {
        device
            .strip_prefix(prefix)
            .is_some_and(|n| n.chars().count() == 1 && "0123456789¹²³".contains(n))
    }) {
        return Err(Code::BadName);
    }
    if let Some(fmt) = expected {
        let (stem, ext) = leaf.rsplit_once('.').ok_or(Code::BadName)?;
        if stem.trim_matches([' ', '.']).is_empty() || Format::from_extension(ext) != Ok(fmt) {
            return Err(Code::BadName);
        }
    }
    Ok(())
}

fn suffix(stem: &str, ending: &str) -> String {
    let limit = 255usize.saturating_sub(ending.encode_utf16().count());
    let mut base = String::new();
    let mut n = 0;
    for ch in stem.chars() {
        n += ch.len_utf16();
        if n > limit {
            break;
        }
        base.push(ch);
    }
    base.push_str(ending);
    base
}

pub fn numbered(leaf: &str, directory: bool, n: u32) -> String {
    if !directory && let Some((stem, ext)) = leaf.rsplit_once('.') {
        return suffix(stem, &format!(" ({n}).{ext}"));
    }
    suffix(leaf, &format!(" ({n})"))
}

pub fn suggested(action: &Action, first: &Path, fmt: Format, many: bool) -> String {
    let stem = first
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or_default();
    let stem = if validate(stem, None).is_ok() {
        stem
    } else {
        "Mirelle"
    };
    match action {
        Action::Merge => "packet.pdf".into(),
        Action::Extract(_) => suffix(stem, "-extract.pdf"),
        Action::Split(_) => suffix(stem, "-parts"),
        Action::Compress { .. } | Action::Images { .. } if many => "Mirelle copies".into(),
        Action::Compress { .. } => suffix(stem, "-compressed.pdf"),
        Action::Images { .. } if fmt == Format::Png => suffix(stem, "-optimized.png"),
        Action::Images { .. } => suffix(stem, "-compressed.jpg"),
    }
}

pub fn child_names(
    action: &Action,
    rows: &[(&Path, Format)],
    outputs: usize,
) -> Result<Vec<String>> {
    if !(1..=crate::OUTPUTS).contains(&outputs) {
        return Err(Code::Choice);
    }
    let mut names = Vec::with_capacity(outputs);
    let mut occupied = std::collections::BTreeSet::new();
    for i in 0..outputs {
        if matches!(action, Action::Split(_)) {
            names.push(format!("part-{:03}.pdf", i + 1));
        } else {
            let (path, fmt) = *rows.get(i).ok_or(Code::Choice)?;
            let base = suggested(action, path, fmt, false);
            let mut name = base.clone();
            let mut n = 2;
            while !occupied.insert(name.to_uppercase()) {
                name = numbered(&base, false, n);
                n += 1;
            }
            validate(&name, Some(fmt))?;
            names.push(name);
        }
    }
    Ok(names)
}
