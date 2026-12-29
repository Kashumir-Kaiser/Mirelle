#![allow(dead_code)]
use mirelle_broker::{Broker, Row};
use std::{
    fmt::Write,
    fs,
    path::{Path, PathBuf},
};

// Cargo embeds its host path in cross-compiled integration tests. The
// disposable Wine runner maps the Linux root to Z:. Keep native paths intact.
pub fn worker_path() -> PathBuf {
    let path = env!("CARGO_BIN_EXE_mirelle-worker");
    #[cfg(windows)]
    if path.starts_with('/') {
        let mapped = PathBuf::from(format!("Z:{path}"));
        assert!(mapped.is_file(), "Missing Cargo worker in the Wine mapping");
        return mapped;
    }
    PathBuf::from(path)
}

pub struct Lab {
    root: tempfile::TempDir,
    pub broker: Broker,
}
impl Lab {
    pub fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let worker = worker_path();
        let broker = Broker::open(&root.path().join("cache"), &worker, &[]).unwrap();
        Self { broker, root }
    }
    pub fn path(&self, name: &str) -> PathBuf {
        self.root.path().join(name)
    }
    pub fn pdf(&self, name: &str, pages: &[u32]) -> PathBuf {
        let path = self.path(name);
        write_pdf(&path, pages, "");
        path
    }
    pub fn inspect(&self, paths: &[PathBuf]) -> Vec<Row> {
        let intake = self
            .broker
            .inspect(&self.broker.job(1, false), &[], paths, |_| {})
            .unwrap();
        assert!(intake.skipped.is_empty(), "{:?}", intake.skipped);
        intake.accepted
    }
}

/// Produce a legal traditional-xref PDF with unique visible labels and page boxes.
pub fn write_pdf(path: &Path, pages: &[u32], catalog: &str) {
    let kids = (0..pages.len())
        .map(|i| format!("{} 0 R", 4 + 2 * i))
        .collect::<Vec<_>>()
        .join(" ");
    let mut objects = vec![
        format!("<< /Type /Catalog /Pages 2 0 R {catalog} >>"),
        format!("<< /Type /Pages /Count {} /Kids [{kids}] >>", pages.len()),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".into(),
    ];
    for (i, p) in pages.iter().enumerate() {
        objects.push(format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {} 400] /Resources << /Font << /F1 3 0 R >> >> /Contents {} 0 R >>",300+p,5+i*2));
        let stream = format!("BT /F1 16 Tf 50 200 Td (Page {p}) Tj ET\n0 0 {p} 20 re f\n");
        objects.push(format!(
            "<< /Length {} >>\nstream\n{stream}endstream",
            stream.len()
        ));
    }
    let mut pdf = "%PDF-1.4\n".to_string();
    let mut xref = format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1);
    for (i, obj) in objects.iter().enumerate() {
        writeln!(xref, "{:010} 00000 n ", pdf.len()).unwrap();
        writeln!(pdf, "{} 0 obj\n{obj}\nendobj", i + 1).unwrap();
    }
    let start = pdf.len();
    write!(
        pdf,
        "{xref}trailer\n<< /Root 1 0 R /Size {} >>\nstartxref\n{start}\n%%EOF\n",
        objects.len() + 1
    )
    .unwrap();
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, pdf).unwrap();
}

pub fn order(path: &Path, expected: &[u32]) {
    let proc = std::process::Command::new("qpdf")
        .args(["--json=2", "--json-key=pages", "--json-key=qpdf"])
        .arg(path)
        .output()
        .unwrap();
    assert!(proc.status.success());
    let json: serde_json::Value = serde_json::from_slice(&proc.stdout).unwrap();
    let actual: Vec<u32> = json["pages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| {
            let key = format!("obj:{}", v["object"].as_str().unwrap());
            json["qpdf"][1][key]["value"]["/MediaBox"][2]
                .as_u64()
                .unwrap() as u32
                - 300
        })
        .collect();
    assert_eq!(actual, expected);
    // Additional independent QA oracle. The core tests do not require Python.
    if std::env::var_os("MIRELLE_RENDER").is_some() {
        let code = r#"
import sys, pymupdf as pm
with pm.open(sys.argv[1]) as doc:
    assert [p.get_text().strip() for p in doc]==['Page '+v for v in sys.argv[2:]]
    for p,v in zip(doc,sys.argv[2:]):
        pix=p.get_pixmap(dpi=144,alpha=False)
        assert pix.width==(300+int(v))*2
        assert pix.pixel(1,pix.height-5)==(0,0,0)
        assert pix.pixel(int(v)*2+2,pix.height-5)==(255,255,255)
"#;
        assert!(
            std::process::Command::new(
                std::env::var_os("MIRELLE_PYTHON").unwrap_or_else(|| "python3".into())
            )
            .args(["-c", code])
            .arg(path)
            .args(expected.iter().map(u32::to_string))
            .status()
            .unwrap()
            .success()
        );
    }
}

pub fn staged(p: &Path) -> Option<PathBuf> {
    for item in fs::read_dir(p).ok()? {
        let entry = item.ok()?;
        if entry.file_name() == "payload" {
            return Some(entry.path());
        }
        if entry.file_type().ok()?.is_dir()
            && let Some(path) = staged(&entry.path())
        {
            return Some(path);
        }
    }
    None
}
