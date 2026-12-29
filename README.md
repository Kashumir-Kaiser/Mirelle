# Mirelle

[![Download Mirelle 0.1.1 for Windows x64 (ZIP)](docs/reference/download-windows.svg)](https://github.com/Kashumir-Kaiser/Mirelle/releases/download/v0.1.1/Mirelle-0.1.1-win64.zip)

**Windows 11 x64 · 24H2 or later · 4.3 MB** · [Release notes and SHA-256](https://github.com/Kashumir-Kaiser/Mirelle/releases/tag/v0.1.1)

Choose **Extract All**, keep the files together and open **Mirelle.exe**. No installer or additional runtime is required.

**A desktop reader for merging, splitting and compressing PDFs and optimizing PNG and JPEG copies locally.** She reads above the taskbar. Drop files on the book or choose them from the tray. The paper above her shows what will be saved. Each operation needs a separate confirmation.

<a href="docs/reference/mirelle.png"><img src="docs/reference/mirelle.png" width="224" align="right" alt="Mirelle reads a blue book while wearing a gold-trimmed capelet"></a>

**0.1.1 engineering preview** for Windows 11 x64, version 24H2 or later. The portable build is unsigned. Use trusted synthetic copies in a test account. Keep Windows security protections enabled. The Windows Server 2025 test opened the extracted app, added two PDFs, merged seven pages and saved a lossless PNG optimization. A clean Windows 11 installation, full security review, accessibility, power and performance qualification are outstanding.

**Upgrading from 0.1.0** — Quit Mirelle from the tray and extract the entire new ZIP into an empty folder. This version fixes protected worker startup and stream checks. File processing requires Windows AppContainer. Wine cannot provide it.

[Quick start](docs/quick-start.txt) · [All 20 features](docs/features.md) · [Build](docs/engineering.md) · [Tests and release gaps](docs/verification.md) · [Measurements](docs/benchmarks.md) · [Original plan](docs/plan/README.md)

## Try the packet

1. Extract the entire `Mirelle-0.1.1-win64.zip` to a fresh local folder. Extract `Mirelle-samples.zip` somewhere separate. Leave the executables and DLLs together. Start `Mirelle.exe` as a standard user.
2. Choose **appendix.pdf**, **report.pdf** and **cover.pdf**. Review any skipped files. Choose **Merge**. Put the cover first, followed by the report and appendix. Drag rows or use **Move up** and **Move down**.
3. Check the intervals **1**, **2–7**, **8–9**. Choose **Merge 9 pages** and review the destination in the save dialog. Confirm a new name outside the application and settings folders. Use **Open folder** to find the packet.
4. Try splitting after `1,7` and extracting `8-9,1,8`. Review the repeated page. Page operations can discard document-level features. Extraction is unsafe for redaction.

## Working with files

- A mixed drop creates PDF and image groups. Finish one and return to the other. The draft holds up to 100 rows including repeats, 256 MiB per input, 1 GiB of distinct source data and 10,000 PDF pages.
- Plain local NTFS files only. Save on the volume containing your local app data. Make a local copy of online files first. Password protection, signatures, interactive features and ambiguous revisions block processing. Tagged PDFs are limited to compression.
- PDF compression starts with structural changes. The optional lossy mode can alter photos. PNG optimization checks decoded pixels, including colors under transparent pixels. JPEG compression requires permission for detail loss. Compare at fit or pan both views at actual size. Review retained metadata before sharing. Images are limited to 32 MP and 16,384 pixels per side.
- The app never intentionally replaces a destination. It saves smaller, approved compression results only. Cancel is available up to the final save. After an interruption check the destination before trying again.
- Right-click the reader or use the tray for keyboard access, hide/show, always on top, reduced motion, diagnostics and Quit. There is no account, updater, cloud processing or automatic telemetry. Session-only diagnostics can be previewed, cleared or exported. The optional preferences file contains no history.

## Check the Saved gesture

Mirelle keeps the outline fixed and updates the part of the drawing that changed. On Wine’s X11 driver, she also waits for the server to finish reading the last bitmap before reusing it. See the [renderer](crates/desktop/src/win/pet.rs) and [recorded comparison](docs/animation-investigation.md).

The [screen test](scripts/qa/saved.py) requires both observers to see drawing 11 followed by 12 on all 37 affected plays at 200%, including warm-up. A single unidentified sample fails the run. The [result-window test](scripts/qa/result_window.py) also checks that Done keeps keyboard focus. The [multicore experiment](scripts/qa/renderer_controls.py) disables each fix separately to check that the defect returns.

To review the supplied run without launching an executable, open **Inspect the Saved transition** in the offline review. For the raw readings, extract `Mirelle-animation-evidence.zip` and run `python3 audit/verify.py` in that folder. The [QA guide](docs/engineering.md) lists the dependencies and commands for new measurements.

## Build the preview

On x64 Windows use Rust 1.101.0 with the MSVC toolchain, Visual Studio C++ Build Tools, the Windows 11 SDK and Python 3.11+. From a developer shell in the repository root, run

```powershell
python scripts\pack\assemble.py
python scripts\pack\check.py
```

The first build needs Cargo registry access and the pinned qpdf archive. Outputs land in `dist`. The [build and qualification guide](docs/engineering.md) covers offline inputs, GNU cross-builds, Windows packaging, third-party notices, tests and removal. A development MSIX requires valid signing before normal deployment.

For the Linux QA lane, provision the tools below, install [the Python test dependencies](scripts/qa/requirements.txt) in an isolated environment and run `bash scripts/qa/check.sh`. The Linux broker is a test adapter. The Windows build enforces its own local-volume and worker isolation rules.


## Codex cloud environment

Use the repository root as the working directory. On the [cloud environment settings page](https://developers.openai.com/codex/cloud/environments/), select the Linux x86-64 image and enter these two commands in their respective fields. The default profile installs the entire toolchain.

| Field | Command |
| --- | --- |
| Setup script | `bash setup.sh` |
| Maintenance script | `bash maintenance.sh` |

The first run needs package downloads, root or passwordless sudo for apt, and a writable home directory. Use Ubuntu 24.04 with Universe or Debian 13. Allow about 16 GiB of free space for the full installation and build artifacts. The Rust toolchains, Cargo registry, verification packages and download cache occupied roughly 9 GiB in testing, excluding system packages. Use a multi-GiB machine. A 1 GiB runner handled Wine but ran out of memory preparing Miri.

The two entry points share an installer. It locks the tool directory, checks a fingerprint of the setup files and runs a quick health check. A healthy cache resumes without downloading packages. Changed scripts, a missing tool or an incomplete install trigger provisioning. Tool downloads and temporary test projects stay outside the repository. These environment checks run without an application manifest.

### Using the tools

Setup and task shells have separate environments. In a new task, use `source scripts/cloud/env.sh` or prefix a single command with `bash scripts/cloud/env.sh`. The scripts leave shell startup files unchanged.

```bash
# Check the cache without installing anything.
bash maintenance.sh --check

# Exercise the installed tools using disposable fixtures.
bash scripts/cloud/check.sh

# Run just the Win64 compiler, display and recording checks.
bash scripts/cloud/wine.sh --smoke

# Run a single tool with the pinned environment.
bash scripts/cloud/env.sh cargo kani --version
```

Use `bash maintenance.sh --repair` to rerun provisioning. If system packages have already been supplied, set `MIRELLE_SKIP_APT=1`. Set `MIRELLE_HOME` to an absolute path to move the tool directory from `~/.local/share/mirelle-cloud`. Existing Cargo and rustup homes are honored. Keep the same settings for setup, maintenance and subsequent tasks.

### Installed toolchain

| Area | What the environment provides |
| --- | --- |
| Rust and Windows | Rust 1.101.0, rustfmt, Clippy, LLVM tools, the `x86_64-pc-windows-gnu` target, MinGW-w64, Wine64, Xvfb, Xauth, xdotool, FFmpeg and ImageMagick. |
| Profiling | Hyperfine, Valgrind Memcheck and Callgrind, Heaptrack, perf, strace, Clang, ASan, UBSan, clang-tidy, LLD, LLVM, binutils, CMake and Ninja. |
| Code and dependency checks | cargo-bloat, cargo-machete, cargo-deny, cargo-nextest, cargo-llvm-cov, ShellCheck and shfmt. The offline test runs the dependency bans check. Vulnerability checks also need an advisory database. |
| Rust testing | Proptest and libFuzzer dependencies cached for scratch fixtures, cargo-fuzz and [Miri](https://github.com/rust-lang/miri) on nightly-2026-11-25. Specify `--target x86_64-unknown-linux-gnu` when running the prebuilt fuzzer. |
| Bounded verification | [Kani 0.69.0](https://model-checking.github.io/kani/install-guide.html) with its matching compiler and bundled CBMC 6.11.0, plus Z3. |
| Additional proofs | Verus with Rust 1.100.1, Lean 4.36.0 and Lake, F* 2026.03.24, hax 0.5.1, Charon, Aeneas and Frama-C WP. The F* version matches the imports in Aeneas’ bundled primitives. |
| File fixtures | qpdf 12.4.4, Oxipng 10.2.1 and libjpeg-turbo command-line tools. |

If space is limited, set `MIRELLE_PROFILE=core` in the environment settings. This omits the additional proofs row while retaining Wine, Kani, CBMC, Z3 and the other tools. The default is `full`. Download hashes are in [assets.txt](scripts/cloud/assets.txt), [install.sh](scripts/cloud/install.sh) and [proofs.sh](scripts/cloud/proofs.sh). When apt lacks Frama-C, the installer extracts [matching Debian packages](scripts/cloud/frama-debs.txt) into an isolated prefix.

### What the checks cover

- [File tests](scripts/cloud/file_smoke.py) verify page order with a repeated input, split results, decoded PDF content, transparent PNG samples and JPEG pixels.
- [Proof tests](scripts/cloud/proof_smoke.sh) check small contracts and a minimum function. They run a Lean proof, confirm Rust-to-Lean extraction and prove commutativity on the extracted F* function. Building the entire generated Lean project requires separate Lake dependencies.
- [Tool tests](scripts/cloud/check.sh) use a temporary Cargo project for linting, generated tests, coverage, dependency analysis, Miri, fuzzing and cross-compilation. They also run native memory and CPU probes. Where ptrace is blocked, the fuzz test disables LeakSanitizer for that invocation and retains AddressSanitizer and Valgrind. Kernel restrictions on perf are reported separately.
- [Wine tests](scripts/cloud/wine.sh) compile disposable C and Rust programs, verify 64-bit execution, inspect the virtual display and capture a frame with FFmpeg. Run a trusted executable with `bash scripts/cloud/wine.sh ./program.exe`. Each invocation gets an isolated, temporary Wine prefix. Use `bash scripts/cloud/check.sh --no-wine` only when a host blocks X11 or Wine sockets. It still checks Windows cross-compilation.

Wine exercises the GNU Windows target. Final MSVC builds, Explorer drag and drop, native accessibility, DPI transitions, idle RAM and power measurements still require real Windows. The application build generates its poses from the included illustration and Rust drawing code.
