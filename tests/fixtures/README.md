# Synthetic fixtures

Use only these generated files for the reproducible demonstrations, release kit and diagnostic canaries. All content in `reference` is original synthetic test data, dedicated to the public domain under CC0-1.0. The character artwork is separate. Use the checked-in nine files and their [manifest](reference/manifest.json) as the immutable reference for comparisons.

| Input | What to check |
| --- | --- |
| cover.pdf, report.pdf, appendix.pdf | One, six and two distinguishable pages in that order. Each carries a unique label and artwork. |
| packet.pdf | Independent nine-page reference for cuts after 1 and 7 and extraction 1,8–9. Verify decoded pages and rendering, independent of file IDs and serialization. |
| ramp.png | 127 × 79 interlaced RGBA with transparent pixels, hidden RGB, text and an embedded sRGB profile. |
| rgb.png | 127 × 79 RGB, ordinary scanline order. |
| arrow.jpg | 255 × 151, orientation 6 and sRGB. Display portrait. |
| progressive.jpg, tiny.jpg | Progressive and very small low-quality cases. A larger candidate must never be published. |

## Reproduce

From the repository root, use new scratch destinations for the generated specimens.

```bash
python3 tests/fixtures/generate.py target/reference-repeat
diff -r tests/fixtures/reference target/reference-repeat
python3 tests/fixtures/generate.py target/adversarial --extended
python3 tests/fixtures/performance.py target/bench-input --full
```

Reference inputs were generated using Python 3.12.14, Pillow 13.0.0 with Little CMS 2.19, zlib 1.3.2 and libjpeg-turbo cjpeg 2.1.5. The generator normalizes the profile creation date. Different libraries can encode equivalent samples differently. The extended set adds all EXIF orientations, disallowed chunks, an interactive document, a tagged document and a mislabeled file. Additional fault and boundary cases are generated directly in Rust tests.

The full benchmark corpus includes 50 files with hashes in `corpus.json`, including five PNG textures at each of 2 and 12 MP, a 32 MP PNG, a rotated 12 MP photo, 20 smaller photo cases, text, scan, line and mixed PDFs and a 10,000-page merge. Generate this once per comparison and use the same hashes for all contestants. qpdf can generate fresh trailer IDs. Archive the corpus manifest with the result. No corpus goes into the application package.

[split oracle](splits.py) · [independent workload checks](../../scripts/qa/verify_workloads.py) · [clean-install result checks](../../scripts/qa/verify_install.py) · [measurement guide](../../docs/benchmarks.md)
