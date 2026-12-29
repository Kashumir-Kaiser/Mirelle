# Mirelle 0.1.1 engineering guide

[Project](../README.md) · [Features](features.md) · [Tests](verification.md) · [Measurements](benchmarks.md) · [Release plan](plan/installation.md) · [Processing contract](plan/processing.md)

This preview contains the five Rust crates, generated motion assets, portable packaging and a Windows deployment test kit builder. The delivery target is a signed x64 MSIX for serviced editions of Windows 11 starting with build 26100. The executable in the cross-built ZIP uses the GNU target. Keep it in a disposable test account with synthetic documents. Native Windows isolation, accessibility, installation and hardware qualification are release gates.

## How a document moves through the app

| Boundary | Owner and contract |
| --- | --- |
| Shell | [Win32 apartment](../crates/desktop/src/win/mod.rs), [reader](../crates/desktop/src/win/pet.rs), [tray](../crates/desktop/src/win/tray.rs), [OLE drop and picker](../crates/desktop/src/win/dialogs.rs). The window thread owns COM, GDI and control handles. It queues bounded selections. No file decoding on hover. |
| Decisions | [Draft](../crates/desktop/src/draft.rs), [paper](../crates/desktop/src/win/paper/mod.rs) and [screens](../crates/desktop/src/win/app/screens.rs) track selected occurrences, groups, comparison settings, actions and recovery. An edit invalidates dependent approval. Busy and locked states reject intake, including queued drops. |
| Policy | [Core](../crates/core/src/lib.rs) models checked dimensions, integer byte comparisons, Windows names, page spans, repeat consent, job tickets, animation deadlines and bounded logs. [Production guards](../crates/core/src/guards.rs) are also verification targets. |
| Intake | [Broker](../crates/broker/src/intake.rs) identifies sources, checks location and budgets, copies and hashes snapshots in a private session, and asks a short-lived worker for metadata. Aliases keep original names out of parser arguments. |
| Commands | [Wire](../crates/wire/src/lib.rs) limits framed payloads and binds the expected result to the request. [Invocation](../crates/broker/src/process.rs) copies verified inputs into a separate directory, launches, checks the response and exact output inventory and returns only checked artifacts. |
| Transformation | [Worker](../crates/worker/src/main.rs) invokes [qpdf](../crates/worker/src/pdf.rs) with controlled arguments, [Oxipng](../crates/worker/src/image/lossless.rs) or explicit [WIC codecs](../crates/worker/src/image/wic.rs). Parser output never names a user destination. Separate verification precedes publication. |
| Review and save | [Review](../crates/broker/src/review.rs), [file guards](../crates/broker/src/files.rs) and the [job state](../crates/broker/src/job.rs) recheck identities, hashes and the approved plan. A single new file or a directory containing all parts is renamed without replacement. The last cancel boundary precedes the rename. Recheck the destination after a crash. |

### Limits and ownership

- The active sheet creates one immutable submission. Its labels, row IDs, sizes and page counts must still agree with their private snapshots. The broker independently rebuilds its plan. A mismatch cancels the request. After a save the success screen retains the folder identity without a file lock. Open folder verifies the entire path and pins the original directory during the Explorer handoff. A moved, substituted or redirected folder leaves the saved result intact.
- Image review allows keyboard browsing during a decode. Only one preview request is active. The row and viewport must still match before pixels or an error appear. Multiple row changes coalesce into a single decode of the latest selection. The Save button stays unavailable during a request.
- 100 occurrences, 256 MiB per input, 1 GiB distinct input bytes, 10,000 pages and 100 outputs maximum. The range field accepts up to 4,096 bytes of ASCII syntax and 1,000 spans. A single cut never names the final page. Extraction maintains requested order. A repeat needs approval.
- 32 MP, each side ≤16,384 px. Keep one synchronized preview pair. Crops request bounded regions with an extra JPEG sampling margin before applying orientation. PNG checks include hidden samples and supported chunks. WIC receives an explicit quality value. Some compatibility layers silently ignore it. A quantization-table probe selects a Rust encoder in the same worker if this happens. The native test lane requires WIC to honor the requested quality.
- For JPEG files of at least 1 MP, the [version 2 preview protocol](../crates/wire/src/detail.rs) can return a center region with a fit of up to 512 pixels on its longer side. Its edge is three times that side, clamped to 384–704 pixels and clipped to the image. On a single JPEG the [validator](../crates/worker/src/image/mod.rs) independently reopens both files, checks metadata and fully decodes both before returning this first comparison. A partial crop cannot satisfy validation. An exact request can reuse those pixels once. The [broker](../crates/broker/src/review/preview.rs) rechecks the files even on a hit and discards mismatched pixels. Retain at most one unscaled region, with the displayed and retained pixels together limited to 8 MiB.
- For a 4–16 MP JPEG up to 8,192 pixels per side with both inputs at most 16 MiB each, the fit worker can also keep decoded rows in its private temporary folder. These use six bytes per pixel across both images (72 MB at 12 MP, up to 96 MB), in addition to the two staged inputs and the fit response. The [broker](../crates/broker/src/review/preview/rows.rs) checks free space for the indexed response and an extra 128 MiB above the normal reserve. Otherwise it uses regional decoding. It hashes 32-row blocks after the worker exits. Each jump outside the retained tile rechecks both files and verifies the needed blocks before sending only the requested columns from those blocks to a fresh worker. Changing the selected row, a failed preview, approval or closing the review releases the scratch folder. Temporary files are unencrypted. Deletion is not secure erasure.
- A job uses a capped active-time budget, per-invocation timeout and a 256 MiB free-space reserve. The Windows broker requires local NTFS and a destination on the same volume as staging. It rejects reparse and protected locations. A change in source, directory, approval or candidate can invalidate a save. A collision returns to the user. Publication does not promise durability through a storage-device or power failure.
- The [Windows launcher](../crates/broker/src/windows/isolation.rs) creates a temporary AppContainer profile with empty capabilities and a Job Object with a 768 MiB commit cap, two active processes and kill-on-close. It creates the process suspended and checks the token and job before resuming it. [ACL setup](../crates/broker/src/windows/permissions.rs) scopes worker access to that invocation. The portable build copies its runtime into the job tree so installation folders need no grants. The broker passes the Windows profile paths needed for process creation and redirects qpdf through anonymous pipes. It waits for job accounting to settle and removes the profile after use. A forced broker exit can leave a profile behind. Failed isolation stops work. Wine lacks the required sandbox.
- When the OS explicitly rejects stream enumeration as unsupported, the same open handle must report persistent ACLs and no named-stream support. A failed capability query or possible named streams still blocks processing. Prove effective access on Windows with the separate test probe before release.
- The [Linux adapter](../crates/broker/src/unix.rs) uses process groups, resource limits and exclusive rename for tests. It has no Windows access-token semantics. The Wine codec test invokes the worker directly on trusted fixtures. Neither lane qualifies Windows security.

### Interface and motion

- The reader is a layered window. A separate native pane uses the Windows message font, system scaling, a scrollable body, focusable controls, keyboard commands, contrast-aware colors and accessibility metadata. Numbered row labels show output intervals. The selected detail and accessible text retain distinguishing names. Use the tray when a drag or a direct click is impractical.
- The [range control](../crates/desktop/src/win/paper/ranges.rs) is a native multiline edit. A [mapping](../crates/desktop/src/range_field.rs) keeps soft wraps out of the page grammar, checks the original length and maps invalid tokens back to visible positions. The only clipboard read occurs on an explicit paste into the range field. One paste can be undone in a single operation. The laboratory clipboard check uses isolated synthetic text.
- [Source art](reference/mirelle.png), [drawing code](../crates/desktop/art/gestures.rs) and [clip definitions](../crates/core/src/clips.rs) produce 19 authored pose frames at 384 × 384. There is no runtime art download. The build fits the illustrated reader to the shared anchor and draws eye, page, pen, hand, ribbon and cover changes locally. The .ico, package assets and premultiplied window data are produced from the same build.
- The build deduplicates identical 32-pixel strips into the [art table](../crates/desktop/src/atlas.rs). The reader keeps one top-down BGRA bitmap. Until placement or scale changes, it draws and submits only the rectangle that differs from the last successful drawing. The rectangle includes the source neighbors needed for bilinear scaling. A decoder, submission or transfer failure invalidates the retained image. The next draw starts with the full surface.
- Use `python3 scripts/qa/art.py target/mirelle-art --timings target/render-comparison` to check every original drawing and all 52,345 ordered pairs across 145 sizes (96 to 240 DPI). Use `--scales` alone for a single pixel check of the complete range. The three timed sessions compare the strip table with the original raster sheets in `summary.json` and retained drawing with full drawing in `regions.json`. Both paths include computing the changed rectangle in the latter comparison.
- A01 reads indefinitely. A02 looks up for 200 ms on eligible drag entry. A03 turns a page for 600 ms after intake. A04 works as a still. A05 closes and reopens the folio over 800 ms after a successful save. A06 holds attention for an actionable error. The [player](../crates/core/src/motion.rs) advances relative to elapsed time and skips missed frames. Hidden, locked, reduced-motion and settled states require no frame loop. No soundtrack or sound effects.
- `MIRELLE_ART_DIR` selects an optional build-time export directory. Use `python3 scripts/qa/art.py target/mirelle-art --preview target/poses.mp4` after packaging to produce the silent review reel. The app uses the individual poses. The reel adds holds for inspection.

### Settings and diagnostic data

The [settings adapter](../crates/desktop/src/win/storage.rs) stores a three-byte version and two choices in `LocalState/settings.v1`. Packaged builds obtain LocalState and LocalCache from Windows. Portable builds place these under `%LOCALAPPDATA%\Mirelle`. The broker works in `LocalCache/Jobs`. Private snapshots and candidates contain document data. Cleanup on the next launch handles verified abandoned session trees. There is no secure-erasure guarantee. Keep approved outputs outside the program and settings trees.

The [typed diagnostic log](../crates/core/src/diagnostics.rs) groups up to 32 recent codes by default. Optional detail is limited to 256 rows and 64 KiB with coarse durations. Turning detail off purges detail. Preview and export use a frozen JSON Lines report. The app has no telemetry transport. Windows events, crash dumps, search indexes, backups and any support report exported by the user have independent retention policies. Protect lab traces and delete them using the lab's retention policy.


## Build and inspect

Use the checked-in Cargo lockfile and Rust 1.101.0. Python 3.12 is the tested build host. The assembly script uses the standard library. The additional packages in [requirements.txt](../scripts/qa/requirements.txt) are for measurement, independent verification and schema validation.

```bash
# Debian 13 x86-64 with the repository cloud tools
source scripts/cloud/env.sh
python3 -m venv target/qa-python
source target/qa-python/bin/activate
python3 -m pip install -r scripts/qa/requirements.txt
cargo fetch --locked
bash scripts/qa/check.sh --cross
python3 scripts/pack/assemble.py --target x86_64-pc-windows-gnu
python3 scripts/pack/check.py --objdump x86_64-w64-mingw32-objdump
python3 scripts/pack/bom.py
```

```powershell
# x64 MSVC developer PowerShell with the Windows SDK on PATH
python -m pip install -r scripts\qa\requirements.txt
cargo fetch --locked
python scripts\pack\assemble.py --target x86_64-pc-windows-msvc
python scripts\pack\check.py
python scripts\pack\bom.py
.\scripts\qa\windows.ps1 -Extended -MeasureUi
```

For a disconnected rebuild, stage the complete Cargo cache and the official [qpdf 12.4.4 MSVC x64 ZIP](https://github.com/qpdf/qpdf/releases/download/v12.4.4/qpdf-12.4.4-msvc64.zip). Its SHA-256 is `1923ff288877af3ed67dcf3cfa2ef17eebb7e7b230f6775beeb2aa85dbd6cdad`. Use `assemble.py --offline --qpdf PATH` or place it under `target/downloads` with the original filename. Seed the separate CycloneDX schema cache before `bom.py --offline`. A first-time setup, an offline package build and a disconnected end-user install are distinct tests.

| Output under dist | Use |
| --- | --- |
| Mirelle-0.1.1-win64.zip | Complete unsigned portable test tree. Keep its files together. Use a fresh folder without other DLLs or executables. |
| Mirelle-samples.zip | Separate nine-input CC0 kit with SHA-256 manifest. |
| layout | MSIX input directory with manifest, logos, executable files and notices. Treat the entire directory as a build output. |
| pack-…/Mirelle.msix | Created on Windows by the packaging script. Requires trusted signing, signature verification and a timestamp to become an install candidate. |

The [assembly tool](../scripts/pack/assemble.py) validates the vendor download, enumerates runtime Cargo components, generates third-party notices, a CycloneDX 1.5 inventory, build metadata and checksums, and emits the ZIP and layout. [Package checks](../scripts/pack/check.py) inspect archive contents, hashes and PE architecture. Use the optional GNU objdump check for imports. For an MSIX pass `--msix FILE` and add `--signed` when applicable. Archive structure and block hashes do not establish signature trust.

For a clean rebuild, extract the sources to a new root and use a fresh Cargo home and output directory. Run `cargo fetch --locked` for the full lockfile before going offline. Filtering that initial fetch to the Windows target missed a host-side dependency in the cross-build. Use the same compiler, linker, system headers, Cargo registry origin, qpdf input and Python/zlib versions. Assembly maps the source, Cargo home and target directory to stable prefixes, uses deterministic linker flags and writes ZIP entries in sorted order with fixed dates. Apply these settings through the assembler. A previous Cargo build reused via `--skip-build` may have used different settings.

The runtime contains the qpdf executable and library plus its app-local MSVC runtime DLLs. Check redistribution rights for the MSVC runtime, the vendored codec dependencies, the original art and other licensing terms before external distribution. Review the notices and SBOM against the actual candidate. QA-only tools such as PyMuPDF are separate from the desktop payload.

## Windows packaging and clean guests

The preview label is **0.1.1**. The MSIX deployment version is **1.0.2.0**, set separately in [workspace metadata](../Cargo.toml). Microsoft requires a [nonzero package major version](https://learn.microsoft.com/en-us/uwp/schemas/appxpackage/uapmanifestschema/element-f-identity). The [application declaration](https://learn.microsoft.com/en-us/uwp/schemas/appxpackage/uapmanifestschema/element-f-application) uses the packaged classic runtime at medium integrity, with one Start entry. Only the reader receives full-trust activation. For rehearsals of a higher release use `-PackageVersion` and four decimal components. Retain the name, architecture, publisher and signing identity. Keep the deployment version strictly increasing, including fixes that restore earlier behavior.

Use a release workstation with a trusted code-signing certificate in the current user's certificate store. Supply the Windows SDK MakeAppx and SignTool programs. Running [windows.ps1](../scripts/pack/windows.ps1) without signing options produces an unsigned development artifact. Never install trust roots or relax Windows policy for a build.

```powershell
.\scripts\pack\windows.ps1 -Offline -QpdfArchive $archive -CertificateThumbprint $thumbprint -TimestampUrl $rfc3161
```

The timestamp step needs the configured service. The offline option affects build inputs. Only after signing and verification does the script prepare the separate kit with candidate metadata, fixtures and the [installation](../scripts/qa/install.ps1) and [UI Automation](../scripts/qa/packet.ps1) checks. Verify the kit transport and obtain its package digest through an independent authenticated channel.

On a disposable offline Windows 11 x64 guest use a normal non-admin account, the original trusted kit and an empty QA work folder. Check the installed-app list, startup state and existing user settings beforehand. These commands change registration only when the explicit Install mode runs.

```powershell
$qa = @{ ExpectedPackageSha256 = $independentHash }
.\install.ps1 @qa -Mode Preflight
.\install.ps1 @qa -Mode Install
.\install.ps1 @qa -Mode Check
.\install.ps1 @qa -Mode Fresh
.\install.ps1 @qa -Mode Packet
# Quit Mirelle from its tray or reader menu
.\install.ps1 @qa -Mode Results
# After uninstalling via Settings and signing back in
.\install.ps1 @qa -Mode Removed
```

Keep the interactive desktop clear while driving the packet. On a separate QA host check the returned outputs with `python scripts/qa/verify_install.py PATH_TO_OUTPUTS`. Also exercise Explorer drop, collision, cancellation, restart, multi-user, update, failure and uninstall cases in the [installation matrix](plan/installation.md). Use separate restored guests for each destructive scenario. Preserve outputs outside app storage.

### Measuring installed startup

`Fresh` must be the very first launch of the installed application on the clean image. Keep each image's individual result. `Launch` is for ordinary repeated testing on an already used image. Both check the second activation and leave the original reader ready for the packet. A normal `Launch` is never counted as a clean launch. Verify the desktop focus, visible drawing and notification icon manually as well.

On the image reserved for B01, run the following sequence **before uninstalling**. Keep the app closed at the start of each trial. Use a fresh PowerShell process after every restart, restoring `$qa` with the independently verified digest.

1. Run `.\install.ps1 @qa -Mode Warm` once. It measures 50 restarts after one untimed launch, alternating a reader invocation with a tray notification.
2. Restart Windows from the Start menu, sign in and run `.\install.ps1 @qa -Mode Reboot` once. Repeat for ten separate boots. The script never restarts the machine. Keep the network and cache conditions for the installation trial and record them alongside the result.
3. Transfer the whole `startup` directory to the QA host. Run `python scripts/qa/startup.py PATH_TO_STARTUP --sha256 PACKAGE_DIGEST`. The checker rejects a missing or repeated boot, a mismatched package, an unfinished attempt, invalid milestone order and a missed threshold. It reports fresh times, each reboot, the reboot median and separate warm route distributions.

The [observer](../scripts/qa/activation.cs) measures from calling Explorer to a visible responsive window, a registered tray icon with an area and a responsive picker. It checks the process's package identity and image path before any input. The timer includes the external observer and polling costs. Messages go only to the verified process. These measurements still require a human check of focus, real notification-area input and physical presentation. Each attempt writes a marker before activation. Retain failures and repeat on a restored guest. Avoid editing a trial directory to make it pass.

Remove a portable test build by quitting and deleting only its dedicated extracted directory. Inspect the separate `%LOCALAPPDATA%\Mirelle` directory before removing private test state. For a registered package use Windows Settings. Quit before updating. Use the same identity, valid signing and increasing package versions. Rebuild a known-good revision at a higher version for rollback rehearsal.

### Checking installed diagnostics

On the disposable Windows guest, after the packet trial and before removal, quit the reader. Run `.\install.ps1 @qa -Mode Support` in the same kit. This opens two new sessions under the verified package identity. It requires no existing app process and a new `support` subdirectory in the QA work folder. The new files stay separate from the packet inventory. The [lab client](../scripts/qa/activation.cs) opens the reader menu and requests a normal exit only on that verified process. All other actions use UI Automation on that process's own windows.

The [installed test](../scripts/qa/support.ps1) checks the initial log, enables detail, and chooses the deliberately truncated PDF from Preflight. It expects one error and an intake and inspection event in order. It cancels one export, saves another and compares its exact UTF-8 bytes to the visible preview after converting Windows line endings to LF. Keeping the log must preserve it. Opting out must remove the detailed events. Opting in again must leave them absent. Clearing must retain the saved file and leave the session preference alone. Launching again must start with an empty error list and detail disabled.

The test keeps `review.jsonl` and writes `verified.json` only after both sessions and the input inventory pass. The latter records the package and reviewed export digests. Check keyboard and Narrator separately. The [schema tests](../scripts/qa/test_support.ps1) can run independently with PowerShell. They exercise the exact format, invalid data and changed file bytes without installing or launching anything.

## Development checks

An ordinary run of the Windows desktop tests uses [the selection script](../scripts/qa/selection.py) to leave out measurements without a configured destination. Use `python3 scripts/qa/selection.py --base` to print the test exclusions for that run. The interactive and performance drivers select the measurements for which they have created an output location. A direct request for a measurement without its input fails. The two image comparison drivers require `MIRELLE_SAMPLING_PAIRS` and `MIRELLE_PAIRED_ROOT` respectively. For product benchmarks use [measure.py](../scripts/qa/measure.py). It prepares `MIRELLE_MEASURE_ROOT`, a nonempty request file and the matching corpus. The driver checks them before creating any results.

The interactive desktop suite exercises the [completion window](../crates/desktop/src/win/app/tests/animation.rs) with current, stale, duplicate, cancelled and failed results. Run `cargo test --locked -p mirelle-desktop --lib -- --ignored ux16_b06_ --test-threads=1` from the non-elevated Windows desktop to isolate these two cases. The tests send synthetic completion messages, process real timer events and press the actual **Done** button. They do not create a document.

The [multicore renderer check](../scripts/qa/renderer_controls.py) turns off one fix at a time on fresh Wine displays. It requires at least two available logical processors. Run it separately from the isolated timing test. The shared control must reproduce black regions with both readers. The copied control must reproduce mixed drawings in the X11 observations. Three repeats on each display must then identify every read with zero RGB tolerance. Recomputing from disk requires no desktop.

```bash
python3 scripts/qa/renderer_controls.py target/renderer-controls --wine
python3 scripts/qa/renderer_controls.py target/renderer-controls --audit
```

In `Mirelle-renderer-controls.csv`, two observer rows belong to the same trial. Screen verdicts include both readers. `Control` means a deliberately disabled fix. A failed trial only qualifies as a control when every raw reading, damaged point map, process exit and diagnostic agrees. Losing a recording or encountering an unrelated crash stops verification.

The full [screen audit](../scripts/qa/presentation.py) and [numeric checks](../scripts/qa/budgets.py) independently require every affected Saved transition at 200%. On Windows the GDI recording supplies the readings. The [two-reader audit](../scripts/qa/x11_motion.py) uses both recordings. Repeated observations of one drawing do not count as additional changes. A skipped drawing, an unidentified observation or a missed transition fails the check, including play zero.

For a Windows cross-build, `--cross` includes a [Saved regression](animation-investigation.md#reproduce-on-an-isolated-linux-test-desktop) with 7,000 rapid updates across two display paths. With `--cross --extended` the same renderer must also pass timed playback at all five scales. At 200%, both readers must see the two drawings in every one of the 37 affected plays. Four additional tests plant black pixels, a mixture of drawings or a single one-level error in a color channel on the same 37 plays. Both readers must catch each fault. Each also has to read the final hold after playback ends. Allow about an hour of playback plus setup, analysis and a repeat audit from disk. Use an otherwise quiet machine. The path printed as `B06 display evidence` contains every sample and the individual verdicts. Extended checks also create sibling folders `result-shared` and `result-copied`. The [result-window test](../scripts/qa/result_window.py) checks all 101 job completions at 200%, the keyboard focus on Done and both independent screen observers. The completion messages are synthetic. The application window, controls and timers are real.

[check.sh](../scripts/qa/check.sh) runs format, Clippy, Python evidence tests and Rust workspace tests with PDF rendering enabled. `--cross` adds Windows compilation, the art audit and isolated Wine tests for the shell and image worker. `--extended` adds the quality sweep, exhaustive nine-page splits and cancellation tests, 10,000 generated cases per property and fuzz seed replay. Run the real Windows broker tests via [the native runner](../scripts/qa/windows.ps1) in an interactive non-elevated x64 MSVC developer shell. Its isolated build tree and evidence live under `target/qa-…`. The runner stops at a failing gate.

```bash
bash scripts/qa/check.sh --coverage --extended --cross
python3 scripts/qa/cases.py --csv > target/acceptance.csv
cargo nextest run --locked --workspace
cargo machete --with-metadata
cargo deny check advisories bans sources
cargo llvm-cov --locked -p mirelle-core -p mirelle-wire --summary-only
cargo kani -p mirelle-core
verus --crate-type=lib crates/core/src/guards.rs
bash scripts/qa/miri.sh
bash scripts/qa/fuzz.sh extended
```

The last command runs four independent application parsers for 900 seconds each with seed 41 and individual logs. Save new inputs and failures for regression. Bounded proofs, fuzzing and coverage complement the independent file and native tests. Each has its own domain and assumptions. See the [verification record](verification.md) for what actually ran.

[dev_install.sh](../scripts/qa/dev_install.sh) creates a new private home for core or full tool trials on preprovisioned Linux. It accepts an optional verified archive cache, detects a missing optimizer, checks reuse with Cargo offline and repairs the new environment. Set `MIRELLE_INTERRUPT_TRIAL=1` to interrupt the first setup and verify a retry. It preserves rootless system Valgrind and Wine launchers if they reside in the previous tools directory. New user homes on a preprovisioned host complement fresh-VM installation tests.


### Native resource and permission checks

Use an interactive x64 Windows 11 24H2 or newer **standard** developer account. Set display scale to 100% for B02, turn off idle sleep on AC for this lab run, keep Explorer running and leave the input devices alone. Prepare the full synthetic library on a QA host with `python tests/fixtures/performance.py FOLDER --full`, libjpeg-turbo's `cjpeg` and the pinned qpdf. Copy the complete generated library to local NTFS and check its inventory. Set `$corpus` and `$archive` to absolute paths.

```powershell
.\scripts\qa\windows.ps1 -Extended -MeasureIdle -MeasureUi -MeasureSettled -PerformanceCorpus $corpus -Soak -QpdfArchive $archive -Offline
```

Run independent stages separately when diagnosing a failure. The flags control additional work.

| Option | What to expect |
| --- | --- |
| Always | Inspect the host, build in a new directory, check the locked workspace, verify the qpdf runtime, run isolation probes and the [NTFS publication tests](../crates/broker/src/windows/permissions/publication.rs), exercise the real Windows worker, inspect controls, audit the generated art and check the lab event schema. |
| `-Extended` | 10,000 generated cases per property, codec quality sweep, cancellation tests and every way of splitting the nine-page packet. |
| `-MeasureIdle` | [Three launches](../scripts/qa/idle_suite.py), each with a 60 s warm-up and 601 samples over 600 s. Check PID, owning window, executable identity, 96 DPI and loaded library categories. A summary is recomputed from the raw counters after normal Quit. |
| `-MeasureSettled` | Twelve in-process intervals of 60 + 600 s. Toggle visibility, an injected session-lock signal, DPI and detail logging in a separate test executable. Repeat with real display and session changes on the device. |
| `-MeasureUi` | Warm launches with real dialogs, simulated tray events, copy-only COM packet drops, timed motion submissions, range editing, reorder and resource stress. Real Explorer input and compositor timing remain separate. |
| `-MeasurePresentation` | Use an unobstructed, disposable SDR desktop with color filters off. Observe normal playback at 100%, 125%, 150%, 175% and 200%. Stress the two Saved drawings separately at 200%. Store numeric observations and compiled references. Either an unknown or a missing recording fails the run. |
| `-PerformanceCorpus` | Paired region decoding, packet jobs, larger workloads, recovery and image trials. Add `-Soak` for 48 ten-minute slots followed by 100 alternating jobs and a recovery check in the same broker. Preserve any failure log and partial trace. |

The dedicated [boundary probe](../crates/broker/examples/isolation_probe.rs) is excluded from the package. A test listener on an OS-assigned IPv4 loopback port must work from the ordinary process. Restricted parent and child must fail to connect, read a separate job or modify input. The test also checks job membership, token properties, failed setup, unwind and removal of grants. The NTFS test attempts a collision, compares file IDs before and after a move and compares access entries against files and folders created normally under each destination. A concurrent reader checks the first inventory of a published 100-part folder. Repeat under the signed package identity. Check DACL protection and the effect of later parent permission changes separately. The root is deliberately protected during transfer from private staging.

For an independent B02 run, use `python scripts/qa/idle_suite.py PATH_TO_MIRELLE_EXE NEW_FOLDER`. For already running processes use `python scripts/qa/counters.py PID NEW_FOLDER --mode hidden --scale 200`. Set and confirm the stated mode and display scale on the desktop first. The sampler does not drive those changes. `python scripts/qa/summarize.py NEW_FOLDER` validates one interval. Short runs and host compatibility measurements receive no B02 verdict.

### Numeric lab trace

The optional [ETW provider](../crates/desktop/src/win/trace.rs) is compiled only with `--features lab-trace`. Use a dedicated build directory, copy the matching worker and verified qpdf runtime alongside the instrumented shell, and use synthetic documents only. The distribution check rejects an executable linked to `EventWriteString`. Keep raw ETL and XML on the test machine because system providers and tools can add identifying details.

Start the trace **before** launching the lab shell. Use an approved lab account authorized to record events. Keep the application non-elevated. Use a unique session and output directory. The following example assumes an interactive recording console and a separate normal-user desktop session for the application.

```powershell
$session = 'MirelleLab-' + [guid]::NewGuid().ToString('N')
$etl = Join-Path $lab "$session.etl"
$xml = Join-Path $lab "$session.xml"
logman start $session -ets -p '{e98524cb-68e2-4cc2-a35c-856a9ced37f1}' 0xffffffffffffffff 5 -o $etl
# Launch the lab shell once. Exercise the scenario and Quit before stopping.
logman stop $session -ets
tracerpt $etl -of XML -o $xml
python scripts\qa\lab_trace.py $xml
```

For B04, use one session per 100 real packet drops without other intake and append `--drops 100`. The [auditor](../scripts/qa/lab_trace.py) checks provider, process, sequence, timestamps, payload, completion and counts. It reports separate latencies to the first paper and the counts. Use `--expect FILE` for a UTF-8 JSON object of required markers such as `{"launch":1,"drop":100,"stop":1}`. Compare tracker times with independent traces. ETW can show when the application submitted work. Confirm actual presentation, hardware wakeups and power separately.


### Installed endurance test

Use a separate standard-user guest with the trusted kit. Run Preflight, Install, Check and Launch as above. Dismiss the picker without selecting anything. Confirm the single reader is visible and no draft is open. Keep the guest interactive, on AC, unsuspended and free of other file-processing software. Allow at least eight hours and reserve space for the full output tree.

```powershell
.\install.ps1 @qa -Mode Soak
```

The [installed test](../scripts/qa/resident.ps1) reuses the [packet dialog routines](../scripts/qa/packet.ps1). Every ten minutes it starts a merge, a two-image optimization, a three-part split or a PDF compression that it discards at the comparison. Each operation uses a new folder. It checks the same process, time, output count, absence of an idle worker, modules and settled resource readings through all 48 slots. Leave the reader running at the end for a fresh B02 and B08 observation. Repeat the later cleanup checks separately. The cancellation scenario stops at a deterministic point after validation. B14 tests active worker cancellation.

Transfer only the synthetic `endurance` folder to the separate QA host. Retain empty subdirectories. Use `python scripts/qa/verify_install.py --soak PATH_TO_ENDURANCE`. It checks the whole schedule, final hold and all 72 saved files, including decoded images, metadata, page order and renders. All 12 cancelled folders must be empty. For a short harness rehearsal use `-IntervalSeconds 30` or a longer shortened interval. Any interval below 600 s is explicitly classified as a rehearsal. Use `resident.ps1 -PlanOnly` to inspect the sequence without launching Mirelle.

### Network observations

For a Linux engineering check with strace and permission to trace child processes, run `python3 scripts/qa/network.py target/network.json`. Use a fresh output name. It runs the diagnostics, journey and recovery binaries twice under an external syscall observer. The second pass injects `ENETDOWN` on socket creation within the test tree. A separate positive control must open an unconnected socket in the first pass and see the expected refusal in the second. Only verified Unix-domain socket pairs and corresponding local reads are classified as process communication. Keep the separate Windows network, deployment and crash tests in [D08](plan/diagnostics.md).

### Offline guide verification

Use `--renderer-controls target/renderer-controls` with `--exact-screen` to compare the two multicore experiments. The guide verifies the renderer, observer and drawing pair against the five-scale results before embedding the table and its CSV. Select **Shared memory** or **Copied pixels** to compare the damaged control with three corrected repeats.

Use `--result-windows SHARED COPIED` with the two-display incident to include the 200% result-window measurements, the time between the two redraws on each play and a CSV download. The builder independently audits both recordings and checks their drawing data against the portable ZIP. The [matched results tool](../scripts/qa/result_pairs.py) also works without the guide. Supply the original directory, the two result directories, the 192 DPI reference file and a new output directory.

Use `--fault-tests CLEAN BLACK MIXED` with the two-display incident and stress options to include detection counts for each affected play. Supply the Saved test directory and the two [full fault tests](animation-investigation.md#every-planted-fault-detected). A combined run made with `saved.py --controls 100` puts the latter two in `CLEAN/control-shared` and `CLEAN/control-copied`. Use `CLEAN/timed-shared` for the retest in `--incident` and `CLEAN/timed-copied` for `--copied-retest`. The builder compares the digests of both readers’ raw observations on each display with the ones shown in the review. It recomputes the verdicts and rejects a different test program, reader, drawing, transfer method or timing setting. The damaged recordings must cover the original 37 plays and fail both screen checks.

[review.py](../scripts/qa/review.py) joins the plan, recorded observations, app artwork, screenshots, example outputs, ZIP hash and measurements. Use an unmodified QA library. Never insert personal documents or screenshots. The output embeds two fixture downloads and a CSV. It does not contain executables or contact a server.

With the original recording available, use `python3 scripts/qa/exact_rgb.py ORIGINAL target/saved-controls target/exact` to compare the 37 original plays with the five-scale test. Supply the suite folder as `--exact-screen target/saved-controls` when building the offline review. The exported CSV timestamps are microseconds relative to the start of each corresponding play. The rejection columns count complete readings on each display and reader.

In a review with fault maps, choose **Gestures → Inspect the Saved transition** and scroll to **Where the drawings broke**. Choose a test condition and a failed reading. **Drawing 11** and **Drawing 12** show the two source images with the same area magnified. **Fault map** returns to the selected reading. The builder checks every embedded drawing, in order, against the retested renderer’s premultiplied BGRA pixels at 200%. A changed color, transparency value or frame order that changes the displayed bitmap blocks the build.

Keep the `ui`, `keyboard` and `paste` event directories next to each editor summary supplied to `--edit-runs`. The builder checks the summaries against these events and checks any launcher status and logs. **Editing** shows 15 input classes per full session. Expand **Longest action** to see every class with a peak above 100 ms and its session number. This separate maximum applies even if the 95th percentile stays within 50 ms.

**Display history** keeps each full five-scale session in the order supplied with `--display-history`. Expand a scale and reader to compare p95, submissions and observations. Each session schedules 200 Look, 600 Turn and 800 Saved drawing changes per scale. The detail distinguishes an app skip from a submitted drawing missed by that reader. The builder checks that the two readers have the same number of submissions per gesture and verifies the minimum coverage per gesture for a passing recording.

The test-only edit clock measures the control call, work before layout, layout, widget changes, the first synchronous repaint and the remainder. The last four durations in the breakdown divide that remainder among polling Windows, dispatching a message, handling app events and measurement overhead. Never add them to the total a second time. A separate pair of UTC readings brackets each input outside the latency and CPU clocks. Use it to locate the event in an external recording. The enforced times come from the monotonic clock. The shipping reader does not collect these measurements.

The optional `--point-replays` takes eight directories in order. Supply the shared display control with the wait disabled, its three corrected repeats, the copied display control with full redraws, then its three corrected repeats. Use this together with `--incident`, `--copied-retest`, `--stress` and `--redraw`. The [point audit](../scripts/qa/pair_points.py) reads all observations, verifies one map per failure and requires that both display faults recur in their controls. It checks every repeat against the matching control. The offline browser test reads the full canvas and magnified detail back for each option and validates every point, including transparent areas.

[check_review.py](../scripts/qa/check_review.py) runs in headless Chromium using an offline Playwright page. It accepts the guide directory, ZIP directory and a new screenshot directory. Install Playwright 1.62.0 separately for this optional test. Pass `--chromium PATH` to use an installed browser. For the automated accessibility pass add `--axe PATH_TO_AXE_MIN_JS` from the pinned npm package `axe-core@4.11.1`. The harness checks its SHA-256 before loading it into the test page. The library is absent from the delivered HTML. Exercise keyboard navigation, focus and reduced motion by hand as well.


### Timed evidence from a clean work directory

Use private synthetic folders on a volume with space for the original corpus, snapshots and test copies. Start each command with a new result directory. These examples assume the repository tools, the Python dependencies and `dist` from the same checkout. On a shared builder run CPU-intensive measurements separately from compilation. Preserve compiler, machine, benchmark seed and fixture hashes with the trace.

```bash
python3 tests/fixtures/performance.py target/performance --full
python3 scripts/qa/measure.py target/performance target/run-small --suite small --runs 30 --sessions 3 --warmup
python3 scripts/qa/measure.py target/performance target/run-images --suite images --runs 30 --sessions 3 --warmup
python3 scripts/qa/measure.py target/performance target/run-large --suite large --runs 5 --warmup
python3 scripts/qa/measure.py target/performance target/run-repeat --suite repeat --runs 50
python3 scripts/qa/measure.py target/performance target/run-corpus --suite corpus
python3 scripts/qa/measure.py target/performance target/run-soak --suite endurance --runs 12
python3 scripts/qa/summarize.py target/run-{small,images,large,repeat,corpus,soak} --out target/work.json
python3 scripts/qa/paired.py target/performance target/regions --sessions 3 --runs 180
python3 scripts/qa/budgets.py --regions target/regions --out target/region-limits.json
python3 scripts/qa/sampling.py target/sampling
python3 scripts/qa/codecs.py target/performance target/codec-pdf --suite pdf --runs 30 --sessions 3
python3 scripts/qa/codecs.py target/performance target/codec-png --suite png --runs 30 --sessions 3
python3 scripts/qa/codecs.py target/performance target/codec-large --suite large
```

[measure.py](../scripts/qa/measure.py) runs the optimized workload test and independently inspects the outputs before it discards the private copies. The Linux process observer creates a session for this one test tree. The broker puts workers in separate groups in that session. The observer budgets 50 ms between snapshots using a monotonic schedule. During long endurance rests it reduces sampling to 1 Hz. Check measured intervals, lost snapshots and the number of jobs actually sampled. During rapidly exiting jobs even accurate sampling can miss a brief peak. On Windows also collect the Job Object peak and WPR attribution.

`--suite endurance --runs 12` rotates through a packet merge, a two-image batch, a three-part split and cancellation before preparing the second part. It verifies all scheduled slots including the final rest. At eight hours the same broker starts 50 pairs of merge and PNG jobs. It then holds for 30 s to measure recovery. The auditor requires a final quiet sample with no child in each interval and rejects observation gaps over five seconds. Use `--runs 1 --interval 8` for a short rehearsal. The rehearsal still runs the 100 recovery jobs. Older `--suite soak` data covers a different eight-operation sequence and lacks the immediate recovery workload.

Keep the 256 MiB storage reserve free in addition to space for the corpus, working copies and planned outputs. Account for any concurrent builds on the same volume. Each resource sample now includes free bytes on the work volume. For a planned cancellation the record must show `CANCELLED` at index 1 with zero files saved. If preparation returns another result, inspect `session-*/failure.json` for the last stage and part index, cancellation request, broker reply and count of published entries. The harness records the process status, active sequence and free bytes before discarding the temporary files. A failed or truncated sequence requires a new output directory and a restart at the first job.

Run the [pan study](../scripts/qa/pans.py) on the same generated corpus used for the image workload. It compares actual-size detail against the reference at each jump, small movement and return. Run the packaged Windows worker separately to compare two independent paths through WIC. The worker test uses synthetic inputs and runs without the broker. The final directory argument for each command must be new.

```bash
python3 scripts/qa/pans.py "$corpus" target/pans
python3 scripts/qa/budgets.py --pans target/pans --out target/pan-budgets.json
python3 scripts/qa/win_engine.py dist/Mirelle-0.1.1-win64.zip \
    --corpus "$corpus" --results target/worker-check
```

The pan driver records a matching `counters.csv` row for every request. Steps 0, 1 and 2 are the uncached jump, the 64-pixel pan and the return. Round zero is a warm-up. Broker and worker CPU values use 100 ns units. Wall time uses microseconds and excludes the counter reads. Parallel CPU times can sum to more than wall time. The Windows job fields are −1 when there is no Job Object, including a retained view. Every pan and return must show zero worker CPU. A missing measurement or mismatched order fails the audit.

The [region test](../scripts/qa/paired.py) checks complete decoding against the bounded crop decoder. Three sessions of 180 pairs give 30 observations at each of six locations in each session, excluding warm-up. The [position checks](../scripts/qa/budgets.py) recompute all 18 p95 values independently. They reject any group over 250 ms even when the overall session meets the target. Use `--native` to require the Windows codec. Shorter sessions are useful for smoke tests. The [sampling test](../scripts/qa/sampling.py) checks opaque display scaling against the original per-pixel alpha-aware implementation. The latter verifies output equality on every pair, uses the same synthetic bytes for both implementations and alternates which is timed first in seeded order. The [codec trials](../scripts/qa/codecs.py) measure the named CLI versions. They include process launch and exclude the UI and publication.

The benchmark enables [lab-counters](../crates/broker/src/lab.rs) in its test driver. The normal build omits this feature. On Windows the launcher records totals from each quiescent Job Object before closing it. The records include peak committed memory, worker process count, summed kernel and user time and read/write transfers. The transfer counts can include pipes and other I/O. The maximum peak across successive invocations represents the worker limit. Never sum peaks from different times. Check simultaneous whole-tree measurements from the external sampler separately. On Linux `getrusage` supplies parent and waited-child CPU times only. Each run records its accounting source.

Linux timing commands for [Saved](../scripts/qa/saved.py), [the result window](../scripts/qa/result_window.py), [OLE drag](../scripts/qa/drag_hover.py), [editing](../scripts/qa/editor.py), [desktop interaction](../scripts/qa/desktop.py), [startup](../scripts/qa/profiles.py), [worker jobs](../scripts/qa/measure.py), [paired decoding](../scripts/qa/paired.py) and [panning](../scripts/qa/pans.py) share a [benchmark lock](../scripts/qa/benchmark.py). A new command waits before starting its measured work, even from another checkout with the same user and temporary directory. Read-only audits remain available. The kernel releases the lock on exit. The lock cannot reserve physical processors or block unrelated software.

For the cross-test on a shared Linux host, inspect the allowed processors and their recent load. Supply a quiet processor in `MIRELLE_DISPLAY_CPU` to pin the disposable display, test application and observers together. For example, on a host where logical CPU 4 is available and quiet, run `MIRELLE_DISPLAY_CPU=4 bash scripts/qa/check.sh --cross --extended`. This enables CPU and cgroup accounting on the four unmodified Saved playback trials. Use `saved.py --linux-context` for the same accounting on a standalone run and its audit. Measured delays always count as recorded. A stall can explain a missing drawing without making the run pass.

On a shared Linux builder with cgroup v2, use `--linux-context` with `measure.py`, `desktop.py --wine` or `profiles.py` to record [aggregate scheduling counters](../scripts/qa/linux_context.py). Pin the processes with `taskset --cpu-list` at the start of the trial. The CPU times cover every task on the selected logical processors. The group totals may include unrelated tests. Steal time records virtual CPU time unavailable to the guest. It cannot explain any specific missed frame or slow job by itself. Preserve the original wall times and complete trial order. The records span the workload including warm-up, or the whole Wine session including prefix creation. They exclude compilation and post-run output verification.

### Enforce the measured limits

The [budget checker](../scripts/qa/budgets.py) reruns the evidence readers on raw data. It compares every measured session separately, including the worst edit as well as each p95. For valid evidence it writes a new report with all the observations and exits with failure if any session misses a limit. Malformed or truncated evidence stops the audit. The Windows runner also treats missing native counters as failures. A successful subset does not qualify a release. Keep earlier failures with the rerun and explain what changed.

```bash
python3 scripts/qa/budgets.py --out target/budgets.json \
  --workloads target/run-small --workloads target/run-large \
  --workloads target/run-images --workloads target/run-repeat \
  --workloads target/run-corpus --profiles target/launches \
  --screen target/observed
```

Add `--controls` for a full UI test folder, `--edits` for a standalone editing test, `--settled` for the directory containing `settled.csv`, `--idle` for three native idle runs, `--planner` for a planner CSV or `--cancel` for a four-stage cancellation log. Each argument can be repeated. A per-request acknowledgement on the broker and visible feedback on the desktop are separate observations.

### Windows controls on the Linux test host

A temporary 64-bit Wine prefix with a private X display isolates the synthetic interaction tests from the visible desktop. Wine offers no security boundary. Never run untrusted binaries with these commands. Keep personal files off the test host. `--ui` includes paste and undo, synthetic drops and a three-session on/off comparison of detailed logging. The paired cancellation test drives UI progress messages in memory. `--settled` occupies the test harness for about 132 minutes. Observe actual screen changes separately on an otherwise quiet machine.

```bash
python3 scripts/qa/desktop.py target/desktop --wine --ui
python3 scripts/qa/desktop.py target/settled-ui --wine --settled
python3 scripts/qa/field_control.py target/field-comparison --wine
python3 scripts/qa/field_control.py target/field-comparison --audit
python3 scripts/qa/hit_test.py dist/Mirelle-0.1.1-win64.zip target/clicks
python3 scripts/qa/support.py dist/Mirelle-0.1.1-win64.zip target/support
python3 scripts/qa/presentation.py target/observed --wine --enforce
python3 scripts/qa/x11_motion.py target/two-readers --wine --transport copied
python3 scripts/qa/saved.py target/saved-controls --wine --all-scales --controls 100 --one-level
python3 scripts/qa/saved.py target/saved-controls --audit --all-scales --controls 100 --one-level
python3 scripts/qa/complete_plays.py target/saved-controls --out target/complete-plays.csv
for lane in shared copied; do
    python3 scripts/qa/result_window.py "target/result-$lane" --wine \
        --references target/saved-controls/timed-shared --transport "$lane"
    python3 scripts/qa/result_window.py "target/result-$lane" --audit \
        --references target/saved-controls/timed-shared --transport "$lane"
done
python3 scripts/qa/replay.py target/forced-pair --wine --transport copied
python3 scripts/pack/assemble.py --offline --profile release-plain --out target/plain
python3 scripts/pack/assemble.py --offline --profile release-small --out target/small
python3 scripts/qa/profiles.py target/launches --plain target/plain --small target/small
python3 scripts/qa/idle_comparison.py target/launches target/idle-comparison
```

Run `python3 scripts/qa/editor.py target/editor --wine` to measure the editing path by itself. This starts a new Wine prefix with a private clipboard. The [editor test](../scripts/qa/editor.py) checks all 1,500 measured edits, including paste and undo, and the button state during seven paints. Use `python3 scripts/qa/editor.py target/editor --audit` to recalculate all 30 limits from the recordings. A missed maximum fails even if every p95 meets its limit.

The [standalone field comparison](../scripts/qa/field_control.py) uses a fresh desktop for each of three sessions. The [Win32 test](../crates/desktop/src/win/app/tests/ranges/pair.rs) shows both fields at the same position, with the same font and wrapping. The independent field uses a standard parent window and receives formatted UTF-16 directly. The application handles the normal edit or clipboard command, including validation and button updates. Both must finish with identical displayed text and line count. Undo must restore the selection's original contents. The audit rebuilds the order of every pair, checks the binary and exit records, and reports every action over 100 ms. These diagnostic runs do not change the B05 limits.

Rehearse a fresh extraction with [the portable test](../scripts/qa/portable.py). Run as a regular Linux user on the Wine QA host with the trusted ZIP from this build. The script creates separate temporary desktops and prefixes for a path with spaces, a non-ASCII path and a folder with write permission removed. It initializes Wine, supplies the compatibility runtime’s own zlib1.dll inside the disposable system directory where required and removes WINEPATH. After a successful no-op OS command without WINEPATH it measures first process creation to visible reader and usable picker. It records prefix setup separately. The two-second limit applies to each first picker. It opens the menu, opens and cancels the picker, checks Diagnostics and quits. The audit compares captured windows and the app inventory before and after each session. The checks cover the portable folder only. Follow the [native installation procedure](plan/installation.md) for Windows setup and removal.

```bash
python3 scripts/qa/portable.py target/portable --wine --kit dist/Mirelle-0.1.1-win64.zip
python3 scripts/qa/portable.py target/portable --audit --kit dist/Mirelle-0.1.1-win64.zip
```

### Portable test on a clean Windows machine

Build the [optional Windows check kit](../scripts/pack/portable_kit.py) on the development machine with `python3 scripts/pack/portable_kit.py dist Mirelle-Windows-check.zip`. This uses the same verified ZIP and samples. Check the kit SHA256 from a trusted source before extracting it. Read Start here.txt. Normal use of the portable application does not require any scripts.

On an interactive, clean Windows 11 24H2 x64 test desktop, the [standard-user check](../scripts/qa/portable-windows.ps1) inventories the extracted files, then times process start, visible reader, registered tray and responsive picker. It records one first launch and 50 restarts. The harness checks the executing path and requires that the process be unpackaged. It leaves the last reader running for the existing [document workflows](../scripts/qa/packet.ps1). Keep the Results folder for independent verification of the generated documents. A clean portable run cannot qualify MSIX deployment, post-reboot launches, signing or isolation.

Run `python scripts/qa/verify_portable_windows.py PATH_TO_RESULTS PATH_TO_KIT_ZIP` on the separate QA host with the original trusted ZIP and the complete Results folder. The [verifier](../scripts/qa/verify_portable_windows.py) checks the completion record, driver and inventory hashes, all 51 launches, timing limits and nine generated documents and images. The record checks consistency only. A trusted operator must still establish the guest and its clean state.

For the separate eight-hour Wine shell trial, extract the portable ZIP to a new local folder and run the following with the full path to its `Mirelle.exe`. Keep the three module snapshots, raw sample and event logs, and the subsequent idle trace. A missing inventory, inaccessible counters, a worker in the idle shell or an interaction crossing its assigned time slot fails the run.

```bash
python3 scripts/qa/wine.py /path/to/Mirelle.exe target/shell --full --shell-interval 600 --warmup 60 --idle 600
python3 scripts/qa/summarize.py target/shell target/shell/counter-trace
```

The 48 picker interactions run on a separate thread. The resident trial needs 28,801 process samples from second zero through second 28,800, with each timestamp inside the recorded second. The next 601 observations must cover at least 600 seconds of idle time. Keep both `scheduled_s` and `seconds`. A missed second cannot be interpolated or replaced by two observations in the next second. A short rehearsal can use `--shell-interval 4 --warmup 2 --idle 12` with a new output folder.

For [UX02](../scripts/qa/hit_test.py), install `xev` and `xwininfo` from `x11-utils` plus `xdotool`. Each scale runs the actual ZIP under a new prefix and display. A separate window records each button press and release before, during and after the reader's lifetime. The four corners and two transparent gaps must send both events to that window. The open book and stack must open the picker without leaking a click. Use `--dpi 120` to exercise only 125%. The script checks scaled positions against the raw reading pose before clicking.

To exercise the real OLE target in the unmodified portable package, use the [drag-and-cancel driver](../scripts/qa/drag_hover.py) after a screen run. Use the output folder printed by the screen test for the reference drawings. Only use a trusted local preview with its own synthetic sample ZIP. The example below covers one shared-display run at 200%.

```bash
python3 scripts/qa/drag_hover.py target/ole-192-shared --wine --dist dist \
    --references "$display/timed-shared" --dpi 192 --transport shared
python3 scripts/qa/drag_hover.py target/ole-192-shared --audit --references "$display/timed-shared"
```

For the complete set use new folders with each combination of 96, 120, 144, 168 and 192 DPI and `shared` and `copied` transports. Generate the full reference set with `--all-scales`. The driver uses the same X11 tools as the click trial plus GCC, libX11, libXdamage and the MinGW x64 C compiler. The [drag client](../scripts/qa/ole_drag.c) uses a Shell object for the cover PDF. It waits for the registered target to accept copying, holds for at least 320 ms and cancels without releasing the file into the application. The [screen reader](../scripts/qa/x11_hover.c) checks every opaque pixel against all drawings using the same exact comparison as the dual-reader tests.

The [server observer](../scripts/qa/x11_notice.c) separately records every redraw notification, the affected rectangle and the exact image sampled after the update. The [event audit](../scripts/qa/notice_records.py) checks the server clock, event order and complete reads before cancellation. Missing a drawing on either path fails even if the other path saw the correct image.

The polling observer stores up to 64 pending images in memory. `processing.csv` must account for every capture. A separate run with `--delayed-check` must capture the second Look drawing while classification of the first is still blocked. To recheck every changed pixel against the recorded redraw regions offline, pass the same `--references` folder to `--audit`.

Each trial creates an empty Wine prefix. The first launch includes one warm-up and 100 measured drags by default. The driver toggles Reduced motion through the menu, exits and restarts twice, checking all three preference bytes and four more drags at each setting. Only the reduced run may go straight to the last Look drawing. The [audit](../scripts/qa/hover_records.py) needs every expected drawing inside its own drag, a complete observation after cancellation, the original pose after each leave and three clean exits. No polling for a desired frame advances playback. This exercises Look, cancellation and settings persistence. Saved after publishing to an NTFS destination requires a separate native trial.

For [UX18 and D06](../scripts/qa/support.py), use a trusted portable ZIP, those same utilities and `x86_64-w64-mingw32-gcc`. An isolated prefix contains a directory in the place of the preferences file. Changing reduced motion triggers a genuine failed write. A [read-only observer](../scripts/qa/support_probe.c) inspects the focused control, session checkbox and the displayed preview in the test process. Keyboard checks cover the confirmation default, cancellation, opt-out, clearing, reopening and quitting. An export refusal must leave no file and must keep the preview intact. Only an exact byte match qualifies as a completed export. The Windows installation check requires a completed export.

The walkthrough checks the filename control twice, before typing and just before accepting the new name. After a refusal it still checks opt-out, clearing and restart. It then exits with a failure. Inspect `steps.jsonl` and `support.json`. The notice `streams` means Windows could not supply the `FileStreamInfo` query used to reject alternate streams. Wine 10 in this lab returns `ERROR_INVALID_FUNCTION` on a three-byte file. Treating that error as proof of a plain file would defeat the check. The Windows test therefore requires a native NTFS volume and a byte-for-byte comparison with the approved preview.

The revised broker creates the diagnostic log under an exclusive, create-new handle in a private directory. It holds that same handle through writing, flushing, validating and renaming without replacement. The private log is a frozen in-memory snapshot generated by the broker. If stream enumeration is unsupported, only this fresh log may use the volume capabilities path. The query on the exact open handle must succeed, report persistent ACLs and report no named streams. The broker then sets a protected owner and SYSTEM ACL. A failed query, a named-stream volume, a nonregular or linked file, a different destination volume or an ACL error prevents publication. Document inputs and worker candidates retain mandatory stream enumeration. Test the native volume branch with a real NTFS account.

The native I12 tests also seal a clean file, add a named stream without changing the visible bytes, then check the same file with a second hard link. Both changes must block publication. Removing each one must allow a fresh seal. A system that cannot query the streams fails this test.

The [presentation check](../scripts/qa/presentation.py) checks every opaque pixel after first separating the drawings using high-contrast points. The last Saved drawing shares the reading pixels. Use `--plays 1` for smoke testing. The full 100-play run enforces every timing gate by default. Any unclassified read fails even a smoke test. Inspect `samples.csv` against `submissions.csv`. Each row of `unknown.csv` counts probes that matched the preceding drawing only, the next drawing only, both or neither. The sum must match the size in `probes.csv`. These classifications provide context and cannot change a failed verdict. The summary retains actual sampling gaps. Never enable the observer on a personal desktop.

In the test build, `submissions.csv` includes timestamps for entry into the renderer, preparation of the bitmap, return from the layered-window update and completion of the display wait. Subtract `render_us` from `ready_us` to measure preparation, `ready_us` from `submit_us` for the Windows call and `submit_us` from `complete_us` for the reply. The `pixels` field records the size of the updated rectangle. The `rendering` section of the report counts late submissions by the first phase that crossed 35 ms. A drawing can also reach the screen late after an on-time submission. All display budgets still use the end of each screen read.

An [independent X11 observer](../scripts/qa/x11_motion.c) can also read a private Xvfb root window in the Linux laboratory. It needs a C11 compiler and libX11. The two-reader driver checks monotonic clocks against the same wall clock and rejects a missing starting hold or a timing discontinuity. Use `--all-scales` to include 125%, 150% and 175% between the standard endpoints. Use `budgets.py --screen` for full playback and `--replay` for all five transfer tests. The [incident record](animation-investigation.md) explains the shared, copied and synchronous transports, the failure criteria and the full-redraw controls.

On the private 24-bit X11 display, both observers compare every color channel of each opaque pixel with the rendered drawing. A difference of one level in a single channel fails the read. The driver records zero tolerance in `transport.json`, GDI writes `rgb-tolerance.txt` and X11 logs its own setting. A mismatch fails the audit. The standalone GDI reader uses the same zero threshold for the timed and rapid tests. It records the display driver in `gdi-source.txt`. The Windows budget check rejects Wine records, missing comparison information, a missing read of any submission, and any incomplete view of the final hold. Older recordings made with an allowance of three per channel remain historical.

To rehearse the standalone reader on a private Linux display, use a new output directory for each command.

```sh
python3 scripts/qa/replay.py target/gdi-stress --wine-gdi
python3 scripts/qa/presentation.py target/gdi-timed --all-scales --wine --enforce
python3 scripts/qa/budgets.py --replay target/gdi-stress --screen target/gdi-timed --out target/gdi.json
```

One missing resource observation counted by an older workload monitor also fails its numeric check. The current monitor records successful retries separately. An unrecoverable collection error stops the trial.

Before each clip the driver waits up to 15 seconds for a GDI sample at most 8 ms old and an X11 acknowledgement of a request made within 16 ms. Both readers keep all observations while waiting. During playback they sample independently. After the final stop they each take a new reading before releasing the window. The `post-roll.txt` protocol and `post_roll` results identify these checks. The [screen audit](../scripts/qa/presentation.py) rejects a sample that straddles the final stop in place of a full later read. A post-playback observation never counts toward coverage within a clip.

The [complete playback check](../scripts/qa/complete_plays.py) asks a stricter question of the two normal timed runs. Did both readers see every scheduled drawing, in order, within its own play? It also checks all warm-ups. An expired slot, a read spanning a play boundary with no complete read of that drawing inside the play, or even one unknown image prevents the export. Deliberately stalled and reduced-motion checks have separate schedules. Their results stay in the original audit.

The `--one-level` option adds two independent fault tests to `--controls`. On each affected Saved play, a separate X11 client toggles the low bit of the blue channel on one opaque pixel at (196, 282). It has the same value in all 19 drawings. Both readers must reject every complete view of the change, including at least one reading per exposure, with matching point maps. The original tests for black pixels and split images run separately. For a short rehearsal use `--controls 4 --one-level` without `--all-scales`.

For timed playback, each scale has `gdi-masks.csv` and, on a two-reader run, `x11-masks.csv`. A clean recording has just the header. For a failed reading the observer classifies every opaque point from that same read. The [auditor](../scripts/qa/timed_points.py) checks the original time interval, all point counts, identities and consistency with the reference artwork when available. The files contain no screen colors or transparent background pixels. Each observer stops with an error if the records exceed 16 MiB at one scale. Missing or inconsistent evidence also fails. The rapid pair replay uses a separate [two-drawing format](../scripts/qa/pair_points.py).

The Wine 10 X11 path uses a read-only server round trip after a successful window update. It keeps the shared image valid until the server has processed it. Native Windows bypasses this workaround. The `--no-reply` control is confined to the test build and available only in the separate Wine stress test. The driver and test record the switch independently. The [failure comparison](../scripts/qa/incident.py) requires a reproduced fault and three clean repeats with matching builds, drawings and observer hashes. To include the comparison in the offline report, pass `--incident ORIGINAL TIMED_RETEST --stress NO_REPLY TRIAL1 TRIAL2 TRIAL3` to `review.py`.

The launch and idle comparison scripts also run natively on a disposable MSVC developer image with the corresponding Windows builds. Verify the exact ZIP and the browser-free program path. The `bare` and `still` example targets require the test-only `lab-baselines` feature. They are omitted from normal packaging. Use the [installation matrix](plan/installation.md) for the signed artifact.

