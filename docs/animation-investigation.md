# What happened during Saved

[Acceptance rule B06](plan/benchmarks.md) · [Full performance record](benchmarks.md) · [Verification status](verification.md)

**The renderer now keeps the reader’s outline fixed, waits for Wine to finish using the previous bitmap and redraws only the part that changed.** The [result window test](#watching-the-result-window-at-200) repeated all 37 problematic plays on both display paths, including warm-up. Every read matched the reference pictures, and Done kept keyboard focus. The [fault tests](#confirming-exact-detection-on-all-37-plays) still catch a one-level error on a single pixel.

**All 37 affected Saved transitions passed the [latest exact color check](#rechecking-every-scheduled-drawing).** Both readers saw drawing 11 immediately followed by 12 on both displays, including warm-up. Across five scales, all 984,596 screen readings matched the compiled artwork with zero color tolerance. Both readers saw all 16,000 measured changes, plus 160 warm-up changes. The [packaged drag test](#checking-the-packaged-reader-during-a-drag) covers Look in the unmodified executable.

The [earlier exact color test](#exact-color-at-five-scales) recorded 940,469 matching readings. Six Turn changes expired. A [later failed run](#when-the-display-benchmark-overlaps-another-job) skipped drawing 11 on Saved play 39. The repeat checked every change during each play, including the missed one.

**Earlier checks with a three-level color tolerance also passed all 37 transitions.** GDI and X11 each saw drawing 11 immediately followed by 12 in all 37 plays, including warm-up, on both displays in each of three runs. They identified all 2,227,736 timed reads and all 183,015 stress reads. The [two-scale retest](#rechecking-every-transition) showed every planned change. In the [five-scale repeats](#repeating-at-five-scales) three drawings expired during two pauses at other scales. These are software observations on Wine 10. Testing the physical display on Windows is still required.

Turning off the wait reproduced 80 black readings. Forcing full redraws on the copied display reproduced 352 mixed drawings. With both fixes restored, [the latest six multicore stress tests](#disabling-each-fix-on-the-current-build) passed every one of 93,092 reads. The [earlier stress tests](#switching-off-one-fix-at-a-time) recorded 77,402 matching reads. [The point maps](#locating-the-faulty-points) show how to locate each fault. [The playback record](#rechecking-the-preview) distinguishes expired drawings from corrupted ones.

**The initial screen test failed.** The reader recognized every requested drawing at some point and also recorded broken intermediate images. At 200% there were 36 unknown reads during measured playback plus one during warm-up. All 37 fell between the second and third Saved drawings. A reading is one observation, so several bad reads can describe one visible fault.

## The original evidence and the fix

The initial run `display4` retained timestamps and drawing IDs. It did not retain the colors of the 37 bad samples. We can locate them precisely. We cannot reconstruct each pixel of those images.

The [row-by-row analysis](../scripts/qa/incident.py) matched all 37 to **37 different Saved plays**. Each unknown had an immediate neighbor of 11 before it and 12 after it. The reads finished between 202.355 and 241.295 ms after the start of their clip. Measured play 89 finished the bad read before the call submitting drawing 12 returned. The other 36 reads began after it returned. None straddled that return. A submission timestamp cannot tell us when the server or the panel showed the image. The export uses CSV line numbers including the header, play zero for warm-up and microseconds on each recording's clock. Compare elapsed times relative to the respective request.

A diagnostic replay of the same two drawings reproduced four faulty reads. At 28 of 30 diagnostic points the colors agreed with the new drawing. The other two agreed with neither drawing. An isolated Win32 window then showed **black** at local coordinates (230, 189) and (236, 190) where the inputs were both opaque. Changing the treatment of transparency eliminated those two faults in three controls. A simple mixture of valid drawing colors would not explain those black points.

The [artwork](../crates/desktop/art/mod.rs) now turns the page and lifts the cover in front of the cape. The [builder](../crates/desktop/build.rs) rejects any change to the alpha mask across the 19 drawings. The screen audit now [fails on one unknown](../scripts/qa/presentation.py), even in a warm-up or while waiting between clips. It compares the visible pixels with every known drawing without using the playback order to choose an answer.

Two 600-play retests recorded 77,275 and 72,310 reads without an unknown. The first checked every changing opaque pixel. The second checked all 13,483 and 54,675 opaque points at the two display sizes. [The timing record](benchmarks.md#b06--were-complete-drawings-visible) counts eight missed changes across those two tests.

## A second failure under rapid updates

The fixed outline removed the original pair of faulty points. An early isolated run still showed an additional burst of 11 unknown reads at seven lower positions. A later 30-trial stress test observed three black partial drawings in two trials with a 3 ms wait. The black regions covered 44,880, 53,392 and 34,406 of 54,675 opaque points. These records remain failures. The precise cause of each historical observation is unknowable from the limited samples retained.

To isolate the display path, two independent observers read the same disposable desktop. One called GDI inside Wine. The other read the X server root directly through XGetImage. Both checked every opaque pixel of the same two compiled 384 × 384 images. The pair has SHA-256 `3322d9052cf3e9a839b559d3ab036aee5dca322a43e1c5c78791153b5219af33`. The readers run at different rates. Their counts must not be added to estimate the number of distinct visible incidents.

### Independent window experiments

| Experiment | GDI unknown / reads | X server unknown / reads | What the bad reads contained |
| --- | ---: | ---: | --- |
| 6,000 immediate full updates with shared memory | 1,272 / 5,013 | 1,372 / 4,587 | Each reader found one mixture. Every other bad read contained black. |
| Same updates with copying | 0 / 9,515 | 869 / 9,486 | Mixtures only |
| 2,400 resubmissions of one drawing with shared memory | 422 / 2,118 | 363 / 1,632 | Black only |
| Same single drawing with copying | 0 / 3,654 | 0 / 3,490 | None |
| Changed rectangle with shared memory | 41 / 907 | 28 / 614 | Black only |
| Changed rectangle with copying | 0 / 1,887 | 0 / 1,569 | None |

The two observers independently saw 536 identical black patterns in the first experiment. They saw 186 in common when the source never changed. In that experiment a mixture of successive drawings is impossible. Neither a parser error nor the app's animation timer is needed to reproduce the failure.

[Wine 10 clears the target area to black before alpha blending](https://github.com/wine-mirror/wine/blob/wine-10.0/dlls/win32u/window.c#L2497-L2506). Its display driver [submits a shared buffer](https://github.com/wine-mirror/wine/blob/wine-10.0/dlls/winex11.drv/bitblt.c#L1646-L1661) and [flushes the connection](https://github.com/wine-mirror/wine/blob/wine-10.0/dlls/winex11.drv/bitblt.c#L1804-L1858). Flushing sends pending requests. The server can still be reading. The evidence is consistent with reusing that buffer too early. When copying is used, a large update can reach the server in several pieces. Turning on synchronous X11 processing removed the black reads in the controlled repeat. This isolates a Wine/X11 interaction. It does not establish that a native Windows compositor behaves the same way.

## What changed in the application

The [renderer](../crates/desktop/src/win/pet.rs) now passes a bounding rectangle to UpdateLayeredWindowIndirect. It compares the requested drawing with the last successful submission. The [calculation](../crates/desktop/src/atlas.rs) accounts for both neighboring pixels used by the scaler. It remains correct when a frame was skipped or a different gesture interrupted the first one. A new or resized surface, repositioning, showing the reader again or a failed window submission invalidates the previous state. Drawing then covers the full surface.

A pixel comparison exercised all 19 × 19 ordered pairs at every integer DPI from 96 through 240, giving 52,345 checks. Starting with a previous image and replacing the changed rectangle always reproduced the entire next image. The application skips repeated identical drawings. Only the stress test deliberately forces redundant full submissions. The distributed executable has no X11 instrumentation, screen sampling or artificial delay.

## Stress test of the Win32 renderer

Every run below uses the same test binary. It holds the first drawing for one second without submitting, forces 600 identical updates, sends 1,800 changing updates immediately, sends 1,000 with a 3 ms wait and sends 100 with a 100 ms wait. Waiting is in addition to rendering time. This tests transfer integrity. The normal playback tests below use the application clock.

| Evidence | Transport and update | GDI unknown / reads | X server unknown / reads | Result |
| --- | --- | ---: | ---: | --- |
| `cover-1` | Copied, changed rectangle | 0 / 8,332 | 0 / 7,090 | Passed |
| `cover-2` | Shared, changed rectangle | 115 / 7,617 | 177 / 6,023 | Failed |
| `cover-3` | Shared, synchronous server, changed rectangle | 0 / 9,153 | 0 / 6,391 | Passed |
| `cover-4` | Copied, forced full redraw | 0 / 12,470 | 409 / 8,273 | Failed |
| `cover-5` | Shared, forced full redraw | 440 / 6,846 | 538 / 4,732 | Failed |

For `cover-2`, repeated identical submissions accounted for 94 GDI and 153 X11 failures. The changing burst accounted for another 21 and 24. All were black. The 3 ms and 100 ms cases had none in that run. For `cover-4`, the X server reader saw 271 mixtures in the burst, 133 at 3 ms and five at 100 ms. GDI missed every one. For `cover-5` the X reader also detected two black reads at 3 ms. The final architecture keeps both observers and makes **either failure sufficient** to stop qualification.

### Waiting for the X server

Partial updates reduced the affected area but left a race with shared memory. The new [transfer wait](../crates/desktop/src/win/pet.rs) runs only when the already-loaded display driver is `winex11.drv`. It follows a successful layered-window update and completes before another one can reuse the surface. The recorded submission time stays at the return of UpdateLayeredWindowIndirect.

In Wine 10 [DwmFlush returns immediately](https://github.com/wine-mirror/wine/blob/wine-10.0/dlls/dwmapi/dwmapi_main.c#L87-L96). GdiFlush handles GDI batching. Neither establishes that the X server has consumed the shared buffer. The [read-only SPI_GETSCREENSAVEACTIVE query](https://github.com/wine-mirror/wine/blob/wine-10.0/dlls/winex11.drv/x11drv_main.c#L767-L778) calls XGetScreenSaver on the same `gdi_display` connection that issued the transfer. X11 processes those requests in order and the query needs a reply. The setting is neither changed nor used. No screen pixels, sleep or extra timer are involved. A failed query invalidates the prior drawing and returns a rendering error. Native Windows skips this workaround. Recheck the driver implementation when upgrading Wine.

Before integration, two independent window trials used that query after every update. In 7,000 immediate alternating updates the readers recognized 5,276 GDI and 4,338 X11 samples. In 3,600 full resubmissions of an unchanged image they recognized 5,048 and 4,207. Both used asynchronous shared memory. The independent trials motivated a controlled comparison with the actual renderer.

Each row below used its own display and Wine prefix. The [test](../crates/desktop/src/win/pet/tests/presentation/replay.rs) exercised the same five scenarios and all 3,500 forced updates described above. The test binary, both compiled drawings and the external observer have identical hashes across the four runs. Only the test build can switch the reply off. The distributed application has no switch to disable the wait.

| Run | Reply | GDI unknown / reads | X11 unknown / reads | Verdict |
| --- | --- | ---: | ---: | --- |
| `pair11-off` | Off | 42 / 8,555 | 24 / 6,204 | Failed |
| `pair11-share` | On | 0 / 8,451 | 0 / 6,264 | Passed |
| `pair11-share-b` | On | 0 / 8,660 | 0 / 7,101 | Passed |
| `pair11-share-c` | On | 0 / 8,185 | 0 / 6,669 | Passed |

Every control failure contained black pixels. Repeating the identical drawing yielded 36 GDI and 23 X11 failures. Immediate alternation yielded six and one. In the worst read both readers independently found 54,658 of 54,675 opaque points black. The [comparison](../scripts/qa/incident.py) rereads the CSV logs, verifies the active driver setting recorded by the renderer, rejects duplicate recordings and requires at least three independent repeats. An unidentified read by either reader fails the corrected trial.

### Copied display and complete redraws

| Run | Transfer and renderer | GDI unknown / reads | X11 unknown / reads | Verdict |
| --- | --- | ---: | ---: | --- |
| `pair11-copy` | Copied, changed rectangle | 0 / 9,266 | 0 / 7,054 | Passed |
| `pair11-sync` | Shared, synchronous, changed rectangle | 0 / 9,329 | 0 / 7,870 | Passed |
| `pair11-full` | Shared, forced full redraw | 0 / 10,640 | 0 / 8,347 | Passed |
| `pair11-copy-full` | Copied, forced full redraw | 0 / 11,248 | 270 / 8,861 | Failed |

Disabling partial redraw with the reply still on isolated a different effect. In the copied full-redraw control, X11 detected 173 mixtures in the burst, 90 with a 3 ms wait and seven at 100 ms. The display wait protects the lifetime of a shared buffer. It cannot combine separate [XPutImage requests](https://github.com/mirror/libX11/blob/master/src/PutImage.c#L866-L927) into one. The copied transfer therefore needs partial redraw as well. The distributed renderer submits a full surface on first display, after showing a hidden window, after a change in bounds, or when the previous update could not be trusted. For animation it uses the rectangle computed from the last submitted drawing.

The private display reported a core XMaxRequestSize of 65,535 four-byte words. A 384 × 384 BGRA frame alone would require 589,824 bytes. The [art regression test](../crates/desktop/src/atlas_tests.rs) now checks every ordered pair of distinct pictures at each integer DPI from 96 through 240. The repeated idle image has one identity. All 49,300 updates fit, with a maximum of 117,632 bytes including the 24-byte header. This bound applies to the checked range. It does not qualify first display, resize, arbitrary higher scaling or other servers.

## Ordinary playback

In `display9` the real clock requested and submitted 1,600 measured changes per scale. The observer recognized all 65,927 reads. At 100% it saw 1,599 changes and at 200% it saw 1,597. Absolute timing error p95 was 16.22 ms and 23.10 ms. Both met the per-clip targets. The four misses remain in the denominator.

- At 100%, Saved 52 submitted drawing 12 at 319.2 ms and drawing 13 at 322.2 ms. Only 13 was observed.
- At 200%, Turn 41 submitted drawing 6 at 391.9 ms and 7 at 402.3 ms. Saved 45 submitted drawing 16 at 714.3 ms and the reading hold at 714.7 ms. Both short-lived drawings escaped observation.
- At 200%, Turn 74 submitted the last drawing at 532.0 ms. A gap of about 105 ms between reads overlapped the end of the clip.

A second driver now [checks ordinary playback independently from X11](../scripts/qa/x11_motion.py) as well as GDI. It uses a monotonic clock in each process and brackets a shared wall clock between monotonic readings. It rejects missing calibration triplets, clock jumps and extrapolation. The first three-set rehearsal `motion8-0` failed the starting-hold check. At 200% the last observation before the Look warm-up was 45.985 ms old, exceeding the 25 ms limit. Both readers had seen a clean image. The next read followed the request by 9.677 ms. The driver now obtains a fresh acknowledgement from the X11 reader before requesting a clip. The reader acknowledges its first read regardless of content. All readings still count and the app does not wait for either reader during playback. The subsequent five-set rehearsal `motion8-1` saw all 160 expected changes with both readers. Shortened runs cannot qualify timing.

### Two readers during 600 timed plays

The ordinary playback test `motion9-copy` met every clip's display threshold on both readers. Each row covers 100 plays of Look, Turn and Saved plus separate warm-ups, reduced-motion checks and the induced stall. At both sizes the check includes every opaque point. The sample counts include all time outside measured clips, including the lead-in. There were zero unknown samples.

| Display scale | Reader | Screen reads | Submitted / expected | Visible / expected | Absolute timing error p95, ms |
| --- | --- | ---: | ---: | ---: | ---: |
| 100% | GDI | 37,105 | 1,599 / 1,600 | 1,598 / 1,600 | 13.10 |
| 100% | X11 | 48,932 | 1,599 / 1,600 | 1,598 / 1,600 | 12.00 |
| 200% | GDI | 33,947 | 1,600 / 1,600 | 1,600 / 1,600 | 12.74 |
| 200% | X11 | 45,908 | 1,600 / 1,600 | 1,600 / 1,600 | 12.87 |

The readers agreed on both misses. At 100% the last drawing of Turn 44 was submitted 621.546 ms after the request. The GDI read began at about 628 ms and X11 at 703 ms. Both finished at about 739 ms, after the clip ended at 738.035 ms. The scoring rule counts the completion time. On Turn 49, drawing 6 appeared at 306 ms and 8 at 509 ms. The app skipped 7 under delay. Both remain misses. Saved was complete on both readers at both scales. Gaps as long as 114 ms in the X11 observations limit what can be inferred between captures.

The same ordinary playback workload on asynchronous shared memory, `motion9-share`, passed before the transfer wait. At 100% GDI saw 37,679 reads and X11 saw 49,811, with absolute error p95 of 10.50 and 8.98 ms. At 200% they saw 33,549 and 44,963 reads with p95 of 14.26 and 14.57 ms. Both recognized every read and every expected change. This ordinary workload alone missed the defect that the rapid stress test reproduced.

### Ordinary playback with the wait enabled

The `motion11-share` run used the same test executable as `pair11-off` and all three corrected shared-memory trials. The hash of drawings 11 and 12 matched as well. [The comparison](../scripts/qa/incident.py) found both drawings in every affected play on both readers. Across all three gestures no read was unidentifiable, even outside the timed intervals. Neither reader reported an unexpected or out-of-order drawing. All per-clip timing and completeness targets passed.

| Scale | Reader | Reads | Submitted / expected | Observed / expected | Absolute error p95, ms |
| --- | --- | ---: | ---: | ---: | ---: |
| 100% | GDI | 37,424 | 1,600 / 1,600 | 1,600 / 1,600 | 10.13 |
| 100% | X11 | 50,006 | 1,600 / 1,600 | 1,599 / 1,600 | 8.88 |
| 200% | GDI | 32,346 | 1,600 / 1,600 | 1,600 / 1,600 | 16.43 |
| 200% | X11 | 45,311 | 1,600 / 1,600 | 1,599 / 1,600 | 15.37 |

Two X11 changes count as missed. GDI captured them within their intervals, although both observations were more than 35 ms late. The target applies to p95. All times below are relative to the start of each play.

* At 100%, Look 32 submitted drawing 2 at 103.100 ms. GDI completed its read at 166.908 ms. X11 read the same drawing from 147.301 to 171.874 ms. The clip ended at 168.335 ms. Its completion therefore missed the cutoff by 3.539 ms.
* At 200%, Saved 53 submitted drawing 14 at 497.757 ms, then drawing 15 at 503.430 ms. The 5.673 ms interval was shorter than a refresh period on a 60 Hz monitor. GDI saw 14 at 499.235 ms. X11 read drawing 13 from 406.521 to 499.765 ms and 15 from 504.399 to 506.220 ms. There is no evidence that a physical display showed 14.

### Checking the starting pose

The copied-display test `motion11-copy` failed its starting-pose check. At 100%, the last X11 observation before Turn 7 ended 27.710 ms before the request. The limit is 25 ms. The next observation ended 3.006 ms after the request. Both reads contained the expected resting pose, but the later one cannot establish the starting state in time. All 49,870 X11 reads at 100% and 43,625 at 200% matched known drawings. The timing failure still disqualifies that run.

The test now asks for a fresh observation before each clip. The X11 observer acknowledges its next read regardless of the drawing. The application test records the request and reply, then checks the age after the GDI read. If the exchange took longer than 16 ms it records another attempt before starting the clip. The [audit](../scripts/qa/x11_motion.py) checks every attempt against the X11 read number and the independent clocks. It rejects missing, expired or prematurely renewed exchanges. No captured read is removed. The 25 ms limit, the recognition rule and every playback deadline are unchanged. The distributed program does not contain this test handshake.

The full copied-display repeat `motion12-copy` passed. Both readers saw drawings 11 and 12 in order in all 37 originally affected plays, including the warm-up. Across 307 clips per size, the observers repeated 12 pre-play exchanges at 100% and 34 at 200%. The maximum age of the final exchange was 14.629 and 15.408 ms respectively. Both readers recognized every captured drawing.

| Scale | Reader | Reads | Submitted / expected | Observed / expected | Absolute error p95, ms |
| --- | --- | ---: | ---: | ---: | ---: |
| 100% | GDI | 37,713 | 1,600 / 1,600 | 1,600 / 1,600 | 10.64 |
| 100% | X11 | 50,399 | 1,600 / 1,600 | 1,598 / 1,600 | 9.40 |
| 200% | GDI | 33,560 | 1,600 / 1,600 | 1,599 / 1,600 | 14.88 |
| 200% | X11 | 44,897 | 1,600 / 1,600 | 1,600 / 1,600 | 15.30 |

The three missed observations remain in the scores. The other reader saw the requested drawing each time.

* At 100%, Turn 1 ended at 611.950 ms. X11 finished reading drawing 8 at 616.958 ms, 5.008 ms too late.
* At 100%, Turn 18 submitted 5 at 308.355 ms and 6 at 317.005 ms. X11 completed reads of 4 at 303.818 ms and 6 at 324.695 ms. GDI saw 5 at 309.014 and 316.501 ms.
* At 200%, Saved 22 submitted 13 at 398.990 ms and 14 at 402.023 ms. GDI finished reading 12 at 398.847 ms and 14 at 404.458 ms. X11 read 13 between 401.136 and 403.199 ms. The software evidence cannot guarantee that a physical monitor displayed such a short interval.

### Shared-memory repeat and short drawing intervals

The next paired experiment used one new test executable for every row below, including `motion12-share` and `motion12-copy`. The switch in the test executable disabled only the X server reply for the negative control.

| Run | Transfer and reply | GDI unknown / reads | X11 unknown / reads | Verdict |
| --- | --- | ---: | ---: | --- |
| `pair12-off` | Shared, off | 25 / 8,075 | 21 / 5,963 | Failed |
| `pair12-a` | Shared, on | 0 / 7,839 | 0 / 6,120 | Passed |
| `pair12-b` | Shared, on | 0 / 9,111 | 0 / 6,835 | Passed |
| `pair12-c` | Shared, on | 0 / 8,753 | 0 / 6,546 | Passed |
| `pair12-copy` | Copied, on | 0 / 8,837 | 0 / 6,896 | Passed |

Every unidentified read in the negative control contained black. All 37 affected plays from `display4` showed the correct ordered pair on both readers in the second shared-memory retest. The original B06 thresholds passed. The pre-play exchanges needed four renewals at 100% and 51 at 200%. The oldest final exchanges were 15.577 and 15.893 ms old respectively.

| Scale | Reader | Reads | Submitted / expected | Observed / expected | Absolute error p95, ms |
| --- | --- | ---: | ---: | ---: | ---: |
| 100% | GDI | 36,922 | 1,600 / 1,600 | 1,599 / 1,600 | 11.62 |
| 100% | X11 | 49,689 | 1,600 / 1,600 | 1,599 / 1,600 | 9.93 |
| 200% | GDI | 31,167 | 1,599 / 1,600 | 1,598 / 1,600 | 22.79 |
| 200% | X11 | 43,133 | 1,599 / 1,600 | 1,598 / 1,600 | 22.04 |

The [clock](../crates/core/src/motion.rs) needed a separate fix. Six intervals in the 600 measured plays were shorter than 16.667 ms. Four changes account for all of the misses.

* At 100%, Saved 8 submitted drawing 16 at 705.330 ms and the ending pose at 706.118 ms. Neither observer saw 16 in those 0.788 ms.
* At 200%, Saved 21 submitted 15 at 640.487 ms and 16 at 651.176 ms. GDI saw 15 and X11 missed it.
* At 200%, Turn 69 submitted 4 at 210.578 ms and 5 at 212.251 ms. X11 saw 4 and GDI missed it.
* At 200%, Saved 83 advanced from 10 to 12 at 201.786 ms. The clock had passed the entire interval for 11. Replaying it late would violate the stall rule. Both observers saw the jump. This play was outside the original set of 37.

### Avoiding a flash after a delayed submission

A drawing can finish after its scheduled interval has ended, with a second timer message already waiting. The [renderer](../crates/desktop/src/win/pet.rs) records the time of a completed update. For the same clip it waits at least 35 ms before advancing again, enough time for two nominal 60 Hz refresh intervals. This is a software timing margin. It cannot guarantee a physical refresh. The UI thread returns to its normal message loop during the wait. A new pose, reduced motion, a lock or a hide event takes priority immediately.

Each timer is scheduled against the original 100 ms grid and the earliest permitted change. A late callback still uses the elapsed time to choose the current drawing. Missed drawings stay skipped. A timer is never needed on a settled pose. The [tests](../crates/core/tests/policy.rs) cover the delayed Saved and Turn submissions, interruption, stale messages and a 350 ms stall. An added [audit](../scripts/qa/presentation.py) uses successive submission timestamps within each clip, including warm-ups. A gap under 35 ms now fails the run even if the ordinary timing percentiles pass.

The [generated test](../crates/core/tests/generated.rs) varied dispatch delay and render time independently for 10,000 sequences. It checked that a queued message could not advance the current drawing during the protected interval, late callbacks selected the correct drawing, and every sequence finished with the right pose and no active timer.

The full shared-memory test `motion13-share` used the revised timer. Both readers saw 11 followed by 12 in all 37 matched plays, with no unknown reads at either size. The shortest time between submissions within a single clip increased from 0.788 ms to 38.595 ms. At 100% all 1,316 intervals exceeded 35 ms. At 200% all 1,315 intervals did, with a minimum of 39.672 ms. These interval counts include the warm-up and the induced stall.

| Scale | Reader | Reads | Submitted / expected | Observed / expected | Absolute error p95, ms |
| --- | --- | ---: | ---: | ---: | ---: |
| 100% | GDI | 37,342 | 1,600 / 1,600 | 1,600 / 1,600 | 10.85 |
| 100% | X11 | 49,569 | 1,600 / 1,600 | 1,600 / 1,600 | 9.89 |
| 200% | GDI | 33,204 | 1,599 / 1,600 | 1,599 / 1,600 | 14.88 |
| 200% | X11 | 45,157 | 1,599 / 1,600 | 1,598 / 1,600 | 15.03 |

At 200%, Look 32 ended at 171.168 ms. GDI saw drawing 2 at 125.844 ms. X11 read 2 between 137.452 and 172.577 ms, finishing 1.409 ms after the cutoff. In Saved 85 the clock skipped 16. Both readers saw 15 followed by the ending pose, submitted at 705.373 ms. These count against the respective completion rates. The worst per-gesture timing error at p95 was 16.102 ms.

The corresponding copied-display run `motion13-copy` used the same test executable and met every clip's timing, completeness and pacing thresholds. All 37 originally affected transitions passed the same ordered-pair comparison on both readers. The shortest gaps were 37.186 ms at 100% and 38.013 ms at 200%. All 2,631 intervals including warm-up and stall checks met the 35 ms minimum. The worst per-gesture p95 was 21.542 ms.

| Scale | Reader | Reads | Submitted / expected | Observed / expected | Absolute error p95, ms |
| --- | --- | ---: | ---: | ---: | ---: |
| 100% | GDI | 36,888 | 1,600 / 1,600 | 1,600 / 1,600 | 12.96 |
| 100% | X11 | 49,185 | 1,600 / 1,600 | 1,600 / 1,600 | 11.79 |
| 200% | GDI | 31,679 | 1,599 / 1,600 | 1,599 / 1,600 | 20.33 |
| 200% | X11 | 43,727 | 1,599 / 1,600 | 1,598 / 1,600 | 20.24 |

In Turn 33 at 200% the late tick went from 6 to 8 at 505.413 ms, skipping the expired drawing 7. In Turn 85 at 200%, drawing 8 was submitted at 502.547 ms. GDI first saw it at 503.766 ms. The X11 read of 7 spanned 488.122 to 583.106 ms. The interval had already ended at 554.235 ms. The next X11 read showed the resting pose. Neither case involved an unidentified drawing.

### What the clock guarantees

The [generated test](../crates/core/tests/generated.rs) ran 10,000 sequences. Each varies the time spent drawing independently from the delay before a timer is delivered. It checks the drawing against the original 100 ms schedule after each late message. A tick 34 ms after a completed drawing must leave it unchanged.

Three [Kani checks](../crates/core/src/proofs.rs) also passed. All seven cover conditions were reached, including the Saved drawing that finished 705 ms into the clip, followed by a tick 1 ms later.

- For each timed pose and live drawing, the same timer cannot advance within 35 ms of completion, provided the hold fits the clock.
- A delayed callback selects the current drawing or the final hold. The model checks up to 65,535 elapsed slots and all phases within a slot.
- After replacing a Saved gesture, a queued message with the old timer ID cannot change the new pose. After settling, no timer remains.

These checks cannot guarantee when Windows schedules the next message or when a monitor displays the pixels. The two screen readers measure those transitions on a virtual desktop.

### Testing the fix with the revised timer

These eight stress runs used the same Windows test executable and the same artwork as both timed runs above. Each run forced 3,500 updates at 200%. The table counts all unidentified reads divided by all reads, including the stationary control. The ordinary renderer waits for the transfer on Wine X11 and updates the changed area. An observer must see both requested drawings during every alternating test.

| Run | Transfer and redraw | GDI | X11 | Result |
| --- | --- | ---: | ---: | --- |
| `pair13-off` | Shared, wait disabled | 18 / 7,095 | 26 / 5,296 | Failed |
| `pair13-a` | Shared, wait enabled | 0 / 8,604 | 0 / 6,452 | Passed |
| `pair13-b` | Shared, wait enabled | 0 / 8,239 | 0 / 5,604 | Passed |
| `pair13-c` | Shared, wait enabled | 0 / 8,061 | 0 / 5,724 | Passed |
| `pair13-copy` | Copied, changed area | 0 / 7,938 | 0 / 6,032 | Passed |
| `pair13-copy-full` | Copied, forced full redraw | 0 / 10,357 | 222 / 9,032 | Failed |
| `pair13-sync` | Shared, synchronous driver | 0 / 9,127 | 0 / 6,614 | Passed |
| `pair13-full` | Shared, forced full redraw | 0 / 10,910 | 0 / 7,838 | Passed |

All 44 faulty reads with the wait disabled contained black pixels. Of these, 34 occurred while repeatedly submitting **one identical drawing**. In the copied control each of the 222 faulty reads contained a mixture of the two drawings, including ten during 100 ms playback. GDI missed every one. The two negative controls isolate the reasons for keeping both fixes. The six corrected runs passed every check, including every read in each burst. The original 37 samples contain no color data, so we cannot assign a particular color pattern to each of those samples.

## Five display scales

Each full sweep adds 125%, 150% and 175% to the two original scales. That is 1,500 measured plays and 8,000 expected drawing changes, plus warm-ups and separate controls. Each p95 below is the **worst clip** for that reader at that scale. Each observation count is out of 1,600. The two readers watched the same submissions.

| Run | Scale | Submitted | GDI observed | X11 observed | GDI p95, ms | X11 p95, ms |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| `sweep13-share` | 100% | 1,600 | 1,599 | 1,600 | 23.053 | 22.215 |
| | 125% | 1,596 | 1,595 | 1,596 | 27.643 | 24.794 |
| | 150% | 1,600 | 1,600 | 1,600 | 26.318 | 22.927 |
| | 175% | 1,595 | 1,593 | 1,595 | **35.044** | 34.898 |
| | 200% | 1,599 | 1,599 | 1,599 | **35.179** | **39.249** |
| `sweep13-copy` | 100% | 1,599 | 1,599 | 1,599 | 21.550 | 21.782 |
| | 125% | 1,595 | 1,595 | 1,594 | 19.073 | 20.156 |
| | 150% | 1,599 | 1,599 | 1,599 | 23.771 | 23.661 |
| | 175% | 1,600 | 1,600 | 1,600 | 30.340 | 30.754 |
| | 200% | 1,599 | 1,598 | 1,598 | 23.759 | 28.628 |

The first shared-memory sweep **failed three timing limits**. All 166,508 GDI and 225,510 X11 reads were identifiable. Ten drawings expired before submission. They include Saved drawing 12 at 125% on play 86 and 175% on play 28. The app went from 11 to 13, and both readers saw that jump. Those are missed changes. In the original defect an extra, unrecognizable image appeared between 11 and 12.

In the failing 175% Saved group, 40 GDI observations were more than 35 ms late. The app had already submitted late for 30 of them. At 200% in Turn, 15 of 30 late GDI observations and 15 of 36 late X11 observations followed an already late submission. Of the other 21 late X11 observations, ten followed a sampling gap longer than 16.667 ms. A late read can have multiple causes.

The copied-display sweep met every timing and visibility limit. Both readers recognized all 394,670 reads. Eight drawings expired. X11 missed one additional change at 125% and another at 200%. GDI missed a different change at 200%. At 125% in Turn 64, three consecutive drawing slots expired during one delay.

The shared run overlapped separate launch tests on another logical CPU. The copied run excluded those trials. On the copied run the guest reported 12.1% average CPU steal time across the four selected processors. Samples overlapping the first 35 ms of each drawing slot averaged about 12% for on-time GDI observations and 38% for late submissions. Guest accounting spans the whole virtual processor. It cannot assign a delay to a particular thread. No times were rescaled or removed.

### Repeat with the same executable

The shared-memory repeat ran without a parallel launch benchmark. The observer, executable and artwork were identical to the first sweep. Both readers saw all 7,996 submitted changes. Four slots expired. The readers identified all 170,851 GDI and 231,044 X11 samples. The shortest gap between submissions was 37.544 ms. The worst clip p95 was 30.536 ms in the 150% X11 Turn test. The system reported 9.65% CPU steal time across the selected processors and no cgroup throttling.

| Earlier build | Original plays with 11 followed by 12 on both readers at 200% | Missing change |
| --- | ---: | --- |
| Shared, two scales | 37 / 37 | None |
| Copied, two scales | 37 / 37 | None |
| Shared, five scales | 37 / 37 | None, but this sweep failed three timing limits |
| Copied, five scales | 36 / 37 | Saved 39 went directly from 10 to 12 at 213.173 ms |
| Shared repeat, five scales | 36 / 37 | Saved 23 went directly from 11 to 13 at 302.906 ms |

The 37 plays include warm-up zero. In each of the two incomplete comparisons, both readers saw the same jump. Neither missing drawing was submitted. The [boundary test](../crates/core/tests/policy.rs) now exercises both delays and checks decisions on either side of the 200 and 300 ms deadlines. A drawing remains eligible up to the end of its slot. Replaying it afterwards would violate the stall rule. Both skips count against the visibility target.

## Rendering only the changed area

The earlier fix limited the portion sent to the display. The app still calculated a full bitmap on the CPU. It now uses the same rectangle for both. It decodes only the rows needed for the changed area and scales those pixels in full-image coordinates. The next draw starts from a complete bitmap after a resize, relocation, hide or failed update.

The [renderer tests](../crates/desktop/src/atlas_tests.rs) compared the retained result to an independently scaled full raster for all 52,345 ordered drawing pairs across 145 sizes. A regression skips a drawing that first changed a strip, then confirms that using the skipped image as the prior state leaves stale pixels. Using the last displayed image reconstructs all pixels and preserves both guard bytes. They also checked single pixels, edge strips, a full-width row and a full-height column, and checked that malformed rectangles never modify the bitmap. The Windows fault test verified that the first draw after an art failure covers the whole surface. [Paired timings](benchmarks.md#reusing-the-previous-drawing) show how much work this removes at each scale.

### Same build, two independent readers

The ten runs below share one Windows test executable. Each repeat uses a new display and prefix. Each includes an unchanged hold, 600 identical resubmissions and 2,900 alternating updates, including 100 changes at the ordinary 100 ms interval.

| Run | Changed rectangle | Display and wait | GDI unknown / reads | X11 unknown / reads |
| --- | --- | --- | ---: | ---: |
| `pair14-off` | Yes | Shared, wait disabled | **21 / 8,771** | **15 / 6,349** |
| `pair14-a` | Yes | Shared, wait enabled | 0 / 9,005 | 0 / 7,516 |
| `pair14-b` | Yes | Shared, wait enabled | 0 / 9,192 | 0 / 6,134 |
| `pair14-c` | Yes | Shared, wait enabled | 0 / 8,590 | 0 / 6,801 |
| `pair14-sync` | Yes | Synchronous, wait enabled | 0 / 9,253 | 0 / 8,385 |
| `pair14-full` | No | Shared, wait enabled | 0 / 11,308 | 0 / 8,534 |
| `pair14-copy` | Yes | Copied, wait enabled | 0 / 7,603 | 0 / 7,463 |
| `pair14-copy-b` | Yes | Copied, wait enabled | 0 / 8,296 | 0 / 6,988 |
| `pair14-copy-c` | Yes | Copied, wait enabled | 0 / 8,321 | 0 / 6,092 |
| `pair14-copy-full` | No | Copied, wait enabled | 0 / 11,658 | **249 / 9,107** |

The wait-disabled trial produced only black corruption. Repeated submissions of one unchanged image accounted for 20 GDI and 12 X11 failures. The remaining one and three occurred during the burst. The copied full-frame trial produced only mixed drawings, with 166 in the burst, 70 during rapid changes and 13 at normal speed. The two readers can observe the same failure. The counts cannot be added to estimate separate visible faults.

The display wait and the rectangle each address a distinct failure. Both deliberate failures still return a failing exit status. The forced full-redraw and no-reply switches exist only in the test program. The [automated comparison](../scripts/qa/incident.py) verified the same build, the same two drawings and distinct raw recordings for each control and its three repeats. All 44,763 reads on the corrected copied displays and 47,238 on the corrected shared displays matched complete images.

### Timed playback with the retained bitmap

The [row comparison](../scripts/qa/incident.py) verified that GDI and X11 each saw the 11-to-12 transition in all 37 affected plays in `motion14-share`. The same binary ran all ten stress controls above. Both readers also saw the delayed drawing in Saved 31 at 100%, where the Windows update took 68.119 ms. Drawing 16 was submitted at 702.791 ms and the reading hold at 740.958 ms. The 38.167 ms separation prevented a flash like the earlier 0.788 ms interval.

| Trial | Scale | Reader | Reads | Submitted / expected | Observed / expected | Worst clip p95, ms |
| --- | ---: | --- | ---: | ---: | ---: | ---: |
| `motion14-share` | 100% | GDI | 37,367 | 1,599 / 1,600 | 1,599 / 1,600 | 11.616 |
| | 100% | X11 | 49,824 | 1,599 / 1,600 | 1,599 / 1,600 | 9.999 |
| | 200% | GDI | 31,751 | 1,600 / 1,600 | 1,600 / 1,600 | 20.651 |
| | 200% | X11 | 43,888 | 1,600 / 1,600 | 1,599 / 1,600 | 19.115 |
| `motion14-copy` | 100% | GDI | 36,571 | 1,600 / 1,600 | 1,600 / 1,600 | 14.530 |
| | 100% | X11 | 49,292 | 1,600 / 1,600 | 1,600 / 1,600 | 12.080 |
| | 200% | GDI | 30,282 | 1,599 / 1,600 | 1,599 / 1,600 | 27.778 |
| | 200% | X11 | 40,964 | 1,599 / 1,600 | 1,598 / 1,600 | 27.708 |

All 162,830 shared-display samples matched complete drawings. Two cases account for the gaps in the table.

- At 100% in Saved 30, the app entered the renderer at 215.995 ms. The slot for drawing 11 had ended. Both readers saw 10 followed by 12. The X11 read that overlapped the delay lasted 102.120 ms.
- At 200% in Turn 96, the app submitted drawing 8 at 509.601 ms. GDI saw it at 520.338 ms. X11 read the same drawing from 550.206 to 564.074 ms. The play ended at 563.728 ms, so X11 missed the cutoff by 0.346 ms.

In the shared-display run 40 submissions exceeded the 35 ms error limit individually. Of these, 23 reached the drawing code late and 17 crossed the limit in the window update. None first crossed it while computing the new bitmap. The gate applies to the p95 for each clip at each scale. All groups met that gate.

The copied-display test found zero unidentified images in 157,109 reads. Both observers saw the same pair in all 37 affected plays, including warm-up. The timing gaps were again outside that group.

- At 200% in Saved 25, the app began preparing drawing 12 at 200.618 ms. Drawing 11 had expired. GDI saw 10 at 198.142 ms and 12 at 203.580 ms. An X11 read of drawing 10 ran from 69.769 to 206.166 ms.
- At 200% in Turn 63, drawing 8 was submitted at 508.954 ms. GDI saw it at 510.985 ms. The X11 read began at 517.634 ms and returned drawing 8 at 704.881 ms. This was after the 590.642 ms cutoff. It counts as a miss.

Of the 58 submissions more than 35 ms late in the copied run, 36 reached the drawing code late and 21 crossed the threshold in the Windows update. In Saved 70 at 200%, drawing 11 reached the renderer 34.619 ms late. Its bitmap took 0.461 ms and the update took another 12.398 ms. Both readers saw the drawing. All per-clip p95 values met the 35 ms target. The shortest interval in either run was 37.336 ms.

### Five scales with the retained bitmap

These sessions use the same instrumented Windows binary as the two 600-play retests. Each reader looks for 1,600 changes across 300 measured plays at each scale. The error columns give the worst p95 across the three clips, in milliseconds. Read counts include warm-ups. The required maximum error at p95 is 35 ms.

| Transport | Scale | GDI reads | X11 reads | Submitted | GDI seen | X11 seen | GDI error | X11 error |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Shared | 100% | 36,170 | 48,412 | 1,600 | 1,600 | 1,600 | 14.269 | 14.932 |
| Shared | 125% | 34,214 | 46,511 | 1,600 | 1,599 | 1,599 | 21.666 | 21.976 |
| Shared | 150% | 33,006 | 44,799 | 1,598 | 1,598 | 1,598 | 25.036 | 27.267 |
| Shared | 175% | 31,524 | 43,025 | 1,598 | 1,598 | 1,598 | 30.728 | 34.032 |
| Shared | 200% | 30,442 | 41,231 | 1,598 | 1,598 | 1,598 | 27.688 | 32.984 |
| Copied | 100% | 35,551 | 47,727 | 1,599 | 1,598 | 1,599 | 24.629 | 23.328 |
| Copied | 125% | 34,879 | 45,765 | 1,596 | 1,596 | 1,596 | 26.045 | 29.134 |
| Copied | 150% | 33,503 | 44,417 | 1,600 | 1,600 | 1,599 | 27.480 | 28.873 |
| Copied | 175% | 31,335 | 41,987 | 1,599 | 1,599 | 1,599 | **48.171** | **47.008** |
| Copied | 200% | 30,286 | 41,566 | 1,599 | 1,599 | 1,598 | 34.751 | **39.198** |

In `sweep14-share` both readers saw all 37 original pairs at 200%. All 389,334 reads matched a complete drawing. Each reader confirmed 7,993 of 8,000 planned changes. The lowest individual clip coverage was 99.5%. The minimum submission interval was 36.616 ms.

- At 125% in Look 85, drawing 2 was submitted at 104.090 ms. The last GDI read of 1 ended at 82.006 ms. The next read began at 167.847 ms, after the 162.300 ms cutoff. The X11 read from 99.403 to 173.546 ms returned 1. The following read returned the resting pose. Neither reader confirmed 2.
- Six scheduled drawings expired before submission. At 150% they were Turn 40 drawing 5 and Saved 77 drawing 13. At 175% they were Saved 67 drawing 12 and Turn 71 drawing 6. At 200% they were Turn 57 drawing 6 and Saved 61 drawing 14.

Of 139 individual submissions more than 35 ms late, 94 entered the renderer late, two crossed the threshold while calculating the bitmap and 43 crossed it during the Windows update. Across all 15 groups, bitmap preparation p95 was at most 0.547 ms. The highest p95 for the window update was 7.344 ms. The display reply reached 3.696 ms at p95. These percentiles describe different groups and cannot be added.

**The copied sweep failed five timing checks.** In `sweep14-copy`, GDI and X11 recognized every drawing in 387,016 reads and saw all 37 original transitions at 200%. Coverage never fell below 99.5% in any group. At 175%, Turn reached 48.171 ms in GDI and 47.008 ms in X11. Saved reached 40.275 and 39.140 ms. At 200%, X11 measured 39.198 ms for Turn. The target for each group is 35 ms.

- Seven drawings expired. At 100% it was Saved 61 drawing 16. At 125% Saved 29 skipped 13, 15 and 16 and Turn 83 skipped 6. At 175% Turn 94 and at 200% Turn 43 both skipped 6.
- GDI missed Look 79 drawing 2 at 100%. Its read ended at 220.001 ms, after the 210.366 ms cutoff. X11 missed Turn 47 drawing 4 at 150% and Turn 84 drawing 6 at 200%. In the latter case, X11 returned 5 after a read lasting 126.070 ms, then 7. GDI saw 6. The shortest interval between submissions was 36.720 ms.
- Of 231 submissions over 35 ms late, 129 were already late on entry to the renderer, two crossed the limit while preparing pixels and 100 crossed it in the window update. At 175% in Turn, these counts were 11, zero and 14. GDI saw 11 more late changes after timely submissions and X11 saw ten. Bitmap preparation took at most 0.737 ms at p95 across the 15 groups.

The host recorded 13.3% median CPU steal in the sample intervals around timely GDI observations, 38.1% around late submissions and 47.4% around expired changes. These measurements include entire sampling intervals overlapping the first 35 ms of each scheduled change. They show an association with virtual CPU contention. They cannot determine the cause of each delayed callback.

## Rechecking the preview

The latest Windows test build also includes fixes for dialog focus and diagnostic controls. Its SHA-256 is `a07b122f2c0953154aa212efed2208421249372b37e0af3f8c54499c3702898f`. Every recording in this section uses the same test executable. The packaged application uses the same renderer without instrumentation.

### Reproducing the faults with the fixes switched off

Each run starts on a fresh virtual desktop. The stationary hold is followed by 600 requests for an identical drawing, 1,800 immediate changes, 1,000 changes with a 3 ms wait and 100 changes with a 100 ms wait.

| Run | Display and change | GDI faulty / total | X11 faulty / total | Result |
| --- | --- | ---: | ---: | --- |
| `pair16-off` | Shared, display wait off | 77 / 6,689 | 96 / 6,171 | Failed |
| `pair16-a` | Shared, wait on | 0 / 8,776 | 0 / 5,520 | Passed |
| `pair16-b` | Shared, wait on | 0 / 7,348 | 0 / 5,015 | Passed |
| `pair16-c` | Shared, wait on | 0 / 8,617 | 0 / 5,745 | Passed |
| `pair16-copy-full` | Copied, forced full redraw | 0 / 10,537 | 200 / 8,757 | Failed |
| `pair16-copy` | Copied, changed rectangle | 0 / 9,005 | 0 / 6,358 | Passed |
| `pair16-copy-b` | Copied, changed rectangle | 0 / 8,727 | 0 / 7,013 | Passed |
| `pair16-copy-c` | Copied, changed rectangle | 0 / 8,662 | 0 / 6,303 | Passed |
| `pair16-sync` | Synchronous server, wait on | 0 / 9,593 | 0 / 8,322 | Passed |
| `pair16-full` | Shared, full redraw with wait | 0 / 10,784 | 0 / 8,958 | Passed |

With the wait off, 75 GDI and 87 X11 faults occurred while repeatedly submitting the same image. Every bad GDI read and 95 bad X11 reads contained black. One X11 read was mixed. The three corrected shared runs recorded 24,741 GDI and 16,280 X11 reads.

The copied full redraw produced 117 mixed X11 reads during immediate updates, 68 with a 3 ms wait and 15 with a 100 ms wait. GDI missed every one of those faults. The three corrected copied runs recorded 26,394 GDI and 19,674 X11 reads. Every read in all six corrected runs matched a complete drawing.

### Normal playback on both displays

In `motion16-share`, both readers saw all 1,600 changes at 200%, including every drawing 11 to 12 pair from the original failures. At 100% the application submitted 1,599 of 1,600 changes and both readers saw all submissions. Every one of 67,310 GDI and 91,947 X11 reads matched a complete drawing. The highest clip p95 was 26.896 ms and the shortest interval was 37.358 ms.

At 100% on Turn 12, drawing 5 was due at 200 ms. By 301.143 ms its slot had expired. GDI last saw drawing 4 at 299.978 ms and first saw 6 at 307.222 ms. X11 saw 4 at 302.043 ms and 6 at 303.955 ms. That skipped drawing counts against coverage. The lowest clip coverage was 99.833%.

In `motion16-copy`, both readers saw all 3,200 changes. All 67,961 GDI and 92,581 X11 reads matched complete drawings, with a worst clip p95 of 27.691 ms. The shortest interval was 37.349 ms. Full redraws on this same display path had produced 15 mixed images even at a 100 ms pause. The application used the changed rectangle and the normal 100 ms clock for the successful retest.

| Path | Scale | Submitted | GDI observed | X11 observed | Worst GDI p95 | Worst X11 p95 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Shared | 100% | 1,599 | 1,599 | 1,599 | 13.555 ms | 12.783 ms |
| Shared | 200% | 1,600 | 1,600 | 1,600 | 25.523 ms | 26.896 ms |
| Copied | 100% | 1,600 | 1,600 | 1,600 | 12.726 ms | 11.348 ms |
| Copied | 200% | 1,600 | 1,600 | 1,600 | 21.047 ms | 27.691 ms |

Across 1,200 plays the observers saw every one of the 6,399 submissions. The one expired drawing reduces the total from 6,400 planned changes. All 319,799 reads, including warm-ups and controls, were identifiable. In `Mirelle-37-transitions.csv` every original failed read is paired with four independent observations of the same transition, one for each reader and display combination. These timing measurements apply to the private virtual displays.

### Five-scale checks on the latest build

Runs `sweep16-share` and `sweep16-copy` each repeated the 37 original play numbers at 200%. GDI and X11 saw the complete pair in every case. These runs include 3,000 measured plays and 798,305 reads, with zero unidentified images. Both passed. Each row reports 300 plays, 1,600 expected changes and the worst p95 across Look, Turn and Saved. The limit is 35 ms for each clip on each reader.

| Display | Scale | GDI reads | X11 reads | Sent | GDI seen | X11 seen | GDI p95, ms | X11 p95, ms |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Shared | 100% | 36,001 | 48,918 | 1,600 | 1,600 | 1,600 | 16.616 | 14.553 |
| Shared | 125% | 34,989 | 46,864 | 1,600 | 1,600 | 1,600 | 17.664 | 18.211 |
| Shared | 150% | 34,326 | 46,040 | 1,600 | 1,600 | 1,600 | 15.717 | 15.435 |
| Shared | 175% | 32,848 | 44,608 | 1,600 | 1,600 | 1,600 | 23.050 | 21.368 |
| Shared | 200% | 32,545 | 43,860 | 1,600 | 1,600 | 1,600 | 22.491 | 26.452 |
| Copied | 100% | 36,678 | 49,310 | 1,600 | 1,600 | 1,600 | 13.422 | 11.142 |
| Copied | 125% | 34,856 | 46,701 | 1,599 | 1,599 | 1,599 | 21.036 | 19.374 |
| Copied | 150% | 34,110 | 45,851 | 1,600 | 1,600 | 1,600 | 16.662 | 14.299 |
| Copied | 175% | 32,400 | 43,916 | 1,598 | 1,598 | 1,598 | 20.141 | 21.243 |
| Copied | 200% | 30,753 | 42,731 | 1,599 | 1,597 | 1,598 | 30.305 | 30.017 |

The shared run delivered all 8,000 changes to both readers. The copied run reached at least 99.5% coverage in each individual group. The shortest within-clip submission intervals were 37.763 and 37.545 ms. Four scheduled changes expired on the copied path. A [regression test](../crates/core/tests/policy.rs) exercises these delays and the earlier Turn 12 gap using the measured renderer times rounded to milliseconds.

| Scale and play | Missing drawing | Clock evidence |
| --- | ---: | --- |
| 125% Saved 45 | 16 | Drawing 15 completed at 504.050 ms. Rendering resumed at 1,034.380 ms, beyond the end of the clip. Both readers saw the resting pose. |
| 175% Saved 31 | 14 | The window update for 13 returned at 445.559 ms. The next drawing began at 511.411 ms, when 15 was due. |
| 175% Saved 68 | 11 | The first timed update began at 202.047 ms. Both readers saw 10 then 12. This was a skipped step at 175%. The original 200% pair was intact. |
| 200% Turn 55 | 4 | Preparation resumed at 203.367 ms and the application submitted 5 at 205.046 ms. |

Two more submissions at 200% account for three observation misses. In Look 4 the cutoff was 194.569 ms. GDI returned drawing 2 at 194.985 ms and X11 at 198.177 ms. Both reads count as misses. In Saved 100, GDI finished reading drawing 15 at 554.764 ms and began its next read after the 705.136 ms cutoff. X11 confirmed drawing 16 at 609.059 ms.

The five missed timing criteria in `sweep14-copy` were all within target in `sweep16-copy`. The later tests ran without concurrent compilation. Average steal time across the selected virtual CPUs decreased from 13.5% to 9.5% between these two copied recordings. The renderer and limits were unchanged. These results show sensitivity to scheduling and do not establish a physical display guarantee.

## Locating the faulty points

The first run lacked the pixel information needed to explain each failure. The [GDI reader](../crates/desktop/src/win/pet/tests/presentation/replay.rs) and [independent X11 reader](../scripts/qa/x11_reader.c) now preserve point classifications for **every failed read** in the two-drawing test. They use the same in-memory sample that failed. No retry can replace it. Each record has the exact begin and end times of the failed row. No screen color or desktop image is saved.

At 200% the two compiled drawings share 54,675 opaque locations on a 384 × 384 canvas. The compact maps use the opaque points in scan order from the upper left. Each letter is followed by the number of consecutive points with that classification.

| Code | Meaning |
| --- | --- |
| A | Matches drawing 11 alone |
| B | Matches drawing 12 alone |
| C | Matches both |
| K | Matches neither and is within three levels of black on all three channels |
| X | Matches neither and is outside the black threshold |

The [audit](../scripts/qa/pair_points.py) enforces one map per failure, timing, scan length, comparison tolerance, reference consistency and the original unmatched and black counts. A map missing even one point or assigned to a different reading fails. In each scenario, `gdi-points.csv` and `x11-points.csv` correspond to `gdi.csv` and `x11.csv`. The numbers on the two clocks are independent. The desktop application contains neither observer.

### Controlled reproductions

These tests use a separate instrumented build, SHA-256 `96225675b49967abc1e32101025b87d46f0cc19107e88e9323fccdc9da9cb2f2`. They use the same compiled drawing pair as the earlier tests. Each trial sends 3,500 updates. The first two runs deliberately disabled one fix at a time.

| Test | GDI unknown / reads | X11 unknown / reads | Findings |
| --- | ---: | ---: | --- |
| `pair16-map-no-reply` | 36 / 7,289 | 23 / 5,295 | GDI saw 36 black patterns. X11 saw 22 black patterns and one mixture. |
| `pair16-map-full` | 0 / 10,619 | 254 / 8,265 | All 254 X11 failures contained parts of both drawings. |

**The observers mapped every one of the 313 failed reads.** In the shared-memory trial, 42 black reads occurred during repeated submissions of an unchanged drawing. The other 16 black reads occurred in the alternating burst. Fourteen distinct classification patterns containing black were identical on both readers. The observers can sample the same partial drawing at different times. These are counts of observations.

**Every copied-display mixture split between rows 169 and 170.** Of the 54,675 locations, 53,625 matched both drawings. In 138 reads the 45 distinguishable points above the boundary matched drawing 12 and all 1,005 below it matched drawing 11. The other 116 reads had the opposite assignment. Numbering starts at zero. There were 153 such reads in the burst, 89 with a 3 ms wait and 12 with a 100 ms wait. A 384-pixel row at four bytes per pixel occupies 1,536 bytes. A block of 170 rows takes 261,120 bytes. The next row would bring that to 262,656 bytes, over 256 KiB. This boundary is consistent with the observed full-window update arriving in pieces. The corrected path sends the changed region in one request.

These maps locate the faults reproduced in the deliberate controls. The initial 37 readings did not retain this information. Their individual pixel patterns cannot be recovered.

### Corrected repeats with point recording enabled

The same test executable and observers then repeated the workload three times on each path with both fixes enabled. The 21,000 updates produced **85,485 recognized reads and zero failed reads**. All failure-map files have headers and no data rows, as expected when the observer encounters no bad image. The observer was the same in both controls and the six corrected repeats. Its SHA-256 is `80aab091b475f2a3105233c04606f56817d18cb503b78a2e06016cbb7b450f15`.

| Run | GDI unknown / reads | X11 unknown / reads |
| --- | ---: | ---: |
| `pair16-map-share1` | 0 / 7,439 | 0 / 5,146 |
| `pair16-map-share2` | 0 / 7,989 | 0 / 6,332 |
| `pair16-map-share3` | 0 / 8,374 | 0 / 6,495 |
| `pair16-map-copy1` | 0 / 8,434 | 0 / 6,268 |
| `pair16-map-copy2` | 0 / 9,066 | 0 / 5,725 |
| `pair16-map-copy3` | 0 / 8,259 | 0 / 5,958 |

In the offline review, open **Gestures**, expand the Saved retests and choose **Where the drawings broke**. Select the disabled fix and the individual reading. The full view shows all opaque points. The detail shows the smallest box enclosing the differences between both references plus a ten-pixel margin. The legend counts each type of match. The maps show classifications from the controlled failures, never reconstructed desktop colors.

## Can the ordinary playback test still catch damage?

The [timed reader](../scripts/qa/timed_points.py) now retains the classification of every opaque point on **each failed read**. This covers failures during warm-up, between clips and outside the original pair. The observer keeps the original sample in memory until it finishes classifying its points. Taking a second capture could hide a short fault. Each point records all matching drawing IDs, black with no match, or another color with no match. It records no RGB values. A matching drawing is never inferred from the requested sequence.

A [third program](../scripts/qa/x11_control.c) on a private test display changes what is visible **after** the renderer submits it. It never supplies answers to the readers. It looks for drawings 10 and 11 using a small patch that distinguishes them from every other drawing. The readers still compare all 54,675 opaque points at 200%. Both must reject every complete read inside an exposure, and at least one such read per reader must exist. Any unexpected failed read, wrong pattern or missed exposure fails the [control](../scripts/qa/timed_control.py). A recording with an overlay can never pass the screen test.

- On the shared display the program puts black at (230, 189) and (236, 190), the two points from the first black-pixel reproduction.
- On the copied display it keeps the upper part through row 169 on drawing 12 and the lower part on drawing 11. The two parts contribute 45 and 1,005 points that distinguish the drawings. It covers the entire changing area so the underlying update cannot repair the seam early.

The first 48 ms seam test missed a complete GDI read on play 3. One read crossed the beginning. On play 4 the underlying update also repaired the first, smaller overlay while it was still present. The corrected test holds the whole changing area for one 100 ms storyboard interval. Neither the readers nor the timing of the app depend on the overlay.

### The reader must stop before the window disappears

The first long seam trial failed to start Look 96 at 200%. All 28 fresh-start attempts took longer than the 16 ms limit. The observer measured the expected seam 558 times on 36 plays. Three additional X11 reads matched a completely black screen at all 54,675 points. Black is outside the permitted colors at 54,656 of them. The test stopped before the last affected play and left a partial log. We have no window event timestamp for that run.

The test used to close the window immediately if an assertion failed. The independent X11 reader could continue looking at the empty desktop until the shell stopped it. We forced the freshness failure by delaying acknowledgements 32 ms, then recorded window events immediately before and after each read on the private display. The delay and event tracing are confined to the laboratory copies of the reader.

| Test runner in order of execution | X11 reads at 200% | Blank reads after X11 reported window removal | Both logs complete through failure |
| --- | ---: | ---: | --- |
| Original | 648 | 2 | No |
| Fixed | 699 | 0 | Yes |
| Fixed | 652 | 0 | Yes |
| Original | 333 | 1 | No |

In these four tests there were no unidentified reads before removal or crossing it. All three blank reads had the same point classification as the three extra reads in the interrupted run. This reproduces the shutdown fault. It cannot timestamp the earlier unrecorded removal.

The [fixed runner](../crates/desktop/src/win/pet/tests/presentation.rs) stops playback, waits for the readers, flushes both logs and only then propagates the assertion. It still fails on a stale start. All four forced timeouts returned 101 from the Win32 test. The new runner preserved both display scales each time. The original 16 ms X11 and 8 ms GDI freshness requirements still apply.

A later seam trial ran to completion but covered only 36 plays. The call submitting drawing 11 on play 27 returned 267.163 ms after the request. The clock skipped expired drawing 12. All 654 rejected reads matched the 36 actual exposures. This trial failed. The overlay now records its own first observation of 10 and 11 for each play, even when it misses the 230 ms trigger deadline.

### Every planted fault detected

Both observers rejected the intended image on **all 37 plays for each fault type**. The tests used separate private displays, the same Win32 test executable, the same X11 reader and the same overlay program. Each exposure began after the client observed drawing 11. The client logged all 101 Saved starts per display, including warm-up.

| Planted fault | Reader | Affected plays detected | Full reads rejected / full reads during exposure | Rejected across an edge | Unexpected rejections |
| --- | --- | ---: | ---: | ---: | ---: |
| Two black points | GDI | 37 / 37 | 270 / 270 | 10 | 0 |
| Two black points | X11 | 37 / 37 | 359 / 359 | 12 | 0 |
| Mixed page | GDI | 37 / 37 | 299 / 299 | 14 | 0 |
| Mixed page | X11 | 37 / 37 | 353 / 353 | 9 | 0 |

The controls recorded 1,326 rejected reads. All 1,281 reads wholly inside an exposure failed. The other 45 rejected reads began or ended during the change. For each of the 1,326 images the auditor computed the expected classification at all 54,675 opaque points from the compiled drawings and compared every point. Neither reader reported a fault at the unobstructed 100% scale. In both recordings the app test returned 0 and the independent screen test returned 1 as required. These numbers measure detection of deliberate damage. They are excluded from the performance results.

### A complete image can still arrive too late

The first test without an overlay used the same instrumented executable and readers as the two fault controls. Both rapid trials passed with 30,444 recognized reads. The shared display passed all 37 pairs in 155,720 timed reads. Although the copied display showed no damaged image in 156,612 timed reads, the run **failed** on Saved play 38 at 200%. The copied display met the older percentage limits, with at least 99.625% coverage per clip and a worst p95 of 28.392 ms. A percentage would have hidden this skip.

The table gives times in milliseconds from the request. The system call can return before the server finishes reading. The last column includes the reply from the X11 server.

| Drawing | Start drawing | Bitmap ready | Update returned | Reply received |
| ---: | ---: | ---: | ---: | ---: |
| 10 | 0.048 | 0.149 | 2.083 | 2.457 |
| 11 | 102.475 | 102.512 | 219.764 | 277.514 |
| 13 | 333.815 | 343.587 | 452.048 | 465.144 |
| 15 | 502.546 | 503.115 | 506.263 | 508.706 |
| 16 | 601.668 | 601.772 | 602.901 | 603.758 |
| Reading | 702.230 | 702.273 | 703.139 | 703.701 |

Drawing 11 took 37 µs to prepare, then 175.002 ms in the display path. The X11 observer also spent 71.337 ms on one read and the GDI observer spent 51.532 ms reading drawing 11. The 35 ms minimum hold after completion ran past the end of drawing 12 at 300 ms. The same thing happened to drawing 14 after 13. A [clock test](../crates/core/tests/policy.rs) reproduces both delays and checks that no expired drawing flashes by. The clock must skip expired drawings under a stall. This does not qualify the 37-play screen check.

The [screen report](../scripts/qa/x11_motion.py) now requires the affected pairs when calculating its own verdict. It records aggregate coverage separately. The [suite](../scripts/qa/saved.py) and performance checks already rejected the missed pair. When reading older records, the auditor checks that all the historical fields agree with the original observations and then enforces the stricter verdict.

### Letting the final drawing finish

The next test, `fixed16-separated`, reserved one virtual CPU for X11. The rapid tests recognized all 28,452 reads. Both readers saw the entire 11 → 12 transition on each of the 37 affected plays on each display. No unidentified images appeared in the 313,426 timed reads. **The shared display failed the separate Look check.** X11 saw 197 of 200 required changes at 200% (98.5%, minimum 99%). GDI saw all 1,600 changes across the three clips there. The copied display met the limits.

Here are all five changes that the shared X11 observer missed. The table uses the original stop time and includes the final transfer reply. A read must finish before the stop time to count.

| Clip and play | Drawing | Time from transfer completion to stop | X11 observation |
| --- | ---: | ---: | --- |
| Saved 8 | 15 | 341.935 ms | A read of 14 took 88.030 ms. The next read began 89.052 ms later and returned 16. |
| Turn 12 | 8 | 87.705 ms | A read of 8 finished 2.578 ms after the stop. |
| Look 18 | 2 | 98.015 ms | A read of 1 took 93.417 ms. No read returned 2 during this play. |
| Look 24 | 2 | 53.546 ms | A read of 1 took 110.918 ms. The next read returned the reading pose. |
| Look 77 | 2 | 76.000 ms | A read of 2 finished 7.682 ms after the stop. |

The [storyboard](plan/interaction.md) gives Look two 100 ms drawings and Turn six. Both settle on their last drawing. The app stops requesting timers as soon as that drawing is submitted. The test used to wait just 50 ms after the timer stopped and then reset the window for the next clip. That could cut the last drawing short. Saved normally disarms its timer at 800 ms, after its last drawing has already had its turn.

The test now leaves each last drawing visible for at least 100 ms after the final transfer. It also waits for the full storyboard duration and preserves the existing 50 ms post-roll after disarming. These deadlines use the application clock alone. The test never waits for a particular image to be recognized. The [audit](../scripts/qa/presentation.py) rejects a shortened interval, including in warm-ups, reduced motion and the stall check. The 35 ms p95 limit, 99% coverage requirement, minimum spacing, sampling limits and 37 individual checks are unchanged. This changes the test harness only. It leaves the app free to respond immediately to input, including interruption of any gesture.

### Starting each play with a fresh observation

The first run with the final-slot check, `fixed16-full-slot`, **failed** before Saved 49 at 200%. The two rapid runs passed on all 29,109 observations. The shared timed run completed 307 trials at 100% and 153 at 200%, counting the warm-ups, stall and reduced-motion checks. Each completed trial had a final hold above 100 ms. Both observers shut down with intact logs. All 118,480 timed observations matched known drawings. The missing trials prevent a passing result.

Of the 19 attempts to synchronize before Saved 49, only one received an X11 reply within 16 ms. That attempt took 11.127 ms. The latest GDI observation at that instant was already 55.054 ms old, exceeding the 8 ms limit. The next GDI read arrived 18.630 ms after the request for an X11 read. The longest round trip took 250.499 ms. Both observers were seeing the resting pose. The host reported delays in scheduling the virtual processors during the same period.

The [test runner](../crates/desktop/src/win/pet/tests/presentation/x11.rs) and [X11 reader](../scripts/qa/x11_motion.c) previously created two new marker files per attempt and polled their paths. They now keep two files open for the entire scale. Each attempt writes one request byte and receives one reply byte. The reply follows the very first capture after the request, before classifying its contents. Each request still has to match the reader’s sample number, the two clocks and the raw signals, including expired attempts. The 16 ms and 8 ms limits and one-second start timeout are unchanged. Neither test client asks the renderer to pause or repeat a drawing during playback.

Two five-set rehearsals tested the new signal path. The first allowed four virtual CPUs. The second kept Wine, the shared X11 server and both readers on the same virtual CPU. They used identical executables and drawings. There were 44 clip starts per rehearsal, including warm-ups, the injected stall and reduced-motion checks. Each reader saw all 160 scheduled changes in each rehearsal.

| Shared display rehearsal | Additional start attempts | Acknowledgement p95 at 100% | Acknowledgement p95 at 200% | Unidentified images |
| --- | ---: | ---: | ---: | ---: |
| Four eligible CPUs | 13 | 15.048 ms | 170.376 ms | 0 / 10,635 |
| One eligible CPU | 0 | 4.703 ms | 4.970 ms | 0 / 13,591 |

On the copied display both settings also detected the mixed page on all four affected plays in the short controls (0, 3, 4 and 5). GDI and X11 rejected 24 reads each in the first control and 31 and 38 respectively in the second. Host scheduling varies between tests. These short trials establish neither the cause of an individual delay nor a timing pass. We selected a single virtual CPU for the next full test. All screen quality rules are identical.

### Rechecking every transition

The `fixed16-channel` test used the same virtual CPU for the app, server and readers after the rehearsals above. The Win32 test executable has SHA-256 `35b87e421c12ee9438cc7eb068bc859bbd0d84e37dcec18a944b14df955d7198`. The preview uses the same renderer without the recording code. Two rapid trials first forced 3,500 updates each. All 16,571 shared-display reads and 17,352 copied-display reads matched a complete drawing.

In ordinary playback, each row below covers 100 measured plays of each of Look, Turn and Saved. Each reader saw exactly 1,600 of 1,600 planned changes in every row. Read counts include warm-ups, the stall test and reduced motion. The timing columns give the largest absolute-error p95 across the three measured clips. The limit is 35 ms.

| Display | Scale | GDI reads | X11 reads | GDI p95 | X11 p95 | Unidentified |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Shared | 100% | 42,803 | 54,543 | 6.671 ms | 5.373 ms | 0 |
| Shared | 200% | 39,438 | 50,868 | 7.514 ms | 5.984 ms | 0 |
| Copied | 100% | 43,505 | 55,430 | 6.252 ms | 4.756 ms | 0 |
| Copied | 200% | 38,560 | 50,483 | 8.365 ms | 7.386 ms | 0 |

The shortest submission interval was 37.334 ms. The shortest final hold was 100.086 ms. Five extra attempts were needed to establish fresh starting observations across 1,228 clip starts. No clip was restarted. Both readers confirmed each of the original 37 transitions on both paths, including warm-up. The [incident comparison](../scripts/qa/incident.py) pairs each historical row with the four sets of new observation times in `Mirelle-37-transitions.csv`. The [budget audit](../scripts/qa/budgets.py) recomputed 198 passing checks from the four rapid and ordinary recordings.

### Checking both readers on the same build

Two additional trials used the same test program, observers, display settings, timing and artwork as the two-scale retest. A separate client planted damage during drawing 11 on the same 37 plays at 200%. The app finished normally. The screen check failed on both displays, as required. Both readers detected the damage on every affected play, including warm-up.

| Planted damage | Reader | Plays detected | Reads entirely during the exposure | Rejected reads crossing an edge | Total rejected |
| --- | --- | ---: | ---: | ---: | ---: |
| Two black points, shared | GDI | 37 / 37 | 352 | 4 | 356 |
| Two black points, shared | X11 | 37 / 37 | 373 | 8 | 381 |
| Mixed drawing, copied | GDI | 37 / 37 | 342 | 0 | 342 |
| Mixed drawing, copied | X11 | 37 / 37 | 362 | 3 | 365 |

All 1,429 reads wholly inside the exposures failed. Each play had at least three such reads per reader. The 15 rejected reads crossing an edge count separately. Each of the 1,444 rejected images matched the planted pattern across all 54,675 opaque points. No unexpected failures were present outside the exposures. The [control checker](../scripts/qa/timed_control.py) rejects an exposure without at least one complete read by each observer, an accepted complete image during the fault or any unexplained rejection. The [review builder](../scripts/qa/review.py) checks both readers’ raw observation digests against the corresponding retest to keep all four comparisons tied to the displayed results.

### Switching off one fix at a time

The same executable ran another eight trials using the [five stress scenarios](#stress-test-of-the-win32-renderer) with 3,500 forced updates per trial. Each ran on a fresh Wine desktop with four eligible virtual CPUs so the two readers and the renderer could run concurrently. These tests use the actual renderer and no planted damage.

| Trial | Single change to the renderer | GDI faulty / total | X11 faulty / total |
| --- | --- | ---: | ---: |
| `causal16-off` | Disabled display wait | 43 / 6,750 | 30 / 4,710 |
| `causal16-share1` | Both fixes on | 0 / 7,425 | 0 / 4,768 |
| `causal16-share2` | Both fixes on | 0 / 8,147 | 0 / 5,106 |
| `causal16-share3` | Both fixes on | 0 / 7,989 | 0 / 6,150 |
| `causal16-full` | Forced full redraws | 0 / 13,853 | 354 / 8,797 |
| `causal16-copy1` | Both fixes on | 0 / 9,740 | 0 / 5,616 |
| `causal16-copy2` | Both fixes on | 0 / 6,877 | 0 / 4,485 |
| `causal16-copy3` | Both fixes on | 0 / 6,186 | 0 / 4,913 |

With the wait disabled, all 73 bad reads contained black pixels. During repeated submissions of the same drawing GDI caught 35 and X11 caught 20. The other eight GDI and ten X11 failures came from the immediate alternation. The observers independently recorded 18 identical black patterns. The GDI assertion rejected all 43 faulty reads and the X11 process exited with an error. After restoring the wait, the three shared-display runs identified all 39,585 reads.

With full redraws, GDI saw no damage. X11 recorded 211 mixed images in the immediate burst, 130 with a 3 ms wait and 13 at 100 ms. Every mixture split in the same place. Of the 1,050 changing points, 45 on rows 164–169 matched one drawing and 1,005 on rows 170–242 matched the other. The top matched drawing 11 in 190 reads and drawing 12 in 164. With partial redraws restored, all 37,817 reads were clean. Both display paths need their respective fix.

The [point audit](../scripts/qa/pair_points.py) matched all 427 failing control reads to point records. The Saved section of the offline review lets you choose any of them and inspect the full image and a magnified view of the change. The original 37 incidents have timestamps only. The 427 maps belong to these reproductions.

### Repeating at five scales

The `fixed16-five` tests used the same executable, artwork, two readers and single virtual CPU as `fixed16-channel`. Each reader observed the transition on all 37 affected plays at 200% on both displays. The additional rapid tests forced another 7,000 updates. All 35,882 rapid reads identified a complete drawing.

Each timed display test included 1,500 measured plays at 100%, 125%, 150%, 175% and 200%. Both readers saw every submitted change. The table includes every expired slot in the number planned. The last column is the worst per-clip absolute error p95 across both readers.

| Trial | Identified reads | Submitted / planned | Shortest gap | Shortest final hold | Worst p95 |
| --- | ---: | ---: | ---: | ---: | ---: |
| Shared | 462,067 / 462,067 | 8,000 / 8,000 | 36.936 ms | 100.062 ms | 7.850 ms |
| Copied | 463,915 / 463,915 | 7,999 / 8,000 | 37.060 ms | 100.072 ms | 8.540 ms |
| Shared repeat | 463,945 / 463,945 | 7,998 / 8,000 | 44.606 ms | 100.061 ms | 8.361 ms |
| Copied repeat | 462,179 / 462,179 | 8,000 / 8,000 | 36.870 ms | 100.060 ms | 8.108 ms |

**One drawing expired at 125%.** In Saved play 7 on the copied display, drawing 13 finished at 301.096 ms. GDI went from 375.423 to 539.273 ms between reads. X11 went from 376.734 to 539.506 ms. Both still saw drawing 13 when sampling resumed. Drawing 14 was due from 400 to 500 ms. Rendering next began at 539.896 ms. The app skipped 14, finished drawing 15 at 540.364 ms and completed 16 and the reading pose at 601.826 and 700.350 ms. GDI first saw 15 at 544.865 ms and X11 at 543.277 ms. This puts Saved at 799 of 800 planned changes in that group, or 99.875%.

Between the 462.022 and 562.046 ms host samples, the selected virtual CPU reported 16 ticks of steal time, equivalent to 160 ms, with no cgroup throttling. The counters can update in batches. This is consistent with the simultaneous gaps. They cannot establish which thread was delayed. The [clock regression](../crates/core/tests/policy.rs) replays the recorded delay for all 1,000 possible microsecond offsets within a millisecond. It requires the expired drawing to be skipped and the next change to stay on the original schedule. The offline audit verifies the exact times against both readers, the submissions and the host samples.

**Two drawings expired at 150%.** The repeat, `fixed16-confirm`, ran in new desktops. On the shared display Saved play 99 completed drawing 14 at 400.441 ms. The next render started at 752.103 ms. The slots for drawings 15 and 16 ended at 600 and 700 ms. GDI last saw 14 at 539.505 ms and X11 at 696.446 ms. The reading pose finished at 757.106 ms. GDI saw it at 757.991 ms and X11 at 758.681 ms. Both saw 798 of the planned 800 Saved changes at this scale, or 99.75%. The guest reported 330 ms of steal time between 397.607 and 797.731 ms and no cgroup throttling.

The second [clock test](../crates/core/tests/policy.rs) replays the delayed callback for all 1,000 offsets. It verifies that drawing 16 is still due at 699 ms and that a jump to 752 ms goes directly to the reading pose. Further ticks settle the clock without submitting the reading pose again. The [offline viewer test](../scripts/qa/check_review.py) feeds both sets of delays to the Saved playback controls and checks each selected drawing against the image the viewer displays.

The repeat confirmed all 37 affected transitions on both displays. Both readers also identified all 35,808 reads during another 7,000 forced updates. The first sweep needed six new starting observations and the repeat needed twelve. Both sweeps met all 318 numeric checks each. Expired drawings remain in the coverage denominator even when the limit is met.

### Combined result on the corrected renderer

`Mirelle-renderer-summary.csv` in the [evidence archive](#reproduce-on-an-isolated-linux-test-desktop) lists 24 measured display and scale combinations and 12 rapid tests on the same executable. There were 7,200 measured plays in total. GDI and X11 each saw 38,397 of the 38,400 planned changes. All 42,000 forced updates used the same pair of drawings. Across all corrected runs GDI recorded 1,096,769 reads and X11 recorded 1,313,982. Every read matched a complete drawing. The two readers observe the same display. Count each attempted change once.

The rapid tests with one fix removed and the deliberate fault tests are separate. They show what the checks detect when the error returns. All 37 rows in `Mirelle-37-transitions.csv` come from the original failed run. Their four sets of retest times come from the two-scale comparison.

### Replaying each late callback

The first engineering run recorded a clean two-scale screen test and then failed in the outer shell script. The file changed while Bash was reading it, leaving an unmatched quote in the stream. The screen audit was rerun independently. It verified 407,259 readings and 6,398 of 6,400 changes, including all 37 affected pairs on both paths. The two omissions at 200% were Saved play 91 on the shared display and play 80 on the copied display. Rendering resumed after 715.403 ms and 200.375 ms respectively. The interrupted script does not count as a successful engineering run. Subsequent runs use a fixed copy of the driver and compare it with the source at exit.

The five-scale screen test in `suite16-all` identified all 906,670 timed and 36,127 rapid reads. Both observers saw all 15,997 submissions and all 37 affected pairs on both displays. Three of 16,000 changes expired. The renderer resumed on Turn plays 65 and 76 at 150% after 303.197 and 420.364 ms on the shared display. On the copied display it resumed at 519.810 ms on Turn play 17 at 175%. All three pauses affected both readers. The slowest per-clip p95 timing error was 14.791 ms against the 35 ms limit.

The [clock tests](../crates/core/tests/policy.rs) check the last millisecond of an expired drawing and the first callback after a pause. The [screen audit](../scripts/qa/presentation.py) also rejects early jumps in warm-up and measured playback. A one-millisecond allowance covers the phase difference between a millisecond player clock and a microsecond recorder. The visibility count still includes each omitted drawing in its denominator.

The animation archive includes `expired-drawings.csv`. Each row identifies a play with one or more expired drawings. The steps give the renderer start, completion and position in the clip. The Python audit checks every row against the raw recordings. To replay those inputs through the player, use `python3 audit/expires16.py` from the extracted archive. This compiles the included player with Rust 2024 and tries all 1,000 clock offsets. It also tests a premature jump that must fail. The offsets are possible alignments of the two clocks. They do not add new screen observations.

### Recovering before playback and observing the final hold

In the first exact RGB trial the shared display passed all 37 affected transitions. The copied run stopped **before** Turn play 66 at 200%. The last two GDI reads of the reading pose had a 1,008.726 ms gap. The X11 gap was 1,026.664 ms. The calibrated gaps overlapped for 1,006.536 ms. The request for a starting X11 observation returned after 1,044.938 ms. The runner allowed 15 seconds for that reply but aborted the entire setup after one second, before it could renew the stale reading.

The [runner](../crates/desktop/src/win/pet/tests/presentation.rs) now uses a single 15-second deadline across both readers and all attempts to start that clip. A GDI read must still be at most 8 ms old. The X11 request must still be at most 16 ms old. The test keeps expired attempts and all their readings. Playback begins only after both conditions hold. No time is added to the animation itself.

An isolated X11 reader then delayed four replies by at least 1,050 ms. All four handshakes recovered. The independent screen audit still **failed** because the final X11 read ended 5.015 ms before the last clip ended. A 25 ms grace period could not guarantee coverage when a reader was delayed. The [X11 reader](../scripts/qa/x11_motion.c) and GDI now take one more complete observation after the stop signal while the window is still present. The audit checks its timestamp and drawing separately. A late observation can never restore a missed change to the measured clip.

The repeated test with both fixes delayed the first and tenth acknowledgements at 100% and 200% by 1,051.976 to 1,061.091 ms. It also delayed both final X11 reads by 60 ms. The final observations began 86.942 and 91.093 ms after stop on X11 and 97.110 and 102.234 ms after stop on GDI. All four showed the correct reading pose. Both observers saw all 128 scheduled changes and identified all 10,740 reads. This short test verifies recovery and coverage only.

### A submitted drawing that both readers finished too late

The next two-scale exact run, `exact16-slow`, **failed timing**. It had 340,900 clean reads and both readers saw all 37 affected transitions on both paths. At 200% on the shared display, Turn's p95 error was 42.860 ms on GDI and 48.685 ms on X11. Saved reached 35.428 ms on X11. All exceeded the 35 ms budget. The copied display passed its timing checks.

In Turn play 7 the last update completed 552.128 ms after the request. Playback stopped at 671.230 ms. GDI began reading drawing 8 at 552.227 ms but finished at 674.817 ms. X11 began at 610.591 ms and finished at 699.581 ms. Both readers identified the correct drawing. Neither had a complete observation before the deadline. The result counts it as a miss. Nine other drawings in this run expired before submission.

New two-reader runs record each missed submission with the clip, play, drawing and the first subsequent observation relative to stop. A single missed submission now fails a clean test even when the 99% coverage and timing thresholds are met. The [regressions](../scripts/qa/test_presentation.py) use both late completion times and check warm-up as well as measured playback.

The lab shared a virtual machine with other jobs. Over a 57.888-second interval during copied playback the selected virtual CPU registered 40.55% steal time, when the hypervisor was running other work. A different CPU registered 2.07%. This interval was recorded after the shared trial. It cannot establish the scheduling conditions during Turn 7. The follow-up kept the same playback executable and display readers on the less occupied CPU and recorded scheduling there. No latency is adjusted for scheduling.

### Repeating exact color checks at two scales

The rerun `exact16-pilot` kept the executable, readers, artwork and 35 ms limit from `exact16-slow`. It used virtual CPU 4. Its counters recorded 13.82% steal time over the whole 1,000.916 s campaign. Neither the measurements nor the limits were adjusted. All 206 checks passed. The 1,200 measured plays, their warm-ups and the separate rapid updates produced 396,030 exact matches and zero unrecognized reads. The smallest gap between submissions was 36.694 ms.

| Display | GDI timed reads | X11 timed reads | Rapid reads | Changes seen by each reader | Worst GDI / X11 p95, ms | Saved pairs at 200% |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Shared | 76,816 | 98,813 | 17,211 | 3,195 / 3,200 | 23.608 / 21.477 | 37 / 37 |
| Copied | 80,376 | 104,273 | 18,541 | 3,200 / 3,200 | 8.664 / 8.583 | 37 / 37 |

Both readers saw every submitted drawing. The five expired drawings were Saved 16 on play 98 at 100%, and Turn 6 on play 31, Saved 15 on play 44, Turn 4 on play 78 and Saved 16 on play 90 at 200%. The fewest changes seen in any clip at any scale was 598 of 600. The two 200% Saved omissions were later in the clip than drawing 12.

The clock replay checks those omissions independently. The recorder and player each use one monotonic time origin per process. Recording the request precedes starting the clip. The player chooses a drawing before the recorder logs entry into the renderer. Those bounds constrain the clock alignment. Using only the 601 shared-display plays with every drawing present narrowed 1,000 candidate microsecond offsets to 110. The actual player reproduced all five interrupted sequences at **every one** of those 110 offsets.

The closest case was Saved 98. The recorder logged 699,881 µs when the renderer resumed. A 700 ms player deadline can look earlier on a recorder with a different clock origin. Including an extra microsecond of uncertainty at both ends left 111 possible offsets. Even the earliest possible resumption in that set was at 700 ms on the player clock. A planted early jump that fails for only one of three possible offsets must fail the audit.

Four deliberate-damage tests covered warm-up and plays 3 and 4. Both readers detected each planted black region, mixed drawing and single-level blue change. There were 300 complete readings of damage and one partial exposure. All were rejected.

### Exact color at five scales

The recording `exact16-full` checked Look, Turn and Saved at 100%, 125%, 150%, 175% and 200%. Both paths used the exact red, green and blue values for every opaque point. The test included 3,000 measured plays plus warm-ups, reduced motion, forced delays and 7,000 rapid submissions. All 338 numeric checks passed. Twenty explicitly test that each reader saw every submission, including those during warm-up.

| Display | GDI timed reads | X11 timed reads | Rapid reads | Changes seen by each reader | Worst GDI / X11 p95, ms | Shortest gap, ms |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Shared | 201,229 | 253,923 | 18,434 | 7,997 / 8,000 | 12.468 / 10.782 | 36.995 |
| Copied | 197,663 | 250,645 | 18,575 | 7,997 / 8,000 | 20.642 / 17.432 | 37.126 |

The [row export](../scripts/qa/exact_rgb.py) matches the 37 earlier failures to their repeated plays. Look and Saved had full coverage. The lowest per-clip coverage was 598 of 600 Turn changes. The counts include these six expired Turn drawings in the denominator.

| Display | Scale | Play | Expired drawings | Rendering resumed, ms |
| --- | ---: | ---: | --- | ---: |
| Shared | 175% | 49 | 6 | 422.864 |
| Shared | 175% | 74 | 6 | 400.984 |
| Shared | 200% | 6 | 4 | 213.875 |
| Copied | 100% | 32 | 7 | 580.209 |
| Copied | 200% | 24 | 5 and 6 | 406.686 |

On copied play 24, rendering drawing 4 began at 129.987 ms and completed at 349.618 ms. The next call began at 406.686 ms, when drawing 7 was due. The player replayed all five interruptions at each of 1,000 clock offsets. The independent check using complete plays allowed 117 common offsets on the shared display and 111 on the copied display.

### How long did drawing 12 take to appear?

The 37 pairs give 148 measurements across two displays and two observers. Both observers recognized the two adjacent drawings in every case. On three plays, both finished reading drawing 12 more than 35 ms after its scheduled time. The other 142 measurements were within 35 ms. The performance target applies to the 95th percentile for each full clip group. The individual outliers still matter.

| Display and play | Render began | Update returned | Display wait ended | GDI read ended | X11 read ended |
| --- | ---: | ---: | ---: | ---: | ---: |
| Shared 26 | 217.180 | 227.300 | 241.507 | 243.012 | 245.418 |
| Shared 93 | 246.901 | 247.241 | 247.463 | 252.191 | 248.766 |
| Copied 89 | 205.578 | 242.901 | 293.507 | 357.588 | 334.698 |

Times are milliseconds from the request. Drawing 12 was due at 200 ms. On play 93 the renderer started 46.901 ms late. It then completed in 0.562 ms. On play 89 the GDI observer finished reading 11 at 234.842 ms and began its next read at 251.409 ms. That read took 106.179 ms. The simultaneous X11 read took 43.493 ms. Both overlapped the application's display wait. The 122.746 ms gap between GDI observations includes the read itself. It cannot measure how long drawing 11 remained on screen. The evidence archive includes the underlying times in `Mirelle-transition-time.csv`.

### Confirming exact detection on all 37 plays

Four tests repeated the original play numbers, including warm-up, with known damage. Both observers caught the correct fault on all 37 plays in each test. Each row counts reads taken entirely inside the exposure. The last column counts additional reads that overlapped either boundary. The totals count observations of the same test from two readers.

| Planted fault | Display | GDI complete reads rejected | X11 complete reads rejected | Boundary reads rejected |
| --- | --- | ---: | ---: | ---: |
| Two black points | Shared | 244 | 535 | 10 |
| Mixed drawings | Copied | 248 | 529 | 8 |
| One blue level in one pixel | Shared | 251 | 535 | 11 |
| One blue level in one pixel | Copied | 252 | 521 | 13 |

The observers rejected all 3,115 complete readings and 42 boundary readings. A single changed blue level at local position (196, 282) was enough to fail the recording. This point is opaque and stationary. Checking only the pixels that normally move would miss the fault. Each damaged run had to fail its ordinary screen check before it could count as successful detection.

### Rehearsing the standalone Windows reader

The [standalone reader](../crates/desktop/src/win/pet/tests/presentation.rs) used to allow a difference of three per channel when the X11 observer was absent. This would have accepted the one-level fault. The same constant now controls both modes and the recorded tolerance. The [audit](../scripts/qa/presentation.py) requires the zero value, the display source, timing records and a complete read of every submitted drawing. The test records the active Wine driver separately. Trying the Wine data in the native Windows check failed as required.

In `solo16-full` the standalone observer read the rapid tests 10,643 times and normal playback 201,812 times. Every reading matched. It observed every one of the 37 affected transitions at 200%, including play zero. It saw 7,998 submissions out of 8,000 planned changes. All 97 playback and 10 rapid checks passed.

| Scale | Seen and submitted | Worst per-clip p95, ms | Shortest submission interval, ms | Shortest final hold, ms |
| --- | ---: | ---: | ---: | ---: |
| 100% | 1,600 | 12.756 | 36.664 | 100.058 |
| 125% | 1,600 | 9.951 | 36.807 | 100.069 |
| 150% | 1,599 | 11.729 | 36.769 | 100.088 |
| 175% | 1,600 | 11.123 | 37.009 | 100.114 |
| 200% | 1,599 | 8.981 | 36.753 | 100.092 |

On Saved play 38 at 150% the last read before the stall ended at 97.752 ms. The next began at 208.503 ms and rendering resumed at 210.542 ms. Drawing 11 expired at 200 ms. On Turn play 98 at 200%, the gap between successive read completions was 196.032 ms. Drawing 7 expired at 500 ms and the next call began at 515.421 ms. The clock replay checked both at all 1,000 submillisecond offsets. Each matched every offset consistent with the 1,513 complete plays. The archive includes the raw timing in `standalone/expired.csv`.

A second full trial, `solo16-rest`, ran the same test executable with two eligible processors. No fuzzing, codec benchmark or build competed with it. **All 8,000 planned changes were submitted and observed** at the five scales. Saved 38 at 150% and Turn 98 at 200% both included the previously expired drawing. The rapid observer recorded 9,201 reads. Timed playback added 193,523. Every read matched, including the 37 original pairs. The worst clip p95 was 12.822 ms. The minimum submission interval was 36.576 ms and the minimum final hold was 100.079 ms. All 107 checks passed in each trial.

The archive stores a separate `Mirelle-standalone.csv` and `standalone.json` in each folder under `standalone/`. Compare the two sessions using the play number. The [two-reader trials](#exact-color-at-five-scales) still provide the independent X11 observation. These runs all used Wine on a private virtual display.

### Checking the artwork inside the portable ZIP

The [packaging test](../scripts/pack/artwork.py) rebuilt the drawing data independently from all nineteen 384 × 384 BGRA reference images exported by the screen test. The six 200% recordings produced the same data. Each block appeared exactly once in a loaded, read-only section of the executable inside the portable ZIP. The development MSIX contained the same executable.

| Checked item | Bytes | SHA-256 |
| --- | ---: | --- |
| All 19 reference images | 11,206,656 | `3eb09cea18f046d57be18ef1cd2f3e7ad95f6846b3735096c9a64a64db3ca826` |
| Drawing strips | 458,624 | `13919fd654f84d253108bd963f3e5b926e2d60b7bc47f5219d8d2e334a930942` |
| Frame index | 175,104 | `504aec337b78d182cb9a11655bbae92f3925b0b8fd91bdfdc5bb2d25571197bc` |
| Earlier reader | 1,617,920 | `255e64432751509af4719f897f44665a32b88bb596f971676810c44ac754ee34` |
| Current reader | 1,631,232 | `00dfd84fb5769d40f49093970605267e814524bbe671acf4dc227a37a3e38548` |
| Current portable ZIP | 4,453,006 | `94b0356169a60e185c11ec173955b4d597cb577656609f199b94c664c24dc521` |

The check rejected a one-byte change in drawing 11 and a one-byte change in the index for drawing 12 on separate in-memory copies of the reader. The [automated tests](../scripts/pack/test_artwork.py) also reject swapped frames, changed alpha, a second executable, incomplete images and appended data outside the loaded section. Packaging now requires the generated artwork to match the reader. This identifies the pixels shipped in the ZIP. The display observations above still come from the instrumented build.

To verify the current ZIP without launching it, extract `Mirelle-animation-evidence.zip`. From its top-level folder, run `python3 audit/artwork.py /path/to/Mirelle-0.1.0-win64.zip .` with Python 3.11 or newer. It compares the archive, reader, pixel data, two affected drawings and index to `Mirelle-artwork.json`.

## From a completed job to the Saved gesture

Two [Win32 application tests](../crates/desktop/src/win/app/tests/animation.rs) also exercised the handler that connects broker messages to the result window and timer. The first sent a stale result, the current result, then a duplicate. The stale result left the work pose in place. The current result started Saved once. The duplicate retained the same timer. While the window processed its normal messages, it submitted drawings 11 and 12 in order, kept focus on **Done** and returned to reading. Reduced motion showed the same result text with no timer. Pressing **Done** during the clip retired the result. A late timer message could not revive it.

The other test delivered a success message for a cancelled job and another after a storage failure. Neither started Saved. Cancellation restored the edit pose. The low-space message kept the attention pose and the draft. **Back** returned to editing with the same file.

Both tests passed together under Wine 10. The test build with these two additional cases has SHA-256 `493c3cc59d9246699a1a5538e592c1b1de1dcaa4ccb78232ab45328eba5f435f`. They use in-memory replies and real Win32 controls. Their observations are of the application's submissions. The independent pixel checks above examine the display. Real publication is verified separately in the [broker and worker suites](verification.md).

### Watching the result window at 200%

The [result test](../crates/desktop/src/win/app/tests/animation/result_window.rs) runs the Win32 message pump and delivers a controlled completion to the same handler that receives a successful job. Each play starts with a new draft, a working state and an obsolete message. The current completion starts the gesture. An immediate duplicate must keep the same timer. Done must stay visible, enabled and focused while every drawing appears. The test dismisses the result, sends an expired timer message and checks that the reader stays at rest. It uses synthetic replies to cover timing and focus independently of file publication.

The first attempt failed before the gesture. The test executable lacked the desktop's per-monitor DPI manifest. Wine stretched the 96 DPI picture to 200%. At 51,906 of 54,675 opaque points the doubled picture matched none of the native 192 DPI poses. All 75 reads failed. The [resource builder](../crates/resources.rs) now includes the manifest in the test host too. The driver checks the exact manifest bytes before launching. The distributed reader already had the manifest.

The second attempt exposed a separate gap in the redraw check. A shaped window can produce multiple XDamage rectangles for one change. Saving the last part lost the rest of the region. The [server observer](../scripts/qa/x11_notice.c) now saves every part in order. The [audit](../scripts/qa/notice_records.py) computes the union and requires every pixel that differs between the two reference drawings to fall inside it. A test removes one interior pixel while preserving the outer bounds and requires rejection.

| 200% display | Completions | Changed images | Exact screen reads | Redraw rectangles | Fewest reads per new drawing | Drawing 11 median / p95, ms |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Shared memory | 101 | 909 | 23,937 | 67,850 | 6 | 100 / 102 |
| Copied images | 101 | 909 | 24,080 | 67,850 | 4 | 100 / 102 |

Both traces used test executable SHA-256 `5f2255c9726d63a304f2c313c30fcdfe32f40e1ba7304c7622c871aa86caa5d5`. All 48,017 reads matched exactly. The polling and event traces each recorded Work, all seven Saved drawings and the return to Read in sequence for every play. Every one of the original 37 play numbers had at least one observation of 11 and 12 on **each** display. The timing columns use the 100 measured plays per display. Sample checks also cover the warm-up. The [offline verifier](../scripts/qa/result_records.py) requires all three process exits, the specific passing test, all handshake markers, a processing record for each read and the original reference digest.

### Repeating the result window test with the current renderer

The latest [result window run](../scripts/qa/result_window.py) repeated all 101 completions per path at 200% on the same test program (SHA-256 `dc24e8c38c69b3de301340408e27878ec9e1e0e9f9d58a1b74233e04727f50cd`). It used the same reference bytes as the exact color test. Both paths showed all 37 affected pairs. The server saw 1,818 changes and the independent polling client compared all 48,881 observations. No mismatch occurred. Done kept keyboard focus through 1,818 checks up to and including the final animation submissions.

| Display | Exact observations | Redraw rectangles | Minimum observations per drawing | Minimum for 11 or 12 on the affected plays | Drawing 11 median / p95, ms |
| --- | ---: | ---: | ---: | ---: | ---: |
| Shared | 24,435 | 67,850 | 11 | 20 | 100 / 102 |
| Copied | 24,446 | 67,850 | 8 | 19 | 100 / 101 |

The [row comparison](../scripts/qa/result_pairs.py) joins each play with its original CSV row in `Mirelle-result-window.csv`. The completion message was synthetic. The test ran the application’s actual controls and timer. Separate worker tests verify saved files.

## Checking the packaged reader during a drag

An independent [OLE client](../scripts/qa/ole_drag.c) offered the synthetic cover PDF to the reader extracted from the portable ZIP. Every drag ended in cancellation. The test exercised the public drop target, the Look animation, return to reading, the menu and stored motion settings. The main Saved tests above exercise the application's renderer in its test executable.

The first polling-only series failed in one of ten configurations. On the copied display at 175%, drag 10 showed the initial Look drawing and then the reading pose. A screen read lasted from 202.690 to 291.516 ms and the next lasted from 303.265 to 490.048 ms. The latter returned the first drawing. The next observation already showed the reading pose. The trace had 12,263 recognized images and one missing change. A complete repeat with unchanged executables saw the second drawing 47 times during drag 10. The first run had no record of updates between reads.

The [additional observer](../scripts/qa/x11_notice.c) now listens for XDamage notifications from the disposable display server. It records the time and bounds of each redraw and checks the pixels independently. Every drawing must appear in its own drag on both readers. An extra or missing update fails. The archive also checks that the rectangle includes every changed pixel.

Two controlled tests demonstrate why the event log matters. Both failed the ordinary polling check on drag 10. In one test, a completed read of the first drawing was held until 523.837 ms. A second observer saw the server update to drawing 2 at 198.348 ms and finished reading those pixels at 200.918 ms. In the other, the client cancelled just 29 ms after acceptance. The server had only two updates, the first Look drawing and the return to reading. The original missing observation cannot distinguish those histories.

### Repeating with both observation methods

The updated test ran the unmodified preview on ten fresh desktops. Its 30 launches covered 1,090 drags, including ten warm-ups and 40 drags after each motion setting change. The polling observer identified all 145,367 screen readings. The event observer saw and verified the expected image after all 3,230 server updates. A separate check used the complete reference sheets to verify that every redraw rectangle included every changed pixel. Each process returned zero.

The 1,000 measured normal drags had median intervals of 99 or 100 ms between the first and second Look updates. The shortest interval was 37 ms and the longest was 232 ms. The largest session p95 deviation from the intended 100 ms was 29 ms. The longest gap between completed polling reads was 306.571 ms on the shared display at 150%. The event history and the complete polling sequence both passed there. These timings measure Wine and Xvfb, including scheduling pauses.

`Mirelle-packaged-hover.csv` gives the per-session observations. `packaged-history` in the animation archive contains the earlier failure, the repeat, the event pilot and the deliberate faults. The audit reconstructs the observation sequence for each drag separately. The Windows trial still needs a real Explorer drag and external observation of presentation.

### Keeping capture independent of image checking

In a subsequent portable build, the polling client missed the first Look drawing on drag 97 at 200% and lacked a complete read after cancellation on the second restored-motion drag at 175%. Both runs used copied images. In the first case the server showed the first drawing from 231.943 to 307.943 ms after the drag began. In the second case a 150.798 ms read ended after the settling interval. The server observer recorded all 323 expected changes in each run. Both polling checks failed.

The [capture client](../scripts/qa/x11_hover.c) now starts reads against a 4 ms schedule and uses an independent thread to identify each image. Up to 64 pictures can wait. The [queue audit](../scripts/qa/read_queue.py) checks every capture and processing timestamp, the exact indices and the reuse of each slot. It rejects dropped, overwritten or out-of-order samples. A slow screen read can still delay the next capture. The requirement to observe each state remains in force.

With classification deliberately blocked for 160 ms on the first Look, the second drawing was captured before classification resumed in both ordinary and restored motion. All 2,944 readings were checked. At most 40 awaited completion. On the original two configurations the updated client then verified 14,672 and 14,708 readings, respectively. All 646 changes appeared in both types of observations. The unmodified reader SHA-256 for this comparison was `8ec0c727200d0568ec1492a7f2e6f7778839b3c91fbbb7f38dabfaae2955247a`.

The next portable build completed the entire matrix again. The 30 starts covered the default, reduced and restored settings on both displays at 100%, 125%, 150%, 175% and 200%. All 1,090 drags ended in cancellation. Both observers saw all 3,230 changes, including the return to reading. All 147,200 screen samples matched the artwork. The largest group p95 error for the first Look hold was 14 ms. The server rectangles covered every changed pixel. The executable had SHA-256 `00dfd84fb5769d40f49093970605267e814524bbe671acf4dc227a37a3e38548`. This exercise covers Look in the unmodified archive. The separate result-window test covers Saved.

## When the display benchmark overlaps another job

A later five-scale recording failed. The shared display had zero unidentified images in 357,206 reads, but the renderer submitted only 7,945 of 8,000 scheduled changes. GDI missed two submissions and X11 missed four. The highest group p95 error was 78.049 ms. At 200% both observers saw 10 followed by 12 on Saved play 39. That leaves only 36 of the 37 required transitions in this run.

Play 39 began at 19:08:26.394 UTC. The next render after 10 began at 245.650 ms, after the 100–200 ms slot for 11. The call for 12 completed at 363.286 ms. The following render began at 400.714 ms, after 13 had expired. A GDI read spanned 57.35–343.86 ms. X11 continued to report 10 during that period. An unrelated benchmark had entered its build phase at 19:08:26.004 UTC. Its first image session began at 19:08:27.108 UTC. These overlaps cannot establish the cause of a particular delay.

On the copied display both readers saw each of the 37 required pairs and identified all 404,971 reads. The run still failed. One X11 reading on Saved play 80 at 200% started at 107.354 ms and finished at 222.113 ms. It saw 12 after a previous reading of 10. GDI saw 11 in a single 107.279–214.092 ms reading. The app submitted 11 at 104.722 ms and 12 at 215.918 ms. X11 missed a submitted drawing and its highest group p95 was 41.938 ms.

CPU counters cover the last 900 seconds of that run. The two assigned virtual processors reported 20.20% and 20.87% steal time over this interval. A separate processor reported 0.86%. There were zero cgroup throttling events. Across the 98.362 ms sample interval containing most of the long read, both assigned CPUs registered ten 10 ms ticks of steal time. Counters can update in batches. These measurements describe the test host and cannot isolate the entire delay.

The [clock regression](../crates/core/tests/policy.rs) replays the shared display delays at all 1,000 microsecond offsets. It also verifies that normal callbacks show 11 and 12 and that a stale timer cannot disturb the next play. The application skips expired slots as required for stalls. The [independent screen gate](../scripts/qa/saved.py) still rejects a skipped 11 or 12 on any of the 37 plays. It rejects even one unidentified reading elsewhere.

The [benchmark driver](../scripts/qa/benchmark.py) now serializes the timing jobs across working copies. The display group can run on a selected quiet processor. [Tests](../scripts/qa/test_benchmark.py) check that the second process waits before beginning and that an aborted trial releases the lock. No results are averaged across attempts.

## Rechecking every scheduled drawing

After the timing jobs were separated, one virtual processor ran the test, the display and both observers. The shared and copied paths recorded 3.64% and 3.16% CPU steal during timed playback. Neither had a throttled period. No time was subtracted. Both observers saw all 16,000 measured changes in the prescribed order. The shortest interval between consecutive submissions within a timed clip was 36.769 ms.

| Display | Scale | GDI observations | X11 observations | Changes seen by both | Worst clip p95 error |
| --- | ---: | ---: | ---: | ---: | ---: |
| Shared | 100% | 43,763 | 56,392 | 1,600 | 6.140 ms |
| Shared | 125% | 43,133 | 54,383 | 1,600 | 6.342 ms |
| Shared | 150% | 42,480 | 52,199 | 1,600 | 6.561 ms |
| Shared | 175% | 41,168 | 49,813 | 1,600 | 6.864 ms |
| Shared | 200% | 40,346 | 49,244 | 1,600 | 6.888 ms |
| Copied | 100% | 43,853 | 56,526 | 1,600 | 6.150 ms |
| Copied | 125% | 43,205 | 54,415 | 1,600 | 6.426 ms |
| Copied | 150% | 42,361 | 51,987 | 1,600 | 6.436 ms |
| Copied | 175% | 41,417 | 50,029 | 1,600 | 6.692 ms |
| Copied | 200% | 40,349 | 49,239 | 1,600 | 6.814 ms |

The 946,302 normal readings and 38,294 stress readings all matched the compiled artwork exactly. Each timed row covers 100 measured plays of Look, Turn and Saved. The observation counts include warm-ups and the separate checks for reduced motion and a blocked timer. The timing column is the highest per-clip 95th percentile of the absolute error across both observers. All times use completion of the screen read.

The [complete playback check](../scripts/qa/complete_plays.py) also examined each clip in isolation, including its warm-up. A read beginning before a request or ending at or after that play's stop cannot establish a visible drawing for that clip. All 3,030 ordinary plays had the entire sequence on each reader, including 160 additional changes in warm-ups. Every one of the 16,160 changes had at least five qualifying GDI observations and six X11 observations. For drawings 11 and 12 on the 37 affected plays at 200%, the minima were 15 and 20. See `Mirelle-complete-plays.csv` for individual counts and times.

| Previous failure | Submit 11 | Last GDI 11 → first 12 | Last X11 11 → first 12 | Submit 12 |
| --- | ---: | ---: | ---: | ---: |
| Shared, play 39 | 100.510 ms | 199.258 → 204.008 ms | 199.786 → 203.601 ms | 200.602 ms |
| Copied, play 80 | 101.123 ms | 200.542 → 205.566 ms | 198.660 → 202.536 ms | 201.143 ms |

These are new measurements relative to the start of each play. Submission time and read completion time describe different events. The result establishes that both readers observed the transition. It cannot tell when the physical display refreshed.

### Did the observers still catch damage?

A separate client put faults into each of the original 37 plays, including warm-up, in four fresh recordings. Both readers rejected every planted fault in all four recordings, including a change of one blue level at (196, 282), a pixel whose original color is the same in all 19 drawings. Each recorded mismatch also had to match the expected pixel positions and fall within the exposure interval.

| Deliberate fault at 200% | Complete GDI reads rejected | Complete X11 reads rejected | Extra rejected reads spanning an edge |
| --- | ---: | ---: | ---: |
| Two black points, shared | 336 | 745 | 10 |
| Upper part from 12 and lower part from 11, copied | 343 | 729 | 5 |
| One blue level, shared | 336 | 724 | 10 |
| One blue level, copied | 335 | 752 | 11 |

All 4,300 reads taken wholly during the planted faults failed the image check. A further 36 reads overlapped the start or end of a fault and contained the expected damage. Each reader completed at least six full observations per affected play in each trial. The [control audit](../scripts/qa/timed_control.py) kept the four failing image verdicts separate from the clean recordings. The entire check was then recomputed from disk.

### Disabling each fix on the current build

The [multicore test](../scripts/qa/renderer_controls.py) used three logical processors, the same test executable as the five-scale recording and a fresh private display per trial. Each trial requested 3,500 updates. Every read had to match the exact RGB values at 54,675 opaque pixels. The test required each control to reproduce its specific fault. The [pixel audit](../scripts/qa/pair_points.py) checked the affected positions in every rejected image.

| Display | Renderer | GDI faults / reads | X11 faults / reads |
| --- | --- | ---: | ---: |
| Shared | Server wait disabled | 47 / 7,669 | 33 / 6,171 |
| Shared | Corrected, trial 1 | 0 / 8,614 | 0 / 7,042 |
| Shared | Corrected, trial 2 | 0 / 7,923 | 0 / 6,636 |
| Shared | Corrected, trial 3 | 0 / 8,729 | 0 / 7,449 |
| Copied | Full redraw forced | 0 / 11,021 | 352 / 9,626 |
| Copied | Corrected, trial 1 | 0 / 8,447 | 0 / 7,036 |
| Copied | Corrected, trial 2 | 0 / 8,016 | 0 / 6,603 |
| Copied | Corrected, trial 3 | 0 / 9,428 | 0 / 7,169 |

Without the wait, both readers found black pixels. The largest black region affected 54,669 opaque points. With full redraws on the copied display, X11 saw mixtures that GDI missed entirely. Either reader can fail a trial. With both fixes restored, all 93,092 reads matched exactly across 21,000 updates. The original fault logs remain separate. The raw records, settings and independent checker are in the animation evidence alongside `Mirelle-renderer-controls.csv`.

To repeat the controlled comparison, run the following commands with at least two processors available.

```bash
python3 scripts/qa/renderer_controls.py target/renderer-controls --wine
python3 scripts/qa/renderer_controls.py target/renderer-controls --audit
```

### Normal playback on three processors

The same executable, reference images and observers then ran at 100% and 200% on the three processors used for the fault tests. Both readers saw each of the 6,400 measured changes, including every one of the 37 affected pairs at 200% on both displays. No observation was unidentified. All 206 numeric checks passed. The per-play results are in `Mirelle-multicore-plays.csv`.

| Display | Timed readings | Rapid readings | Worst clip p95 error |
| --- | ---: | ---: | ---: |
| Shared | 173,050 | 15,197 | 18.550 ms |
| Copied | 171,638 | 15,655 | 21.154 ms |

The minimum interval between submissions within a timed clip was 36.772 ms. Both paths had zero throttled periods during normal playback. The selected processors reported 7.94% and 8.13% CPU steal respectively.

## Reproduce on an isolated Linux test desktop

The [Saved regression](../scripts/qa/saved.py) runs on a fresh display for each test. It uses both GDI and X11. `bash scripts/qa/check.sh --cross` checks 3,500 forced updates on each display path. Adding `--extended` also runs 100 measured plays per clip at 100%, 125%, 150%, 175% and 200%. On each path, the last observation of drawing 11 must immediately precede the first observation of 12 in all 37 original Saved plays at 200%. A skip or a missed observation fails that check even when total coverage exceeds 99%. Any unidentified read also fails, including during warm-up. The [list of affected plays](../scripts/qa/incident.py) is checked against the original recording when reconstructing the incident.

The extended check also plants three kinds of faults across four separate trials on all 37 affected plays. Both readers must reject them. To run all five scales and all deliberate faults directly, use `python3 scripts/qa/saved.py target/saved-controls --wine --all-scales --controls 100 --one-level`. Confirm the saved results with `python3 scripts/qa/saved.py target/saved-controls --audit --all-scales --controls 100 --one-level`. The combined result requires matching test programs, screen readers and compiled drawings. For development only, `--controls 4` tests deliberate faults on just plays 0, 3 and 4.

Run the regression alone with five scales, then recompute the result from disk, using

```bash
python3 scripts/qa/saved.py target/saved-five --wine --all-scales
python3 scripts/qa/saved.py target/saved-five --audit --all-scales
```

The first command writes `saved.json` with the result for every affected play and saves both sets of raw observations. The second command recalculates the trial and compares every field. Use a new directory for each recording. For a shorter test replace `--all-scales` with `--timed` in both commands.

Separately, require that each reader catches the deliberate faults at the original 37 play numbers. A successful control must have a failed screen verdict.

```bash
python3 scripts/qa/timed_control.py target/black-points --wine --transport shared
python3 scripts/qa/timed_control.py target/black-points --audit
python3 scripts/qa/timed_control.py target/mixed-page --wine --transport copied
python3 scripts/qa/timed_control.py target/mixed-page --audit
```

Use the [build environment](engineering.md), 64-bit Wine 10, Xvfb, a C11 compiler and libX11. The commands below create new result directories. Keep failed directories intact. Inspect `codes.txt`, `runner.log`, `x11.log`, the transport configuration, the original CSV files and the generated summaries. `reference.bgra` contains only compiled artwork. No screen image is stored by either observer.

```bash
python3 scripts/qa/presentation.py target/present --wine --enforce
python3 scripts/qa/x11_motion.py target/present-copy --wine --transport copied
python3 scripts/qa/x11_motion.py target/present-shared --wine --transport shared
python3 scripts/qa/x11_motion.py target/scales-shared --wine --transport shared --all-scales
python3 scripts/qa/x11_motion.py target/scales-copy --wine --transport copied --all-scales
python3 scripts/qa/replay.py target/replay-copy --wine --transport copied
python3 scripts/qa/replay.py target/replay-copy-b --wine --transport copied
python3 scripts/qa/replay.py target/replay-copy-c --wine --transport copied
python3 scripts/qa/replay.py target/replay-sync --wine --transport synchronous
python3 scripts/qa/replay.py target/replay-shared --wine --transport shared
python3 scripts/qa/replay.py target/replay-shared-b --wine --transport shared
python3 scripts/qa/replay.py target/replay-shared-c --wine --transport shared
# Negative control. A reproduced fault must return a failing status.
python3 scripts/qa/replay.py target/no-reply --wine --transport shared --no-reply
python3 scripts/qa/replay.py target/control-copy --wine --transport copied --full-redraw
python3 scripts/qa/replay.py target/control-shared --wine --transport shared --full-redraw
```

To verify the two deliberately failing controls and every subsequent repeat from the recordings, run

```bash
python3 scripts/qa/pair_points.py --out target/point-maps.json \
  --shared target/no-reply target/replay-shared target/replay-shared-b target/replay-shared-c \
  --copied target/control-copy target/replay-copy target/replay-copy-b target/replay-copy-c
```

The two controls used for this comparison must exit with failures and retain their readings. A complete GDI rejection returns test status 101 after all five scenarios. The [replay driver](../scripts/qa/replay.py) saves the failed `replay.json` before returning an error. It verifies the failed assertion total, every scenario count and the independent X11 status against the raw readings. A different panic or failure to finish cannot establish that the fault was reproduced. The comparison checks the observed defect in each control and fails on any fault in the six corrected runs. The [offline review](engineering.md#offline-guide-verification) accepts the same eight directories in this order.

To reproduce the row comparison, extract the animation evidence and use `python3 audit/verify.py` in that folder. To compare a fresh experiment with the original recording, run the following from the source kit. Use a single build for all tests. The controls must reproduce black pixels on the shared display and a mixed drawing on the copied display. Both observers must recognize every sample in each of the six corrected runs.

```bash
python3 scripts/qa/incident.py --original /path/to/display4 \
  --retest target/present-shared --copied-retest target/present-copy --out target/comparison \
  --stress target/no-reply target/replay-shared target/replay-shared-b target/replay-shared-c \
  --redraw target/control-copy target/replay-copy target/replay-copy-b target/replay-copy-c
```

The optional `--copied-retest` requires matching test binaries, reference images and original CSV rows. The six additional columns beginning with `copy_` use the copied run's clock. The two-scale comparison is available as `Mirelle-37-transitions.csv` in `Mirelle-animation-history.zip`. For the latest five-scale run, see `Mirelle-exact-color.csv` and `Mirelle-transition-time.csv` in `Mirelle-animation-evidence.zip`. The guide shows each original transition and both sets of observer readings.

For Windows, use `scripts\qa\windows.ps1 -MeasurePresentation` on a disposable, unobstructed test desktop. It runs the GDI observer at five drawing scales from 100% through 200% in 25-point increments and runs the forced pair at 200%. Repeat on the target hardware with an independent display capture. Native compositor behavior, variable refresh, occlusion and actual display scanout remain unverified.
