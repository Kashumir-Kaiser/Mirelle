# Engineering preview verification

[Feature guide](features.md) · [Build instructions](engineering.md) · [Measurements](benchmarks.md) · [Acceptance baseline](plan/README.md) · [Install rehearsal](plan/installation.md)

## 0.1.1 portable import regression

The published 0.1.0 ZIP reproduced ISOLATION during PDF import on Windows Server 2025. The [0.1.1 Windows run](https://github.com/Kashumir-Kaiser/Mirelle/actions/runs/52438834918) used the release ZIP with SHA-256 `e5d9cf88e02ad24e689c3adb52cfc94ae5f772ecf24dd7ca5d9517d3e647d9c6`. To repeat the UI test, use a fresh disposable Windows profile and run `./scripts/qa/portable-import.ps1 -Zip .\Mirelle-0.1.1-win64.zip` in PowerShell 7 from the repository root.

- The packaged desktop added cover.pdf under a filename containing spaces and parentheses, then added report.pdf. All seven saved pages matched the originals in order using PyMuPDF text, boxes, rotation, image dimensions and rendered hashes.
- The same session optimized ramp.png from 40,899 to 1,510 bytes. All 127 × 79 RGBA pixels matched. Original hashes remained unchanged.
- [Six native broker checks](https://github.com/Kashumir-Kaiser/Mirelle/actions/runs/52438305199) covered isolation and NTFS publication, including alternate streams, hard links and permissions on 100 files after a name collision. These ran separately from the desktop ZIP.
- Wine 10 reached SANDBOX_UNAVAILABLE on a local PDF. It cannot provide AppContainer. There is no unprotected fallback.

## Historical 0.1.0 results

**Full production qualification remains blocked.** This record covers the 0.1.0 engineering build on Debian 13 x86-64, the Windows GNU build under Wine 10 and portable verification tools. It identifies the evidence for all 117 planned cases. The signed MSVC package, installed AppContainer boundary, physical Windows desktop, assistive technology and battery trials remain separate. Never rely on a successful simulation for a native security decision.

## Reading the result

**Portable build retested on December 29, 2026.** The interrupted December 27 records remain partial. The broker and shell each reached two of 48 operations in their interrupted trials. The new trials use fresh result directories and start at operation one. [The animation investigation](animation-investigation.md) distinguishes the original failed transition, the artwork change, the updated renderer and the verified shared-memory fix.

- **Pass** means the stated software case was exercised in its applicable test lane. This applies to that case only.
- **In progress** means specific portions passed. The observation states the remaining work or the scope of the evidence.
- **Blocked** means the principal observation requires a Windows host, trusted release candidate or physical equipment that was unavailable.
- **Fail** records a missed target in the measured environment. A Wine result does not establish a Windows failure.
- Each ID maps to its original action and pass rule in the [plan](plan/README.md). In the workbook the observed result is separate from that rule. A count of complete records says nothing about whether the build is qualified.

### Records and reproduction

| Record | Evidence and way to reproduce |
| --- | --- |
| Policy, Draft, Wire | [Policy tests](../crates/core/tests/policy.rs), [desktop tests](../crates/desktop/src/tests.rs), [wire tests](../crates/wire/src/tests.rs) and [worker unit tests](../crates/worker/src/main.rs). Run `bash scripts/qa/check.sh`. Search the test output by case prefix. |
| Cases, Proofs, Fuzz | [Generated cases](../crates/core/tests/generated.rs), [Kani](../crates/core/src/proofs.rs), [Verus](../crates/core/src/guards.rs) and [four fuzz targets](../fuzz/fuzz_targets). See the [verification commands](engineering.md#development-checks). |
| Files, Recovery, Faults | [Packet](../crates/worker/tests/packet.rs), [images](../crates/worker/tests/images.rs), [restart tests](../crates/worker/tests/recovery.rs) and [scripted broker](../crates/broker/src/testing.rs). The test transport is compiled only for broker unit tests. The integration suites use real worker processes. |
| Journey | [Mixed selection to nine verified files](../crates/worker/tests/journeys.rs) runs the production draft, submission, broker and workers. With `MIRELLE_RENDER=1`, an independent process also renders the resulting PDFs and decodes the images. |
| Splits, Codecs | [All cut sets](../crates/worker/tests/exhaustive.rs), [image checks](../crates/worker/src/image/tests.rs) and [direct Windows worker](../scripts/qa/win_engine.py). The independent readers are [listed with the fixtures](../tests/fixtures/README.md). |
| Controls, Shell, Art | [UI walkthrough](../crates/desktop/src/win/app/tests.rs), [COM tests](../crates/desktop/src/win/dialogs/tests.rs), [Wine startup](../scripts/qa/wine.py) and [art checks](../scripts/qa/art.py). These use a virtual display and synthetic files. The control walkthrough constructs rows in memory and does not publish files. |
| Privacy, Trace | [Log tests](../crates/core/tests/diagnostics.rs), export in Recovery, [lab provider](../crates/desktop/src/win/trace.rs) and [offline trace audit](../scripts/qa/lab_trace.py). The built-in log and the optional test provider have different schemas. |
| Kit, Setup, Native | [Archive checks](../scripts/pack/check.py), [fresh developer test](../scripts/qa/dev_install.sh), [MSVC procedure](../scripts/qa/windows.ps1), [standard-user kit](../scripts/qa/install.ps1) and [isolation probe](../crates/broker/examples/isolation_probe.rs). Native IDs identify procedures awaiting execution. |
| Metrics | [Measurements, methods, limitations and raw record names](benchmarks.md). Mixed-machine numbers are never pooled. |

### Checking which tests actually ran

The original desktop total of 54 included eleven optional measurement functions that returned immediately when called without an output location. The [desktop drivers](../scripts/qa/selection.py) now exclude unrequested measurements. Direct calls must fail if the required location is absent. Tests confirmed all eleven refusals on the default build, a twelfth in the comparison build and both unconfigured image benchmarks. The default desktop suite ran 45 tests, including the single-level color and delayed-start regressions, with eleven explicitly filtered.

The [workload driver](../crates/worker/tests/workloads.rs) also rejected a missing path, an empty path, an empty request list and a missing corpus. Each failed before writing any result. With the prepared three-file input, it wrote one measurement and the nine merged pages matched the source order.

The extended run passed 178 observer and evidence tests and nine packaging tests. The OLE additions brought the first total to 189. All ten portable drag recordings passed an independent replay. The subsequent run passed 196 evidence tests and nine packaging tests. The five-scale screen suite ran with 216 evidence tests. The latest portable check passed 237 QA tests and nine packaging tests. The additions cover fresh extractions, disabling each renderer repair independently, complete playback sequences and per-crop CPU records.

The four 900-second parser runs completed 43,513,679 executions. Repeating them with the same limits added 20,054,085 executions. A third set ran 15,588,927 more executions on the current parsers. All three sets completed without a finding. The totals count executions, including repeated inputs.

A separate portable nextest run passed 133 tests. Six opt-in tests were excluded from that number. They cover the quality sweep, exhaustive splits, cancellation, two paired image measurements and the workload driver. The dependency scan found no unused dependencies. With the cached advisory data and default configuration, the advisory, ban and source checks passed. The duplicate-version warnings were for `miniz_oxide` and `syn`.

### Portable line coverage

The `--coverage` run used LLVM with the locked workspace and 10,000 generated inputs per property. The [coverage check](../scripts/qa/line_coverage.py) counts executable lines in portable source files. It excludes test modules, the scripted broker and the raster sampling harness. The 95% requirement applies separately to policy and the wire protocol.

| Area | Source files | Covered lines | Total lines | Coverage |
| --- | ---: | ---: | ---: | ---: |
| Policy | 8 | 781 | 782 | 99.87% |
| Wire protocol | 2 | 129 | 130 | 99.23% |
| Broker | 8 | 1,197 | 1,276 | 93.81% |
| Desktop | 7 | 1,066 | 1,077 | 98.98% |
| Worker | 9 | 1,323 | 1,397 | 94.70% |

The one missed [policy line](../crates/core/src/diagnostics.rs#L166) returns when one formatted event would exceed the entire 64 KiB detail buffer, even with all previous events removed. The typed events use fixed labels and bounded integers. None reached that branch. The missed [wire line](../crates/wire/src/detail.rs#L44) guards against a combined response over 8 MiB. The preceding bounds cap the ordinary pair at 8 MiB and a fit with detail at 6,062,080 bytes. These Linux counts exclude Windows-only code. Check real Windows behavior separately under the native cases below.

## Portable revision checks

The current revision passed 133 Rust tests in release mode and a separate eight image tests with counters. The QA script suite passed 238 tests. Both Linux and the Windows target passed Clippy with warnings denied. The Windows GUI runner completed all 52 selected tests. The broker checks rejected unsupported volume configurations. Both diagnostic integration tests passed on the cross-compiled build after the Wine runner resolved Cargo's host path through the Z: drive. The first attempt had stopped at broker initialization. The tests verify byte identity, rejection of existing names, invalid extensions and private roots. Earlier proof, fuzzing and soak figures below are historical and do not certify the revised binaries.

## Policy and unit tests

| ID | Status | Record | Observation |
| --- | --- | --- | --- |
| U01 | Pass | Policy | Format and count route correctly. Unsupported rows and mixed groups stay distinct. |
| U02 | Pass | Draft | Append and replace preserve the accepted draft. Busy and stale events were rejected. |
| U03 | Pass | Draft | Cover, report, appendix produced 1, 2–7, 8–9. Selection followed the moved row. |
| U04 | Pass | Draft | Parent labels distinguish equal names. Removing a repeat cleared its approval. |
| U05 | Pass | Policy | Leading zeros, singleton ranges, overlaps and requested repeats kept their order. |
| U06 | Pass | Policy | Invalid tokens and overflow returned a location and prevented a runnable plan. |
| U07 | Pass | Policy | Cuts 7 and 1 sorted into three parts. Duplicate and endpoint cuts were refused. |
| U08 | Pass | Policy | Compact spans reproduced 10,000 pages exactly and rejected excess output. |
| U09 | In progress | Policy | Tested row, byte, path, range and count limits. Native disk and path extremes remain. |
| U10 | Pass | Proofs | Checked pixel and buffer sizes matched the wider integer model within proof bounds. |
| U11 | Pass | Policy | Equal and larger candidates were skipped. Integer savings and empty results matched. |
| U12 | Pass | Draft | Invalid qualities blocked progress. Changes cleared approval and obsolete replies. |
| U13 | Pass | Wire | Engine arguments came from aliases and validated numbers, including unusual names. |
| U14 | Pass | Policy | Reserved names, unsafe components and collisions were refused or re-suggested. |
| U15 | Pass | Wire | Bounded frames and job matching rejected malformed, truncated and stale responses. |
| U16 | Pass | Wire | Encryption probe exit codes were handled separately from conversion and checking. |
| U17 | Pass | Policy | Cancellation, retries and late events could not produce a second publication. |
| U18 | Pass | Policy | Checked negative origins and DPI bounds. Tested late frames in 10,000 generated sequences and three bounded clock proofs. |

## Generated checks and proofs

| ID | Status | Record | Observation |
| --- | --- | --- | --- |
| V01 | Pass | Cases | Generated moves, removals and split intervals matched independent expansion. |
| V02 | Pass | Cases | Generated grammar and event sequences matched the reference behavior. |
| V03 | Pass | Proofs | Kani checked 1–6 occurrence moves and buffer arithmetic. Cover witnesses reached. |
| V04 | Pass | Proofs | Kani checked eight steps and two tickets, including cancel and retry interleavings. |
| V05 | Pass | Fuzz | Four parsers ran three times for 900 seconds each. All 79,156,691 executions finished without a finding. |
| V06 | Pass | Proofs | Verus proved both guards. Miri passed 50 distinct tests including the interrupted redraw and playback clock regressions. |

All six [Kani harnesses](../crates/core/src/proofs.rs) passed and reached all 12 cover properties. The three animation checks include the short interval seen in Saved, the 350 ms stall and a stale timer after a replacement gesture. These checks cover the clock's decisions. The [screen tests](animation-investigation.md) also check what becomes visible.

The [interpreter run](../scripts/qa/miri.sh) passed all 50 distinct tests in five groups of 1, 6, 20, 9 and 14. The smaller repeat of three groups is excluded from this count. The 14 portable desktop cases include the retained bitmap after an interrupted update. Five large raster tests ran in the compiled suite outside Miri.

The [Verus contracts](../crates/core/src/guards.rs) cover append-only span construction on success, an unchanged prefix on failure and the exact conditions to allow a save. They trust the verifier’s vector specifications, allocation and compiler. They do not prove the caller’s ticket source, clocks, disk operations, external codecs or Windows APIs. Kani checks bounded harnesses. Its log includes unsupported-construct warnings for library code. Reachability and the model bounds matter when reading a successful result. Miri ran the policy and diagnostics test binaries plus portable desktop and protocol unit tests. This project has no custom C shim.

## Integration contracts

| ID | Status | Record | Observation |
| --- | --- | --- | --- |
| I01 | In progress | Controls | COM, busy and invalid data checks passed. The packaged reader handled 1,090 OLE drags and cancellations. Repeat with Explorer. |
| I02 | In progress | Files | Same-size replacements and invalid locations were caught. Test NTFS sharing locks. |
| I03 | Pass | Files | Six permutations, aliases and repeated sources preserved the requested page order. |
| I04 | Pass | Splits | All 256 cut sets were classified. Checked 1,279 parts and three extraction recipes. |
| I05 | In progress | Metrics | Structural renders and lossy checks passed. Complete native visual assessment. |
| I06 | Pass | Codecs | Preserved hidden RGB, alpha and supported chunks. Rejected unsafe chunk layouts. |
| I07 | In progress | Codecs | EXIF orientations and quality sweep passed. Wine needed the fallback encoder. |
| I08 | In progress | Files | Unsafe PDF, PNG and JPEG fixtures were refused. Expand the native rejection set. |
| I09 | Blocked | Native | The child and loopback probe builds. Measure real Windows tokens, limits and access. |
| I10 | Blocked | Native | Run native cross-job denial, ACL cleanup, partial setup and unwind checks. |
| I11 | In progress | Faults | Staged substitutions and extra or missing files stopped save. Verify NTFS streams. |
| I12 | Blocked | Native | Test built for NTFS. Check first-visible folder contents, identity and access entries. |
| I13 | In progress | Shell | Wine launch and injected shell events passed. Repeat on real lock and Explorer restart. |
| I14 | In progress | Privacy | Log and export canaries passed. Check OS logs and native failure paths separately. |

## Failures and races

| ID | Status | Record | Observation |
| --- | --- | --- | --- |
| F01 | In progress | Faults | Simulated quota failures left no partial group. Real volume exhaustion is pending. |
| F02 | In progress | Faults | Linux child failure, stall and termination recovered. Repeat with Windows job limits. |
| F03 | In progress | Faults | Simulated isolation and missing binaries failed closed. Verify native isolation errors. |
| F04 | In progress | Recovery | Source drift and removed parents blocked publication. Test Windows ACL revocation. |
| F05 | Pass | Recovery | Raced destination names stayed intact. The losing save required a new decision. |
| F06 | Pass | Faults | One hundred synchronized trials on each side of the commit boundary passed. |
| F07 | Pass | Controls | Obsolete progress, completion and error events left the current draft intact. |
| F08 | In progress | Recovery | Six process termination checkpoints passed on Linux. Repeat installed on NTFS. |
| F09 | Pass | Faults | Invalid inventories and corrupt staged output blocked the entire batch. |
| F10 | In progress | Faults | Timeout, memory and crop caps held in host tests. Check Windows counters and quotas. |

## End-to-end journeys

These cases require the installed shell. The continuous test supplies selections directly to the desktop draft on Linux. It checks repeated-source approval, skips an unsupported selection, reopens the freshly merged packet, cancels before the second split part and completes a retry. It exercises three image rows, previews two and publishes only the two smaller results. All nine outputs passed independent checks. This leaves real Windows dialogs, Explorer interaction, package behavior and assistive technology to be verified.

| ID | Status | Record | Observation |
| --- | --- | --- | --- |
| E01 | In progress | Journey | Nine pages verified from the displayed plan. Test drop, picker and Explorer handoff. |
| E02 | In progress | Journey | Appended cover triggered approval. Collision tests passed. Verify installed behavior. |
| E03 | In progress | Journey | Split, cancel and retry passed on the new packet. Repeat with installed controls. |
| E04 | In progress | Journey | Ordered repeats and invalid syntax passed. Check the native correction announcement. |
| E05 | In progress | Journey | Structural trial and approved smaller copy passed. Run the installed review flow. |
| E06 | In progress | Journey | Verified orientation and paired crops across images. Test live WIC review. |
| E07 | In progress | Journey | Both groups saved. Unsupported and larger files were skipped. Repeat on Windows. |
| E08 | In progress | Controls | Late drops, lock and tray recovery passed with injected events. Test Explorer restart. |
| E09 | In progress | Shell | Picker cancel, diagnostics and quit ran under Wine. Native export and Narrator remain open. |


## Interaction, accessibility and animation

| ID | Status | Record | Observation |
| --- | --- | --- | --- |
| UX01 | In progress | Shell | One-instance and tray checks ran in Wine. Verify focus on Windows launch and restart. |
| UX02 | In progress | Controls | All 60 Wine clicks reached the correct window at five scales. Verify Explorer drag and click-through on Windows. |
| UX03 | In progress | Controls | Intake bounds, busy feedback and name handling passed. Try Explorer overflow. |
| UX04 | Pass | Controls | Mouse messages and keyboard produced 1, 2–7, 8–9. Duplicate, scrolling and drag cancellation passed under Wine. |
| UX05 | In progress | Controls | Split preview and cut rules passed. Check every keyboard error path on Windows. |
| UX06 | In progress | Controls | Invalid range focus and correction passed. Check the redaction warning in Narrator. |
| UX07 | In progress | Codecs | Structural default and unsafe fixtures passed. Test interactive lossy review. |
| UX08 | In progress | Controls | Verified 20-row selection, stale crops and both pane modes. Check native displays. |
| UX09 | In progress | Draft | Group switching and retirement passed. Complete a two-group save on Windows. |
| UX10 | In progress | Recovery | Collision and changed-source tests passed. Check the installed destination picker. |
| UX11 | In progress | Faults | Busy and publication guards passed. Test real Quit and failure recovery during split. |
| UX12 | In progress | Controls | Tested lock events and folder substitution. Check real lock and Explorer launch. |
| UX13 | In progress | Controls | Passed five layout scales and tab checks. Verify 200% text and a live display change. |
| UX14 | In progress | Controls | Checked button name, type and one activation. Test keyboard and Narrator on Windows. |
| UX15 | In progress | Controls | Checked contrast ratios and mixed scripts. Inspect Windows themes and backgrounds. |
| UX16 | Pass | Art | Only current success played Saved. Done stayed visible, enabled and focused throughout 202 recorded completions. |
| UX17 | In progress | Art | Motion choices persisted across 20 restarts. All 40 reduced drags showed only the last Look pose. Verify Windows lock and OS settings. |
| UX18 | Pass | Privacy | All 18 checkpoints passed on the revised portable build under Wine. Export matched the frozen preview byte for byte. Cancel, opt-out, clear and relaunch passed. Installed Windows coverage remains under E09. |

The scroll regression compares the real panel against a full repaint with a small tolerance for focus and theme cues. Before the fix the JPEG consent screen had 3,371 stale pixels. After invalidating moved children the check passed. The selected-row palette falls back to readable colors for low-contrast system pairs. Script shaping and linked fonts restored Arabic and Japanese test names on the virtual display. Final legibility depends on installed fonts.

## Installation and maintenance

The [portable test](../scripts/qa/portable.py) opened the current ZIP under three fresh Wine prefixes. The paths contained spaces, accented and Japanese characters, or a read-only installation folder. The test checked startup, the menu, the file picker, cancellation, diagnostics and exit. All 19 files matched the archive and remained unchanged after each launch. A second audit verified all twelve captures and their window records. The first working picker was observed at 325.716 ms for the path with spaces, 352.198 ms for the Unicode path and 323.180 ms for the read-only path. Each time starts immediately before the first process launch. Wine initialization took 6.48 to 7.69 seconds separately. The first attempt without WINEPATH failed in Wine's own system command before Mirelle could start. The corrected test initializes Wine, supplies the system zlib1.dll required by its USER32 in the temporary system directory, clears WINEPATH, rechecks that OS command and then times the reader. No shipped binary imports zlib1.dll. The [Wine setup warning](benchmarks.md#b01-and-b16--is-the-reader-ready) occurred when creating these x64 prefixes. These launches do not exercise native MSIX installation.

The signed-package cases use an independent hash and a standard account. See the [step-by-step procedures](plan/installation.md). The linked kit scripts are test entry points. No unsigned package was registered and no trust store was changed.

| ID | Status | Record | Observation |
| --- | --- | --- | --- |
| N01 | Blocked | Kit | Archive and MSIX structure checked. Clean offline deployment needs trusted signing. |
| N02 | Blocked | Kit | Portable launch ran in Wine. Confirm Start activation, focus and registration on Windows. |
| N03 | Blocked | Kit | Verified synthetic outputs separately. Run the entire installed workflow offline. |
| N04 | Blocked | Native | Inspect packaged tokens, ACLs, loaded modules, process tree and staging access. |
| N05 | In progress | Kit | Package checks rejected bad blocks, publisher and version. Test deployment refusal. |
| N06 | Blocked | Native | Use disposable VM snapshots for low space, cancelled and interrupted deployments. |
| N07 | Blocked | Native | Test unsupported OS, policy refusal and missing App Installer on separate guests. |
| N08 | Blocked | Native | Verify two standard profiles, separate registrations, settings and Explorer recovery. |
| N09 | Blocked | Native | Requires an earlier signed version and a higher signed upgrade with the same identity. |
| N10 | Blocked | Native | Rehearse an update with an open draft or active split, cancellation and interruption. |
| N11 | Blocked | Native | Verify downgrade refusal and a known-good rebuild with a higher signed version. |
| N12 | Blocked | Native | Exercise Repair and Reset separately and compare retained documents and preferences. |
| N13 | Blocked | Kit | Check uninstall, sign-in, reinstall and the second user against original inventories. |
| N14 | In progress | Recovery | Restart and look-alike protection passed on the host. Check installed NTFS cleanup. |
| N15 | Blocked | Native | Inspect residual stages and grants after crash then reset without a relaunch. |
| N16 | In progress | Setup | Both private homes recovered. Preinstalled OS tools and cached archives were used. |

Core setup took 255 seconds, and full setup took 641 seconds after a five-second interruption. Both were new Debian user tool homes with no installed Rust tools in those homes. The host supplied system utilities and verified cached asset archives. Cargo could fetch additional pinned inputs. Cache checks then ran with Cargo offline. An empty home, an interrupted full home and a missing optimizer were each rejected. Repair restored the optimizer. Setup preserved the host’s rootless Valgrind and Wine launchers. The host had system dependencies and network access.

The first core check identified a missing matching loader for Memcheck. An intermediate run also lacked the rootless Wine launcher. A later core probe printed success but **failed**. Wine reported a page fault after the disposable C and Rust executables finished. Three isolated repetitions and the full profile finished without that fault. The [corrected launcher](../scripts/cloud/wine.sh) now checks the whole session, including shutdown. A test reproduces the late error after a zero exit and requires failure. The virtual environment reports a missing 32-bit Wine helper. Only the 64-bit targets were run. Kernel performance events were denied. Callgrind, Memcheck and Heaptrack probes were available.

## Performance

| ID | Status | Record | Observation |
| --- | --- | --- | --- |
| B01 | In progress | Metrics | Revised picker p95 reached 288.929 ms over 50 warm launches. Native tray and reboot checks remain. |
| B02 | In progress | Metrics | Nine full ten-minute trials met the sampling rule. No CPU or I/O growth under Wine. Private working set needs Windows. |
| B03 | In progress | Metrics | Filtered run passed all 60 checks in 12 ten-minute holds. No app activity. Verify real lock and suspend on Windows. |
| B04 | In progress | Controls | Measured 300 COM drops to Cancel. Verify Explorer, presentation and page counts. |
| B05 | In progress | Metrics | Revised layout passed all 30 limits in 1,500 inputs. Maximum 26.373 ms. Check on Windows. |
| B06 | In progress | Art | All 37 transitions passed on both displays. All 16,000 changes and 48,881 result-window reads matched. Physical display pending. |
| B07 | In progress | Controls | Completed 1,000 post-warm-up cycles. Wine lacks reliable native resource counters. |
| B08 | In progress | Metrics | Alternating job series checked on Linux. Native tree commit and recovery remain. |
| B09 | Pass | Metrics | Three 1,000-iteration sessions verified ordered spans and allocation counts. |
| B10 | In progress | Metrics | Small and large PDF series verified. Repeat with installed Windows workers. |
| B11 | In progress | Metrics | Measured three PDF settings. Visual review on representative displays remains. |
| B12 | In progress | Metrics | PNG presets and pixel preservation exercised. Repeat on reference Windows hardware. |
| B13 | In progress | Metrics | All three 57-limit runs passed, including two compilation trials. The highest jump p95 was 181.414 ms. All three image sessions passed. The Windows worker matched independent decodes under Wine. Native WIC latency still needs measurement. |
| B14 | In progress | Metrics | Forty cancel boundaries and retries passed. Measure the visible Windows response. |
| B15 | Blocked | Native | A physical battery-powered laptop and repeated paired power measurements are needed. |
| B16 | In progress | Metrics | Current short rehearsal verified 172 files from 148 jobs. An earlier build recorded all 28,801 readings over eight hours. Repeat on Windows. |

## Diagnostics and logging

| ID | Status | Record | Observation |
| --- | --- | --- | --- |
| D01 | In progress | Privacy | Error-only defaults and session reset passed. Inspect native persistent state. |
| D02 | Pass | Privacy | Opt-out now clears live detail during export. Re-enabling collects future detail only. The reviewed copy stays frozen. |
| D03 | In progress | Privacy | Private canaries were absent from the typed log. Inspect OS and crash artifacts. |
| D04 | Pass | Privacy | Repeated errors coalesced. Event and byte bounds held under a burst. |
| D05 | In progress | Recovery | Frozen export and new-name checks passed. Verify a real full disk and denial. |
| D06 | In progress | Privacy | Keyboard Keep and Clear, reopen and restart passed. Repeat installed with Narrator. |
| D07 | Pass | Wire | Closed event fields and malformed, mismatched or obsolete worker data were checked. |
| D08 | In progress | Privacy | Linux traces showed only local process sockets. Repeat across Windows deployment. |
| D09 | In progress | Recovery | Corrupt preferences and interrupted publication checked. Test installed cleanup. |
| D10 | In progress | Trace | 300 matched UI pairs and 42-event sequences passed. Capture live Windows ETW. |

## Before distribution

1. Build the MSVC package from the verified source, validate its dependencies and redistribution terms, sign it and verify the timestamp and identity independently.
2. Pass N01–N15 on clean Windows images. Check actual worker isolation and crash cleanup before processing any real documents. A failed security or correctness check blocks release.
3. Exercise the complete installed journeys with a mouse, keyboard and Narrator, including supported scales, contrast and reduced motion. Measure the outstanding performance cases on physical hardware.
4. Record the build hash, machine class, status and redacted evidence separately for each run. Retain failed trials. Repeat affected tests after a fix.

