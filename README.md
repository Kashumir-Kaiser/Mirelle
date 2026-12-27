# Mirelle

**A lightweight desktop pet that merges, splits and compresses PDFs and optimizes images locally.**

Mirelle sits above the taskbar in the lower-left corner of your screen, reading a book. Drop a few PDFs onto her and she looks up. A small speech bubble appears above her with the files in a numbered list. Put them in order, choose a destination, and save a new PDF. She opens the folder if you ask, then goes back to reading.

> **Design stage · Windows 11 first.** This repository starts with a product and engineering plan. There is no executable yet. The PDF experiments below exercise qpdf directly. The memory and latency figures are design targets.

[Cloud setup](#codex-cloud-environment) · [Interactions](#interactions) · [Character](#character) · [Stack](#stack) · [Idle behavior](#idle-behavior) · [File processing](#file-processing) · [Verification](#verification) · [Performance tests](#performance-tests)

## Codex cloud environment

Use the repository root as the working directory. On the [cloud environment settings page](https://developers.openai.com/codex/cloud/environments/), select the Linux x86-64 image and enter these two commands in their respective fields. The default profile installs the entire toolchain.

| Field | Command |
| --- | --- |
| Setup script | `bash setup.sh` |
| Maintenance script | `bash maintenance.sh` |

The first run needs package downloads, root or passwordless sudo for apt, and a writable home directory. Use Ubuntu 24.04 with Universe or Debian 13. Allow about 16 GiB of free space for the full installation and build artifacts. The Rust toolchains, Cargo registry, verification packages and download cache occupied roughly 9 GiB in testing, excluding system packages. Use a multi-GiB machine. A 1 GiB runner handled Wine but ran out of memory preparing Miri.

The two entry points share an installer. It locks the tool directory, checks a fingerprint of the setup files and runs a quick health check. A healthy cache resumes without downloading packages. Changed scripts, a missing tool or an incomplete install trigger provisioning. Tool downloads and temporary test projects stay outside the repository. No application manifest is needed.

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

Wine exercises the GNU Windows target. Final MSVC builds, Explorer drag and drop, native accessibility, DPI transitions, idle RAM and power measurements still require real Windows. Aseprite remains an authoring tool for the artist’s workstation.

## Interactions

### Three files, one packet

Suppose Explorer delivers `appendix.pdf`, `report.pdf`, then `cover.pdf`. Mirelle asks **“Which goes first?”** The order stays editable until the user confirms it. Moving the cover up twice and the appendix down once gives this preview.

| Order | File | Pages in the result |
| ---: | --- | ---: |
| 1 | `cover.pdf` | 1 |
| 2 | `report.pdf` | 2–7 |
| 3 | `appendix.pdf` | 8–9 |

**Merge 9 pages** opens a save dialog with `packet.pdf` suggested. **Cancel** dismisses the draft. After a successful save, the bubble reads **“9 pages saved”** and offers **Open folder** or **Done**. Opening a document always takes a separate user action.

Drag rows or use labeled **Move up** and **Move down** buttons. Show a parent folder when two names match. Give each occurrence its own ID so an intentional repeat survives a reorder. Confirm repeated files and allow removal. Never infer the final sequence from alphabetical sorting, filenames or Explorer selection order.

### What appears in the bubble

| Dropped items | First choices | Next decision |
| --- | --- | --- |
| Two or more PDFs | **Merge in order** or **Compress separately** | Reorder, add or remove rows, then review page counts or batch settings. |
| One PDF | **Compress**, **Split**, **Extract pages** | Choose a compression mode, add cut points, or select pages for one new PDF. |
| One PNG | **Optimize** | Compare the file sizes after lossless encoding. |
| One JPEG | **Compress** | Pick a quality setting and inspect a zoomable before/after crop. |
| Several supported images | **Optimize copies** | Apply the PNG and JPEG settings separately, then review savings per file. |
| Mixed PDFs and images | **PDFs** or **Images** with counts | Work on one group and keep the other visible in the draft. |
| Folder, virtual item or unknown format | Explain what was skipped | Identify skipped names when available and ask before processing anything else. |

For **Split**, show boundaries after pages, such as 1 and 7 of 9. The preview lists three new documents containing 1, 2–7 and 8–9. For **Extract**, `1,8-9` produces one three-page document. Reject zero, backward ranges, overflow and out-of-range pages inline. Flag overlapping selections before accepting an intentional duplicate.

Keep the bubble compact with a scrollable list, a fixed action row and a short status line. A click opens **Choose files**. The tray offers the same picker, plus **Hide / Show**, **Always on top**, **Reduced motion** and **Quit**. A second drop while editing asks whether to append or replace. While a job runs, decline new drops. **Cancel job** discards unfinished output and returns to the draft. Hiding Mirelle pauses animation while a confirmed job continues.

## Character

Use the [original Mirelle illustration](docs/reference/mirelle.png) as the primary reference for her appearance, seated pose, clothing and color palette.

<a href="docs/reference/mirelle.png"><img src="docs/reference/mirelle.png" width="320" alt="Mirelle sits on two books in a gold-trimmed blue capelet, looking up from an open folio with a red bookmark."></a>

The character design draws inspiration from [Edwina Edwards from *Lord of the Mysteries*](https://lordofmysteries.wiki.gg/wiki/Edwina_Edwards). Borrow her composed expression, pale blue eyes and neatly tied chestnut hair. Mirelle is a maritime archivist. Give her a gold-trimmed ink-blue capelet, an ivory collar, a folded-paper hairpin and a red bookmark. The bookmark doubles as a pointer when she looks up at the list.

Design for a small silhouette. Seat her on two closed books with an open folio in her lap. Keep the face and hands readable against both pale and dark windows. Use an ink outline and a narrow light rim. The bubble should look like a slip of paper tucked into the book, with system text, high-contrast colors and a short tail aimed toward her.

| Event | Pose and timing | Interaction rule |
| --- | --- | --- |
| At rest | One still reading pose | No periodic blink, roaming or unsolicited messages. |
| Drag enters | Eyes lift, one short movement | Keep the outline fixed so the target stays under the pointer. |
| Drop accepted | Turn one page, then hold | Show the menu immediately. The animation never delays input. |
| Working | Hold the pen over the page | Update real progress in text, with a file count when page progress is unknown. |
| Saved | Close the folio once | Offer the result, then return to the reading pose. |
| Error | Pause and look toward the message | Give the filename, cause and recovery action. Preserve the draft. |

Author small tagged clips in [Aseprite](https://www.aseprite.org/docs/cli/). Export one PNG sheet per clip plus JSON durations and a shared anchor at the base of the books. Convert the tags to a compact frame table at build time. Keep the idle bitmap separate so it loads without the other sheets. Respect [Windows animation preferences](https://learn.microsoft.com/en-us/windows/win32/winauto/client-area-animation) and switch directly between still poses in reduced motion mode.

## Stack

**Use Rust with native Win32 for the resident pet.** The main performance decision is what stays alive between drops. A single window thread can retain one small bitmap and wait for input. Give document parsers, preview buffers and compression threads the lifetime of one job.

| Component | Choice | Responsibility |
| --- | --- | --- |
| Resident shell | Stable Rust, MSVC target, [Microsoft’s `windows` crate](https://github.com/microsoft/windows-rs) | Win32 windows, OLE drag and drop, tray, accessibility and job status. Enable only the API features used. |
| Planner | Portable safe Rust, standard library | Typed input IDs, page ranges, ordering, naming policy, cancellation and output checks. No handles or codecs. |
| File broker | Background task in the shell | Manage stable input snapshots, enforce limits, start workers and publish approved results. |
| Worker | Short-lived Rust process | Inspect dropped files, generate small previews, run the confirmed plan and validate staged outputs. Exit after each task. |
| PDFs | Pinned, patched [qpdf](https://qpdf.readthedocs.io/en/stable/cli.html) executable | Page assembly, range extraction, stream compression and structural checks. |
| Images | [Oxipng](https://github.com/oxipng/oxipng) in the worker and native [Windows Imaging Component](https://learn.microsoft.com/en-us/windows/win32/wic/-wic-about-windows-imaging-codec) codecs | Lossless PNG optimization, adjustable JPEG export and scaled previews. |
| Development | [Rustup, Cargo, MSVC Build Tools and Windows SDK](https://learn.microsoft.com/en-us/windows/dev-environment/rust/setup) | Build x64 first. Keep art tools, profilers and proof tools off the end user's machine. |

### Language tradeoffs

| Candidate | Where it fits | Why choose or defer it |
| --- | --- | --- |
| **Rust** | Shell, planner and broker | [Ownership](https://doc.rust-lang.org/book/ch04-01-what-is-ownership.html) gives buffers and handle wrappers explicit lifetimes without a tracing collector. Keep unsafe Win32 calls in small reviewed adapters. |
| **C++** | Native shell or existing codecs | Excellent Win32 access. A credible peer for memory use with [RAII](https://isocpp.github.io/CppCoreGuidelines/CppCoreGuidelines). Rust gives the planner stronger default checks on aliasing and lifetimes. |
| **C** | Minimal foreign-function interface | Useful where a library exposes a stable C ABI. Handwritten cleanup across cancellation, COM and errors adds work to the shell. |
| **C#** | Fast native UI prototype | Strong Windows tooling. [Native AOT](https://learn.microsoft.com/en-us/dotnet/core/deploying/native-aot/) requires trimming and lacks built-in COM, so prototype the drop target with [generated interop](https://learn.microsoft.com/en-us/dotnet/standard/native-interop/comwrappers-source-generation) before choosing it. |
| **Go** | Standalone batch utilities | Simple concurrency. The [collector’s CPU and heap tradeoff](https://go.dev/doc/gc-guide) and native UI bindings add tuning work for this small resident component. |
| **Blood** | Experimental prototype | Its [Windows x64 port](https://github.com/anomalyco/blood) is experimental. Reconsider after demonstrating OLE, packaging, debugging and idle behavior on Windows. |
| **Assembly** | A measured compute bottleneck | There is no pixel loop at rest. Try the codec’s existing SIMD paths first. Require a portable reference, CPU feature detection and a repeatable end-to-end gain before adding custom instructions. |

A webview or game engine would bring a second UI or rendering system to a two-window application. Start native. Revisit that decision if the interaction model grows. Any language comparison should use the same artwork, drop handling, release settings and workload.

## Idle behavior

### Keep the pet visible without a render loop

1. Create one tightly cropped [layered popup](https://learn.microsoft.com/en-us/windows/win32/winmsg/window-features) with `WS_EX_LAYERED`, `WS_EX_TOOLWINDOW` and `WS_EX_NOACTIVATE`. Use [SetWindowPos](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-setwindowpos) with `SWP_NOACTIVATE` and the selected mode, `HWND_TOPMOST` by default or `HWND_NOTOPMOST` when disabled. Leave foreground focus alone. Topmost covers ordinary windows. Respect secure desktops and exclusive fullscreen applications.
2. Declare [PerMonitorV2](https://learn.microsoft.com/en-us/windows/desktop/sbscs/application-manifests) in the manifest. Use the primary monitor’s [work area](https://learn.microsoft.com/en-us/windows/win32/api/winuser/ns-winuser-monitorinfo). With dimensions and inset converted to physical pixels, set `x = left + inset` and `y = bottom − sprite_height − inset`. Start with an inset of 12 device-independent pixels. Recompute on display changes, work-area changes, [DPI changes](https://learn.microsoft.com/en-us/windows/win32/hidpi/wm-dpichanged) and resume. Clamp the bubble independently, moving it to the right if space above is insufficient.
3. Present a premultiplied BGRA bitmap through [UpdateLayeredWindow](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-updatelayeredwindow). Keep fully transparent pixels click-through. Avoid `WS_EX_TRANSPARENT` on the interactive pet because it would pass through the whole target. Reuse the drawing surface and update only when the pose or scale changes.
4. Block in [GetMessage](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-getmessage). An interaction arms a [coalescable timer](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-setcoalescabletimer) for a brief 8–12 fps clip. Select frames by elapsed time, skip late frames and kill the timer at the end. Disarm the timer when hidden or locked and ignore stale timer messages. No idle polling, high-resolution clock request, background file scan or permanent worker pool.

**Bitmap budget.** One 192 × 192 frame at 4 bytes per pixel occupies 144 KiB. Eight decoded frames occupy 1.125 MiB. At 200% scale the same eight frames occupy 4.5 MiB. Keep only the idle pose and the active clip at the current scale. Release the clip on completion. These figures exclude the drawing surface, window manager, code, stacks and allocator overhead.

### Accept drops without taking focus

Initialize OLE on the UI thread with `OleInitialize`, [register the target](https://learn.microsoft.com/en-us/windows/win32/api/ole2/nf-ole2-registerdragdrop) and keep pumping messages. In [DragEnter](https://learn.microsoft.com/en-us/windows/win32/api/oleidl/nf-oleidl-idroptarget-dragenter), check the offered formats and effects. Offer **Copy** only when allowed. Return `DROPEFFECT_NONE` for move-only or virtual-only sources. Offer the file picker for local copies. Avoid file I/O on hover.

On drop, copy a bounded list of Unicode paths from [CF_HDROP](https://learn.microsoft.com/en-us/windows/win32/shell/clipboard) using `DragQueryFileW`. [Release the storage medium](https://learn.microsoft.com/en-us/windows/win32/api/ole2/nf-ole2-releasestgmedium), post an inspection request and return. Revoke the registration before destroying the window and uninitialize OLE on the same thread.

Use a separate **focusable** popup for the bubble. Native list controls, buttons and a labeled edit field provide a keyboard path through every operation. Support Tab, Enter and Escape, announce changes via [UI Automation](https://learn.microsoft.com/en-us/windows/win32/winauto/entry-uiauto-win32), and restore prior focus when appropriate. Keep the picker reachable from the tray even when the pet is hidden. Recreate the icon on [TaskbarCreated](https://learn.microsoft.com/windows/win32/shell/taskbar) after Explorer restarts.

## File processing

All operations run locally. The design needs no account, cloud conversion, folder indexing or persistent history. Store preferences separately from job data. Avoid writing filenames, thumbnails or document contents to logs.

### PDFs

Use the [qpdf command reference](https://qpdf.readthedocs.io/en/stable/cli.html) to build argument arrays. The following examples use controlled names inside a private staging directory. Pass arguments directly to the bundled executable. Never interpolate a dropped name into a shell command or treat user text as qpdf options. In particular, qpdf interprets an argument starting with `@` as a response file.

```sh
# Assemble the confirmed list, preserving page order inside each file.
qpdf --empty --pages cover.pdf 1-z report.pdf 1-z appendix.pdf 1-z -- packet.pdf

# Extract two groups into separate files.
qpdf packet.pdf --pages . 2-7 -- body.pdf
qpdf packet.pdf --pages . 1,8-9 -- extras.pdf

# Compact PDF structure and Flate streams without intentionally lowering image quality.
qpdf packet.pdf --object-streams=generate --recompress-flate --compression-level=9 compact.pdf

# Optional lossy mode for an image-heavy document. Quality 65 is a test setting.
qpdf scan.pdf --optimize-images --jpeg-quality=65 scan-small.pdf

# Inspect structure and page count. Repeat for each staged result.
qpdf --check packet.pdf
qpdf --show-npages packet.pdf
```

- **Merge pages.** Starting from `--empty` avoids silently choosing the first file as the source of document metadata. Explain that bookmarks, forms, attachments, tags and document-level settings may be lost or no longer correspond to the pages. Page extraction is unsuitable for secure redaction.
- **Split or extract.** Convert each preview row to one validated range list. Use one `--pages` call per output. The faster `--split-pages` discards document-level information. Even `--pages` has limitations for interactive documents.
- **Compress.** Offer structural compression first. Benchmark level 9 against the default before adopting it. An explicit **Smaller, lossy** option can recompress embedded JPEGs with qpdf 12.1 or newer. It does not downsample large scans. Always show actual savings and skip a larger or equal result by default.
- **Stop on uncertainty.** Initially decline encrypted or digitally signed PDFs and flag forms or complex documents during inspection. Treat processing or check status 2 as an error and 3 as a warning requiring review. Check page counts separately. A clean syntax check cannot establish visual fidelity or correct order.

### What the PDF experiments established

A local test used [QPDFJob](https://qpdf.readthedocs.io/en/stable/qpdf-job.html) through `qpdfjob_run_from_argv` in libqpdf **12.2.0**. ReportLab produced three PDFs with a distinct label on each page. PyMuPDF checked the extracted text and compared page renderings at half scale. These are small fixture results on Linux.

| Experiment | Observed result |
| --- | --- |
| All six orders of the 1-, 6- and 2-page files | Each output matched the expected sequence of labels and rendered pages. |
| Every two-way cut of the nine-page packet | All eight cuts produced the expected labels on each side. Extracting `1,8-9` also returned the expected three pages. |
| Two paths named `same.pdf`, with the first added again | The two distinct inputs and the deliberate repeat all appeared in order. |
| Structural compression of the text packet | 4,414 → 2,117 bytes with identical sampled renders. |
| Image optimization at quality 82 on that text packet | 4,414 → 4,549 bytes. The size guard would decline the result. |
| One-page PDF containing a sample JPEG, quality 65 | 62,905 → 56,533 bytes. The rendered pixels changed, confirming the need for an explicit lossy choice. |

### Images

**PNG.** Use [Oxipng options](https://docs.rs/oxipng/latest/oxipng/struct.Options.html) with metadata stripping disabled and `optimize_alpha = false` to preserve hidden RGB in transparent pixels. Start with a modest search level and bounded parallelism. Compare decoded samples including alpha in lossless fixtures.

**JPEG.** Use the native [WIC JPEG encoder](https://learn.microsoft.com/en-us/windows/win32/wic/jpeg-format-overview) with an explicit `ImageQuality` value from 0 to 1. Mark re-encoding as lossy. Build previews from the staged file, then save that exact file to avoid a second encode. If lossless JPEG optimization is added later, evaluate [jpegtran](https://github.com/libjpeg-turbo/libjpeg-turbo/blob/main/doc/usage.txt) with entropy optimization and marker copying.

Select the intended built-in codecs explicitly. Check orientation, color profile and dimensions after encoding. Warn that retained metadata may include location information. Decline unsupported color modes, animation and multipage inputs to prevent silent data loss. Process a batch one image at a time and retain only a bounded preview of the selected row.

### Keep the originals safe

```mermaid
flowchart TD
    A["Drop or choose files"] --> B["Inspect read-only inputs"]
    B --> C["Review order, options and destination"]
    C --> D["Confirm a fixed plan"]
    D --> E["Write private temporary files"]
    E --> F{"Valid results for the current job?"}
    F -->|Yes| G["Publish under a new name"]
    F -->|No| H["Discard temporary files"]
    E -->|Cancel or crash| H
    G -->|Name taken| I["Choose a free name"]
    I --> F
    H --> C
    G -->|Success| J["Offer Open folder"]
```

1. **Inspect a stable input.** The broker accepts regular local files and [opens them read-only](https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-createfilew) with only `FILE_SHARE_READ` while taking a snapshot. Report a sharing conflict if the file is busy. Inspect the snapshot in the worker and verify its type. Reuse it for repeated rows. Recheck the source’s [file identity](https://learn.microsoft.com/en-us/windows/win32/api/winbase/ns-winbase-file_id_info), length and last-write time before running the plan. If anything changed, refresh the preview and ask again.
2. **Bound resource use.** Check input count, bytes, pages, output count, preview size, elapsed time and free space. Use checked arithmetic before allocating. A 12,000 × 8,000 RGBA image alone needs about 366 MiB at four bytes per pixel. Downscale previews during decode or decline them when the budget cannot be met.
3. **Constrain the worker.** Use a [Windows Job Object](https://learn.microsoft.com/en-us/windows/win32/procthread/job-objects) to limit memory, control descendants and terminate a stuck process tree. Put parsers in an [AppContainer](https://learn.microsoft.com/en-us/windows/win32/secauthz/appcontainer-isolation) with no network capabilities and read-only access to input snapshots. Grant write access only to a separate output directory. Test the actual packaged codecs there. A Job Object alone does not restrict filesystem access.
4. **Give the shell sole authority to save.** Use bounded messages carrying a job ID, progress and expected output IDs. Ignore stale replies. After all worker processes exit, revoke their access, check the output manifest and reject unexpected paths, links and missing files. Restore normal destination permissions before publishing. Serialize cancellation and final save. An accepted cancellation before publication discards staging. After a successful save, report the saved file.
5. **Publish without replacing.** Stage on the destination volume. Use [MoveFileExW](https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-movefileexw) without replacement or cross-volume copy flags. If a name is taken, offer a suffix such as `packet (2).pdf`. Publish a complete split or approved batch as one newly named directory. Exclude skipped files in the review. If one requested output fails, return to review and let the user retry or remove that row before saving the group. On restart, clean up only verified, abandoned Mirelle staging directories.

## Verification

### Remove work and check that the result stays the same

For a 10,000-page merge, store just the source ID and the first and last page of each selected span. For three whole documents that means three spans. Keep an obvious page-by-page implementation in tests. Require that expanding the optimized plan produces **exactly the same ordered sequence of (source ID, page number) pairs**, including repeats. Page count alone would miss swapped files.

This reduces planner storage from proportional to page count to proportional to the number of spans. The PDF engine still has to process the pages. Measure both costs separately.

| Tool | Proposed check | Scope |
| --- | --- | --- |
| [Proptest](https://github.com/proptest-rs/proptest) and [cargo-fuzz](https://rust-fuzz.github.io/book/cargo-fuzz.html) | Compare the two implementations on generated plans. Exercise range parsing, Unicode names, invalid metadata and truncated worker messages. | Fast regression tests and saved counterexamples. |
| [Kani](https://github.com/model-checking/kani) | Check a move of any row to any valid position for up to six rows. Check pixel arithmetic against a wider integer reference. Explore cancel, retry and late completion for two job IDs. | First formal check in Linux CI. State each bound and require [unwinding assertions](https://model-checking.github.io/kani/tutorial-loop-unwinding.html) to pass. |
| [Verus](https://github.com/verus-lang/verus) | Prove that appending a valid span extends the sequence by exactly its specified pages and preserves the previous prefix. Prove that only the current, confirmed, validated job can reach the save action. | Preferred next step for general properties of the supported Rust core. Model OS operations as explicit assumptions. |
| [Lean 4](https://lean-lang.org/) or [F*](https://fstar-lang.org/) | Use [hax](https://github.com/pereq-dev/hax) on a small production module. Use `cargo hax into lean` via Charon and [Aeneas](https://github.com/AeneasVerif/aeneas). For F*, invoke Charon and the Aeneas F* backend directly as in the proof tests. Prove equivalence to the same sequence specification. | Alternative if the selected module extracts cleanly. Pin compatible tools on Linux or WSL. Keep one general proof route per property. |
| [Frama-C WP](https://www.frama-c.com/fc-plugins/wp.html) or [CBMC](https://www.cprover.org/cbmc/) | Check pointer ranges, strides and buffer lengths if a custom C shim is introduced. | Conditional. A proof of a wrapper says nothing about a separate codec process. |

No planner proof establishes that a PDF renders correctly, a COM object releases its handles or the UI consumes little RAM. Use fixture comparisons, Windows integration tests and traces for those claims.

### Find redundant code and dependencies

- Run [Clippy](https://doc.rust-lang.org/clippy/) on all targets. Review unnecessary copies, repeated branches and allocations in event handlers.
- Use [`cargo tree -d` and `cargo tree -e features`](https://doc.rust-lang.org/cargo/commands/cargo-tree.html) to trace duplicate versions and unwanted features. Review [cargo-machete](https://github.com/bnjbvr/cargo-machete) findings before removing dependencies.
- Inspect the release executable with [cargo-bloat](https://github.com/RazrFalcon/cargo-bloat). Compare [ThinLTO and size-oriented profiles](https://doc.rust-lang.org/cargo/reference/profiles.html) against normal release builds. Measure installed bytes, startup, working set and job time independently.
- Keep PDF and image dependencies out of the resident shell. Lock versions, review advisories and licenses with [cargo-deny](https://github.com/EmbarkStudios/cargo-deny), and track the bundled [qpdf executable and its notices](https://qpdf.readthedocs.io/en/stable/license.html) separately.

## Performance tests

These are **initial targets to test on a real Windows 11 x64 laptop**. Establish an empty native-window baseline first. Record CPU, RAM, Windows build, display scaling, power mode, tool versions and the exact release build with each run.

| Workload | Proposed acceptance check |
| --- | --- |
| Visible and untouched after 60 seconds of warm-up | Over ten minutes at 100% scaling, aim for ≤ 16 MiB median private working set, ≤ 32 MiB private commit and under 0.1% of one logical CPU on average. |
| Idle, hidden or screen locked with no pending job | Zero app-scheduled animation ticks or frame submissions in an undisturbed interval. No active file workers. |
| Drop three local PDFs, 100 repetitions | 95th percentile under 100 ms from receipt of the drop to a visible, responsive bubble. Measure time until page counts arrive separately. |
| Open and dismiss the bubble 1,000 times | No sustained rise in GDI objects, user handles or private commit after warm-up. |
| Run 100 alternating PDF and image jobs | Record peak memory for the entire process tree. After closing the last result, aim to return within 2 MiB of warm shell commit in 30 seconds. No orphan workers or unclaimed outputs. |
| Cancel, exhaust disk space or kill a worker mid-split | Input bytes unchanged, no partial output directory published, next job succeeds. |

Use [Windows Performance Recorder](https://learn.microsoft.com/en-us/windows-hardware/test/wpt/introduction-to-wpr) and [Windows Performance Analyzer](https://learn.microsoft.com/en-us/windows-hardware/test/wpt/windows-performance-analyzer) for CPU, wakeups and allocation traces. Report [private resident memory and private commit](https://learn.microsoft.com/en-us/windows/win32/api/psapi/ns-psapi-process_memory_counters_ex2) separately. Run each optimization alone and then together. Keep changes that improve the intended metric beyond run-to-run noise while preserving output and responsiveness.

### First implementation milestones

1. **Prove the idle design.** Render a single pose and test transparent edges, Explorer drops, the keyboard picker, taskbar relocation, monitor disconnect and 100–200% scaling. Capture the baseline before adding clips.
2. **Finish one full workflow.** Merge the three example documents through the bubble. Test reordered rows, same-name inputs, Unicode paths, cancellation, destination collisions and a crashed worker.
3. **Add the other operations.** Exercise split, extraction, PDF compression and image batches against labeled pages, signed files, malformed data, alpha, rotation, color profiles and oversized dimensions.
4. **Test the companion as a desktop app.** Add reaction clips. Check focus, reduced motion, high contrast, Narrator and [Accessibility Insights](https://learn.microsoft.com/en-us/windows/win32/winauto/accessibility-testingtools). Repeat the idle trace on battery and compare it with the still-pose baseline.
