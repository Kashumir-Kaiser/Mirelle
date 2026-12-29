# Evidence behind the defaults

[Plan](../README.md) · [Windows benchmark protocol](../benchmarks.md) · [Probe source](probe.py) · [All recorded samples](results.json)

**Recommendation.** Start with qpdf’s normal Flate level and Oxipng preset 0 on one thread. Require a separate choice for any lossy encoding. Keep these settings easy to change after the Windows corpus run. The benefit of level 9 was zero to two bytes on the three test PDFs. One synthetic PNG gives too little information to justify a slower default.

## What ran in this checkout

The starting point was commit `c87c26c`, containing a [brief](../../../README.md), original art and cloud tooling. No product build, installed app, animation sheet or Windows performance trace existed.

| Command from the repository root in a provisioned shell | Observed result | What it establishes |
| --- | --- | --- |
| `bash maintenance.sh --check` | Passed with the cached full profile | The preprovisioned tools responded. A clean install remains separate. |
| `python3 scripts/cloud/file_smoke.py` | Passed. PDF 1,184 → 854 B, PNG 2,157 → 122 B, JPEG 724 → 384 B | B/A/B/C page order, 3+1 split, decoded stream equality, hidden RGB, PNG text and JPEG comment survived the small fixtures. The JPEG probe uses lossless jpegtran. WIC re-encoding still needs Windows tests. |
| `bash scripts/cloud/check.sh` | Passed full profile. Two scratch Rust tests passed, the proof and memory probes ran and both Win64 probes ran at 1280 × 720. | Tests of the toolchain. Kernel `perf task-clock` was denied, Callgrind ran. Wine logged a missing 32-bit rundll32 during prefix setup. The x64 checks and display capture completed. |
| `python3 docs/plan/research/probe.py` | Four synthetic fixtures, three modes each, one warm-up and 12 measured runs per combination. All validation checks passed. | Codec behavior on Linux. Reproduce with the instructions below. |

## Local codec comparison

Each cell shows **output bytes / median wall time in ms**. All runs of each mode returned the same length. Times include CLI launch and file I/O. Fixture generation, independent decoding and validation run outside the timer. Results include a fresh measured pass after the full toolchain check finished.

| Input | Input bytes | Structural, default | Structural, level 9 | Structural + lossy 75 |
| --- | ---: | ---: | ---: | ---: |
| Nine labeled pages | 4,986 | 2,394 / 7.54 | 2,394 / 8.49 | 2,401 / 8.21 |
| 80 pages, 50 rows per page | 85,133 | 53,350 / 22.14 | 53,348 / 31.34 | 53,362 / 37.76 |
| One page with a seeded high-entropy JPEG | 1,155,052 | 1,154,617 / 12.13 | 1,154,617 / 11.31 | 427,030 / 83.34 |

All PDF outputs passed `qpdf --check` and matched the source text sequence. PyMuPDF rendered every page at 72 dpi. The only sampled pixel differences occurred in the JPEG page in lossy mode, in all 12 measured runs. The noise input deliberately stresses recompression. Its savings cannot predict photo quality or typical results. At this resolution, identical pixels also cannot establish complete PDF fidelity.

| Input | Input bytes | Oxipng 0 | Oxipng 1 | Oxipng 2 |
| --- | ---: | ---: | ---: | ---: |
| 512 × 384 RGBA ramp with hidden RGB | 5,260 | 1,718 / 28.79 | 1,757 / 50.01 | 1,718 / 78.36 |

The PNG modes used `--nx -t 1`. Pillow decoded identical samples including zero-alpha colors, dimensions, mode and a text field. The largest preset here saved exactly as many bytes as the smallest.

### Reproduce

Run on a Linux test machine from the repository root. Use the [cloud toolchain](../../../README.md#codex-cloud-environment) for the native commands. The comparison also needs Python with the three research-only libraries in [results.json](results.json). The cloud installer does not guarantee these libraries. Keep them out of the shipping package.

```bash
source scripts/cloud/env.sh
# In an isolated research environment with the recorded Python packages
python3 docs/plan/research/probe.py > comparison.json
```

The recorded Linux x86-64 VM reported Xeon Platinum 8573C, a four-CPU quota and 16 GiB cgroup memory. Python 3.12.14, ReportLab 4.4.9, PyMuPDF 1.26.6, Pillow 13.0.0, qpdf 12.4.4, Oxipng 10.2.1 and libjpeg-turbo 2.1.5 produced the sample. Seed 4101 fixes content and randomizes order within each round. Check the report's distributions, including outliers. The `bytes` and `changed_renders` arrays contain distinct observations, the `ms` arrays retain all measured times. The process fails on a command error, changed input, changed extracted text or unexpected change in decoded samples. No user documents are read. The comparison does not model shell start, AppContainer, cold disk, Windows WIC, power or UI latency.

## Design research

| Source and observation | Decision for Mirelle | How to check it |
| --- | --- | --- |
| [PDFsam Basic](https://github.com/torakiki/pdfsam#readme) distinguishes extract, split and merge. | Put an **output count** next to each action. A user asking for pages 1 and 8–9 can see the difference between one extract and three parts. | Ask first-time users to produce both outcomes without naming a tool. Check actual output counts and pages. |
| [PowerToys Image Resizer](https://learn.microsoft.com/en-us/windows/powertoys/image-resizer) uses Explorer selections, drag and drop, batch settings and output names. | Meet people where they already select files. Keep a keyboard picker and explicit names. Preserve source formats. | Compare discoverability through drag, click and tray. Verify no source is overwritten. |
| [Squoosh’s project description](https://github.com/GoogleChromeLabs/squoosh#privacy) separates local image processing from analytics collection. | Explain both independently. Process locally and collect no analytics. Put exact savings in the bubble only. | Test offline first use and review diagnostics for values that could identify a job. |
| [qpdf 12.4.4 manual](https://github.com/qpdf/qpdf/blob/v12.4.4/manual/cli.rst) documents shared objects on repeated pages, outline limitations and possible JPEG recompression. | Preserve repeats, reject interactive inputs in v1, disclose page assembly limitations and keep lossiness explicit. | Compare ordered labels and renders, test annotations, forms and warnings independently. |
| [Oxipng 10.2.1 options](https://github.com/oxipng/oxipng/blob/v10.2.1/src/options.rs) enable several reductions by default. CLI help also flags chunks that may disappear. [WIC’s JPEG options](https://learn.microsoft.com/en-us/windows/win32/wic/jpeg-format-overview) include a quality default of 0.9. | Set every fidelity-sensitive option explicitly. Trial WIC at 0.85 with a crop and retain the exact previewed output. | Validate metadata and samples on Windows. Compare 0.75, 0.85 and 0.90 on the same images. |

These are source reviews and local experiments. No user study, competitor speed comparison or Windows qualification has been conducted. Future usability and benchmark protocols are separate from the observations above.
