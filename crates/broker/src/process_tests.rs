use super::*;
#[test]
fn i11_exact_inventory() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path();
    let extras = [wire::candidate(Format::Pdf, true)];
    fs::write(path.join("response.bin"), "receipt").unwrap();
    assert!(inventory(path, &extras).is_err());
    fs::write(path.join("candidate.pdf"), "pdf").unwrap();
    assert!(inventory(path, &extras).is_ok());
    fs::write(path.join("extra"), "x").unwrap();
    assert!(inventory(path, &extras).is_err());
}
