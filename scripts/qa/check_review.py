"""Run the optional offline guide checks in headless Chromium with Playwright."""
import argparse
import csv
import hashlib
import json
from pathlib import Path
import shutil
from zipfile import ZipFile

from playwright.sync_api import sync_playwright, expect

from cases import records

AXE_4111 = "7dbfabdfc6062936d79c873ddbb5f811a1219fca3928bd8cc9dd81f1e65f4720"


def playback_timing(page):
    """Exercise the 35 ms guard and both recorded pauses on the Saved controls."""
    trace = page.evaluate("""() => {
        const now = Object.getOwnPropertyDescriptor(performance, 'now');
        const request = window.requestAnimationFrame, cancel = window.cancelAnimationFrame;
        const play = document.querySelector('#play');
        const track = document.querySelector('#track');
        let ms = 0, id = 0;
        const queued = new Map();
        const actual = [];
        try {
            document.querySelectorAll('#clips button')[4].click();
            Object.defineProperty(performance, 'now', {configurable:true, value:() => ms});
            window.requestAnimationFrame = fn => { queued.set(++id, fn); return id; };
            window.cancelAnimationFrame = n => queued.delete(n);
            const poses = JSON.parse(document.getElementById('data').textContent).poses[4].images;
            // The second and third schedules use the observed completion
            // offsets in Saved 7 at 125% and Saved 99 at 150%.
            for (const times of [
                [0, 192, 201, 226, 227, 577, 699, 703, 734, 800],
                [0, 100.702, 200.284, 301.096, 540.364, 601.826, 700.350, 800],
                [0, 100.604, 201.886, 301.951, 400.441, 757.106, 799, 800]
            ]) {
                const start = ms, frames = [];
                play.click();
                for (const t of times) {
                    if (queued.size !== 1) throw new Error('Expected one animation callback');
                    const [[token, fn]] = queued;
                    queued.delete(token);
                    ms = start + t;
                    fn(ms);
                    const frame = Number(track.querySelector('[aria-pressed=true]').textContent);
                    if (document.getElementById('pose').src !== poses[frame-1])
                        throw new Error('The selected frame and visible drawing disagree');
                    frames.push(frame);
                }
                if (queued.size || play.textContent !== 'Play once') throw new Error('Did not settle');
                actual.push(frames);
            }
            play.click();
            track.querySelector('button').click();
            if (queued.size || play.textContent !== 'Play once') throw new Error('Manual step left a timer');
            return actual;
        } finally {
            if (now) Object.defineProperty(performance, 'now', now);
            else delete performance.now;
            window.requestAnimationFrame = request;
            window.cancelAnimationFrame = cancel;
        }
    }""")
    assert trace == [[1, 2, 2, 2, 3, 6, 7, 7, 8, 8],
                     [1, 2, 3, 4, 6, 7, 8, 8],
                     [1, 2, 3, 4, 5, 8, 8, 8]], trace


def check_point_maps(page, data, shot):
    """Read the actual canvases back. Compare every position and every failure."""
    field = page.locator
    assert field("#point-maps").is_visible() == (data is not None)
    if data is None:
        return
    assert field("#point-key dt").all_inner_texts() == [
        "Drawing 11 only", "Drawing 12 only", "Both drawings", "Black", "Other unmatched"]
    for n in (data["corrected"], len(data["observations"])):
        assert f"{n:,}" in field("#points-verdict").inner_text()
    checked = []
    for path in ("shared", "copied"):
        page.select_option("#point-path", path)
        expected = [i for i, r in enumerate(data["observations"]) if r["path"] == path]
        assert field("#point-read option").count() == len(expected) > 0
        assert int(field("#point-read").input_value()) in expected
        shot("points-" + path, "#point-maps")
        original = field("#point-read").input_value()
        image = field("#point-whole").evaluate("el => el.toDataURL()")
        choices = field("#point-modes button")
        assert choices.all_text_contents() == ["Fault map", "Drawing 11", "Drawing 12"]
        for mode in (1, 2):
            choices.nth(mode).press("Enter")
            assert choices.nth(mode).get_attribute("aria-pressed") == "true"
            assert field("#point-fault").is_hidden() and field("#point-reference").is_visible()
            assert f"frame {mode + 1} of 8" in field("#point-reference").inner_text()
            assert field("#point-caption").inner_text() == f"Source drawing {mode + 10}"
            page.evaluate("""async ([mode, [x, y, w, h]]) => {
              const el = id => document.getElementById(id);
              const img = new Image();
              img.src = JSON.parse(el("data").textContent).poses.find(p => p.name === "saved").images[mode];
              await img.decode();
              const surface = document.createElement("canvas");
              surface.width = surface.height = 384;
              const ref = surface.getContext("2d");
              ref.drawImage(img, 0, 0);
              for (const [id, x0, y0, width, height] of [
                   ["point-whole",0,0,384,384], ["point-detail",x,y,w,h]]) {
                const expected = ref.getImageData(x0,y0,width,height).data;
                const shown = el(id).getContext("2d").getImageData(0,0,width,height).data;
                if (!expected.every((v,i) => shown[i] === v)) throw Error("Wrong reference for " + id);
              }
            }""", [mode, data["focus"]])
            if path == "copied":
                shot(f"drawing-{10 + mode}", "#point-maps")
        choices.first.press("Space")
        assert field("#point-read").input_value() == original
        assert field("#point-whole").evaluate("el => el.toDataURL()") == image
        assert field("#point-fault").is_visible() and field("#point-reference").is_hidden()
        # Decode the visible palette and recover the spans from the painted
        # positions. A correct caption alone is insufficient.
        rows = page.evaluate(r"""([focus, mask]) => {
          const el = id => document.getElementById(id);
          const key = [...document.querySelectorAll("#point-key span")].map(e => {
            const [r,g,b] = getComputedStyle(e).backgroundColor.match(/\d+/g).map(Number);
            return r*65536+g*256+b;
          });
          const [x,y,w,h] = focus;
          const selector = el("point-read");
          const chosen = selector.value;
          const full = el("point-whole").getContext("2d"), zoom = el("point-detail").getContext("2d");
          const codes = new Map(key.map((k,i)=>[k, "ABCKX"[i]]));
          const items = [];
          if (key.length !== 5 || codes.size !== 5) throw Error("Indistinct legend");
          if (full.canvas.width !== 384 || full.canvas.height !== 384 ||
            zoom.canvas.width !== w || zoom.canvas.height !== h) throw Error("Wrong map size");
          for (const option of selector.options) {
            selector.value = option.value;
            selector.dispatchEvent(new Event("change"));
            const all = full.getImageData(0,0,384,384).data;
            const part = zoom.getImageData(0,0,w,h).data;
            let run = "", prev = "", length = 0, j = 0;
            for (let i=0; i<384*384; i++) {
              const p = 4*i;
              if (i === mask[j]) j++;
              const active = j%2 !== 0;
              if (all[p+3] !== (active ? 255 : 0)) throw Error("Point outside expected area");
              if (active) {
                const code = codes.get(all[p]*65536+all[p+1]*256+all[p+2]);
                if (!code) throw Error("Unknown point color");
                if (code !== prev && length) {run += prev + length; length = 0;}
                prev = code;
                length++;
              }
            }
            for (let iy=0; iy<h; iy++) for (let ix=0; ix<w*4; ix++) {
              if (part[iy*w*4+ix] !== all[((y+iy)*384+x)*4+ix]) throw Error("Detail changed");
            }
            const values = [...document.querySelectorAll("#point-key dd")].map(e => +e.textContent.replaceAll(",",""));
            items.push([+option.value,run+prev+length,values,el("point-interval").textContent]);
          }
          selector.value = chosen;
          selector.dispatchEvent(new Event("change"));
          return items;
        }""", [data["focus"], data["spans"]])
        assert [r[0] for r in rows] == expected
        from pair_points import decode
        for index, runs, counts, message in rows:
            observation = data["observations"][index]
            assert runs == observation["runs"]
            points = decode(runs, data["opaque"])
            assert counts == [points.count(n) for n in b"ABCKX"]
            assert f"{observation['reader'].upper()} read {observation['read']:,} " in message
            checked.append(index)
    assert sorted(checked) == list(range(len(data["observations"])))
    print(f"Both reference drawings and all {len(checked)} controlled failures matched the maps and zooms")


def guide(folder, packages, out, browser, axe):
    if not __debug__:
        raise RuntimeError("Enable assertions")
    source = folder / "Mirelle-0.1.1-review.html"
    zip_hash = hashlib.sha256((packages / "Mirelle-0.1.1-win64.zip").read_bytes()).hexdigest()
    page = browser.new_page(viewport={"width": 1380, "height": 880}, accept_downloads=True, offline=True)
    issues, checks = [], {}
    out.mkdir(exist_ok=False, parents=True)
    page.on("pageerror", lambda error: issues.append(str(error)))
    page.on("request", lambda r: issues.append("external request") if not r.url.startswith("data:") else None)
    page.on("console", lambda event: issues.append(event.text[:100]) if event.type == "error" else None)
    page.set_default_timeout(10000)
    page.set_content(source.read_text(encoding="utf-8"), wait_until="load")
    field = page.locator
    expect(field("footer code")).to_have_text(zip_hash)
    assert page.evaluate('JSON.parse(document.getElementById("data").textContent).tests') == records()
    assert page.evaluate("""() => Array.from(document.querySelectorAll('[id]'), n=>n.id)
                            .every((id,i,list)=>list.indexOf(id)===i)""")
    assert page.evaluate("""() => Array.from(document.querySelectorAll('a[href^="#"]'))
                            .every(a=>document.getElementById(a.hash.slice(1)))""")
    if axe:
        if hashlib.sha256(axe.read_bytes()).hexdigest() != AXE_4111:
            raise ValueError("Use the pinned axe-core 4.11.1 axe.min.js file")
        page.add_script_tag(content=axe.read_text(encoding="utf-8"))

    def audit(name):
        if axe:
            result = page.evaluate("""async () => {
                const a = await axe.run(document, {runOnly: {type: 'tag', values:
                    ['wcag2a','wcag2aa','wcag21a','wcag21aa','wcag22aa','best-practice']}});
                return {passed:a.passes.length, incomplete:a.incomplete.map(r=>r.id),
                    violations:a.violations.map(row=>({id:row.id, nodes:row.nodes.map(
                        n=>({target:n.target, reason:n.failureSummary}))}))};
            }""")
            checks[name] = result
            print(name, "axe rule groups", result["passed"], "passed,", len(result["violations"]), "failed")

    def shot(name, anchor=None):
        if anchor:
            field(anchor).evaluate("e=>e.scrollIntoView({block:'start'})")
        page.screenshot(path=out / f"{name}.png", animations="disabled")

    def fit():
        assert page.evaluate("document.documentElement.scrollWidth-window.innerWidth") <= 1
        over = page.evaluate("""[...document.querySelectorAll('button,a,summary,.row,select,main,.wrap,.stage,.plottext,.hero,.viewer,.playback-counts')]
                            .filter(el=>el.offsetWidth && (el.getBoundingClientRect().right>window.innerWidth+1 ||
                                el.getBoundingClientRect().left < -1) && !el.classList.contains('skip'))
                            .map(x=>[x.className,x.textContent.slice(0,15),x.getBoundingClientRect().right])""")
        assert not over, over

    def click(selector):
        field(selector).click()

    shot("desktop")
    audit("desktop")
    for width in [1600, 1140, 990, 881, 820, 720, 681, 630, 540, 414, 390, 360, 320]:
        page.set_viewport_size({"width": width, "height": 855})
        fit()
        if width in [390, 720]:
            shot("mobile" + str(width))
        if width == 320:
            audit("compact")
    print("No horizontal overflow at 13 viewport widths")
    page.set_viewport_size({"width": 1340, "height": 940})
    shot("gallery", "#screens")
    shots = field("#screen option").count()
    assert shots == 21
    for index in range(shots):
        page.select_option("#screen", str(index))
        assert field("#capture").evaluate("el=>el.decode().then(()=>el.naturalWidth)") > 144
        assert field("#screen-title").inner_text()
        fit()
    click("#forward")
    assert field("#screen").input_value() == "0"
    click("#previous")
    assert field("#screen").input_value() == str(shots - 1)
    click("#enlarge")
    assert field("dialog").is_visible()
    audit("enlarged")
    page.keyboard.press("Escape")
    assert not field("dialog").is_visible()
    shot("gestures", "#motion")
    lengths = []
    for index in range(6):
        field("#clips button").nth(index).click()
        n = field("#track button").count()
        lengths.append(n)
        for j in range(n):
            if n > 1:
                field("#track button").nth(j).click()
            assert field("#pose").evaluate("el=>el.decode().then(()=>el.naturalWidth)") == 384
        if n > 1:
            click("#play")
            expect(field("#play")).to_have_text("Play once")
            assert field("#frame").inner_text().startswith(f"Frame {n} / ")
        else:
            assert field("#play").is_disabled()
    assert lengths == [1, 2, 6, 1, 8, 1]
    playback_timing(page)
    field("#clips button").nth(4).click()
    click("#play")
    expect(field("#play")).to_have_text("Stop")
    click("#play")
    expect(field("#play")).to_have_text("Play once")
    page.emulate_media(reduced_motion="reduce")
    expect(field("#still")).to_be_disabled()
    assert field("#track").is_hidden() and field("#play").is_disabled()
    expect(field("#frame")).to_contain_text("Frame 8")
    page.emulate_media(reduced_motion="no-preference")
    expect(field("#still")).to_be_enabled()
    click("#still")
    assert field("#play").is_disabled()
    click("#still")
    print("21 screens, 19 drawings, playback and reduced motion passed")
    embedded = json.loads(field("#data").text_content())
    incident = embedded.get("incident")
    chart = embedded["chart"]
    if incident:
        assert len(incident["reads"]) == field("#read-number option").count() == 37
        paired = "copied" in incident
        headline = "both retests" if paired else "the retest"
        assert field("#retest-title").inner_text() == "All 37 affected transitions passed " + headline
        field("#saved-link").press("Enter")
        expect(field("#incident summary")).to_be_focused()
        assert field("#incident").evaluate("el => el.open")
        artwork = incident["embedded"]
        assert artwork["package_sha256"] == zip_hash
        assert artwork["frames"] == 19 and artwork["frame_bytes"] == 384 * 384 * 4
        expect(field("#package-art")).to_contain_text("All 19 drawings")
        with ZipFile(packages / "Mirelle-0.1.1-win64.zip") as archive:
            reader = archive.read("Mirelle-0.1.1-win64/Mirelle.exe")
        assert hashlib.sha256(reader).hexdigest() == artwork["reader_sha256"]
        for section in ("strips", "index"):
            block = artwork[section]
            start, size = block["offset"], block["bytes"]
            assert 0 < start < start + size <= len(reader)
            assert hashlib.sha256(reader[start:start + size]).hexdigest() == block["sha256"]
        if "stress" in incident:
            assert artwork["saved_11_12_sha256"] == incident["stress"]["pair_sha256"]
        assert field("#retest-summary").is_visible() == paired
        assert field("#fault-check").is_visible() == ("detection" in incident)
        assert field("#read-mode").is_visible() == bool(incident.get("exact"))
        if incident.get("exact"):
            assert field("#read-mode").input_value() == "exact"
            assert f'{incident["exact"]["clean_reads"]:,} ordinary' in field("#retest-summary").inner_text()
        if "detection" in incident:
            groups = incident["detection"]
            count = sum(v["inside"] for path in groups.values() for reader in path.values() for v in reader.values())
            assert f"{count:,} complete views" in field("#fault-check").inner_text()
        windows = incident.get("windows")
        assert field("#result-window").is_visible() == bool(windows)
        if windows:
            assert windows["original_sha256"] == incident["initial_sha256"]
            assert windows["references"] == artwork["reference_sha256"]
            assert f'{windows["exact_screen_reads"]:,} screen reads' in field("#window-summary").inner_text()
            assert windows["changes"] == 1818 and field("#window-rows tr").count() == 2
            for i, path in enumerate(("shared", "copied")):
                values = windows["displays"][path]
                assert field("#window-rows tr").nth(i).locator("td").all_inner_texts() == [
                    "909", f'{values["reads"]:,}']
            # Neither passing row should inherit the failing-control color.
            assert field("#window-rows tr").evaluate_all(
                "rows => new Set(rows.map(r => getComputedStyle(r).color)).size === 1")
            shot("result-window", "#result-window")
        exact = incident.get("exact")
        assert field("#exact-check").is_visible() == bool(exact)
        assert field("#exact-scales").is_visible() == bool(exact)
        if exact:
            assert exact["original_sha256"] == incident["initial_sha256"]
            assert exact["reference_sha256"] == artwork["reference_sha256"]
            assert f'{exact["clean_reads"]:,} readings' in field("#exact-summary").inner_text()
            observed = sum(s["observed"] for s in exact["timing"].values())
            assert f"{observed:,} of 16,000 scheduled changes" in field("#exact-timing").inner_text()
            assert ("expired" in field("#exact-timing").inner_text()) == (observed < 16_000)
            assert field("#exact-rows tr").count() == 4
            for n, (mode, fault) in enumerate((("shared", "black"), ("copied", "mixed"),
                                               ("shared", "one_level"), ("copied", "one_level"))):
                totals = [sum(r[f"{mode}_{who}_rejected_{fault}"] for r in exact["reads"])
                          for who in ("gdi", "x11")]
                assert all(x >= 37 for x in totals)
                assert field("#exact-rows tr").nth(n).locator("td").all_inner_texts() == [f"{x:,}" for x in totals]
            shot("exact", "#exact-check")
            for mode in ("copied", "shared"):
                page.select_option("#exact-path", mode)
                for clip in ("Look", "Turn", "Saved"):
                    page.select_option("#exact-clip", clip)
                    assert field("#scale-caption").inner_text().startswith(clip + " · ")
                    group = exact["timing"][mode]
                    points = [p for p in group["scales"] if p["clip"] == clip]
                    assert len(points) == field("#scale-rows tr").count() == 5
                    assert [p["dpi"] for p in points] == [96, 120, 144, 168, 192]
                    for i, point in enumerate(points):
                        row = field("#scale-rows tr").nth(i)
                        assert row.locator("th").inner_text() == f"{100 + 25*i}%"
                        assert row.locator("td").all_inner_texts() == [
                            f'{point["observed"]}/{point["planned"]}',
                            f'{point["gdi_p95_us"]/1000:.3f}', f'{point["x11_p95_us"]/1000:.3f}']
                    pauses = [p for p in group["expired"] if p["clip"] == clip]
                    note = field("#scale-note").inner_text()
                    assert ("No drawings expired." in note) == (not pauses)
                    for pause in pauses:
                        assert f'{pause["resumed_us"]/1000:.3f} ms' in note
            shot("exact-scales", "#exact-scales")
        controls = incident.get("renderer")
        assert field("#renderer-controls").is_visible() == bool(controls)
        if controls:
            assert controls["runner"] == exact["runner_sha256"]
            assert controls["pair"] == artwork["saved_11_12_sha256"]
            assert f'{controls["corrected_reads"]:,} readings' in field("#renderer-summary").inner_text()
            assert controls["corrected_updates"] == 21_000 and len(controls["reads"]) == 16
            for path, title, fault in (("shared", "Wait off", "black pixels"), ("copied", "Full redraw", "mixed drawings")):
                page.select_option("#renderer-path", path)
                assert fault in field("#renderer-note").inner_text()
                assert field("#renderer-rows tr").count() == 4
                for i, trial in enumerate(controls["groups"][path]):
                    row = field("#renderer-rows tr").nth(i)
                    assert row.locator("th").inner_text() == (f"Fixed · {i}" if i else title)
                    values = [f'{trial[k]["unknown"]:,} / {trial[k]["reads"]:,}' for k in ("gdi", "x11")]
                    assert row.locator("td").all_inner_texts() == values
                shot("renderer-" + path, "#renderer-controls")
            field("#renderer-path").press("Home")
            assert field("#renderer-path").input_value() == "shared"
        assert field("#stress").is_visible() == ("stress" in incident)
        if "stress" in incident:
            runs = incident["stress"]["runs"]
            total = (len(runs) - 1) * incident["stress"]["updates"]
            assert f"{total:,}" in field("#stress-title").inner_text()
            assert field("#stress-rows tr").count() == len(runs)
            for n, run in enumerate(runs):
                tr = field("#stress-rows tr").nth(n)
                assert tr.locator("th").inner_text() == (f"On · {n}" if n else "Off")
                assert tr.locator("td").all_inner_texts() == [
                    f"{run[k]['unknown']:,} / {run[k]['reads']:,}" for k in ("gdi", "x11")]
            shot("stress", "#stress")
        redraw = incident.get("copied", {}).get("redraw")
        assert field("#redraw").is_visible() == bool(redraw)
        if redraw:
            runs = redraw["runs"]
            total = (len(runs) - 1) * redraw["updates"]
            assert f"{total:,}" in field("#redraw-title").inner_text()
            assert f"{runs[0]['x11']['mixed']:,}" in field("#redraw-note").inner_text()
            assert field("#redraw-rows tr").count() == len(runs)
            for n, run in enumerate(runs):
                tr = field("#redraw-rows tr").nth(n)
                assert tr.locator("th").inner_text() == (f"Changed · {n}" if n else "Full")
                assert tr.locator("td").all_inner_texts() == [
                    f"{run[k]['unknown']:,} / {run[k]['reads']:,}" for k in ("gdi", "x11")]
            shot("redraw", "#redraw")
        check_point_maps(page, incident.get("points"), shot)
        assert field("#read-prev").is_disabled() and not field("#read-next").is_disabled()
        def check_history(text, position=None):
            records = next(section for section in chart if section["key"] == "display-history")
            if "stress" in incident:
                assert records["retest"] == incident["stress"]["runner_sha256"]
            for same, title in ((True, "Retest build"), (False, "Other builds")):
                sessions = [row for runner, row in zip(records["runners"], incident["history"], strict=True)
                            if (runner == records["retest"]) == same]
                if not sessions:
                    assert title + " · " not in text
                    continue
                values = ([value for row in sessions for value in row] if position is None
                          else [row[position] for row in sessions])
                unit = "pairs" if position is None else "sessions"
                assert f"{title} · {values.count('observed'):,} of {len(values):,} {unit}" in text

        for i, read in enumerate(incident["reads"]):
            page.select_option("#read-number", str(i))
            assert f"CSV row {read['csv_row']} " in field("#bad-time").inner_text()
            assert f"{read['completion_in_play_us']/1000:.3f} ms" in field("#bad-time").inner_text()
            assert field("#window-read").is_visible() == bool(windows)
            if windows:
                pair = windows["reads"][i]
                assert (pair["play"], pair["csv_row"]) == (read["play"], read["csv_row"])
                assert pair["initial_elapsed_us"] == read["completion_in_play_us"]
                for mode in ("shared", "copied"):
                    assert min(pair[mode + "_screen11"], pair[mode + "_screen12"]) > 0
                    assert f'{pair[mode + "_drawing11_ms"]} ms on the {mode} display' in field("#window-read").inner_text()
            if exact:
                matched = exact["reads"][i]
                assert (matched["play"], matched["csv_row"]) == (read["play"], read["csv_row"])
                assert matched["original_unknown_us"] == read["completion_in_play_us"]
                for mode in ("shared", "copied"):
                    gdi, x11 = (matched[f"{mode}_{who}_rejected_one_level"] for who in ("gdi", "x11"))
                    assert f"{mode.title()} (GDI {gdi}, X11 {x11})" in field("#exact-read").inner_text()
            bars = field("#read-bars .read-line")
            assert bars.count() == (5 if paired else 3)
            if exact:
                expected = []
                assert field("#read-mode").input_value() == "exact"
                for mode, tag in [("shared", "black"), ("copied", "mixed")]:
                    counts = []
                    for reader in ("gdi", "x11"):
                        a = matched[f"{mode}_{reader}_last11_us"]
                        b = matched[f"{mode}_{reader}_first12_us"]
                        expected.append(f"11 at {a/1000:.3f} ms → 12 at {b/1000:.3f} ms")
                        counts.append(matched[f"{mode}_{reader}_rejected_{tag}"])
                    assert f"(GDI {counts[0]}, X11 {counts[1]})" in field("#fault-read").inner_text()
                assert [" ".join(v.split()) for v in bars.locator("span").all_inner_texts()[1:]] == expected
                assert field("#download-reads").get_attribute("download") == "Mirelle-exact-color.csv"
                page.select_option("#read-mode", "early")
                assert field("#read-number").input_value() == str(i)
            expected = []
            for prefix in (["", "copy_"] if paired else [""]):
                base = read[prefix + "retest_request_us"]
                for reader in ("gdi", "x11"):
                    a = read[prefix + reader + "_last11_us"] - base
                    b = read[prefix + reader + "_first12_us"] - base
                    expected.append(f"11 at {a/1000:.3f} ms → 12 at {b/1000:.3f} ms")
            assert [" ".join(v.split()) for v in bars.locator("span").all_inner_texts()[1:]] == expected
            assert field("#read-bars b").count() == 1
            assert field("#fault-read").is_visible() == ("detection" in incident)
            if "detection" in incident:
                for path, label in [("shared", "Black points"), ("copied", "Mixed drawing")]:
                    gdi, x11 = (groups[path][name][str(read["play"])]["inside"] for name in ("gdi", "x11"))
                    assert min(gdi, x11) > 0
                    assert f"{label} (GDI {gdi}, X11 {x11})" in field("#fault-read").inner_text()
            if exact:
                assert field("#download-reads").get_attribute("download") == "Mirelle-37-transitions.csv"
                page.select_option("#read-mode", "exact")
                assert field("#read-number").input_value() == str(i)
            if "history" in incident:
                extra = [session[i] for session in incident["history"]]
                note = field("#additional-plays").inner_text()
                check_history(note, i)
                if exact:
                    assert ("In the latest exact test" in note) == any(value != "observed" for value in extra)
                labels = next(section["labels"] for section in chart if section["key"] == "display-history")
                assert len(labels) == len(extra)
                for j, state in enumerate(extra, 1):
                    assert (f"session {j} ({labels[j-1]})" in note) == (state != "observed")
                assert ("flagged" in (field("#additional-plays").get_attribute("class") or "")) == any(
                    value != "observed" for value in extra)
        assert field("#read-next").is_disabled()
        click("#read-prev")
        assert field("#read-number").input_value() == "35"
        click("#read-next")
        assert field("#read-number").input_value() == "36"
        history = incident.get("history") or []
        jumps = sorted({i for series in history for i, state in enumerate(series) if state != "observed"})
        assert field("#history-note").is_visible() == bool(history)
        if history:
            check_history(field("#history-note").inner_text())
            report = next(section["note"] for section in chart if section["key"] == "display-history")
            failed = [str(i) for i, row in enumerate(history, 1) if row.count("observed") != 37]
            if failed:
                assert ", ".join(failed) + " failed the separate check of all 37 Saved transitions" in report
            else:
                assert "all 37 Saved transitions at 200% in every session" in report
        assert field("#next-miss").is_visible() == bool(jumps)
        for i in jumps:
            if not field("#next-miss").is_disabled():
                click("#next-miss")
            assert field("#read-number").input_value() == str(i)
        if len(jumps) > 1:
            field("#next-miss").press("Enter")
            assert field("#read-number").input_value() == str(jumps[0])
        if jumps:
            bounds = field("#additional-plays").bounding_box()
            assert field("#next-miss").bounding_box()["y"] - bounds["y"] - bounds["height"] >= 8
        page.select_option("#read-number", "1")
        audit("incident")
        shot("incident", "#incident")
        for width in (320, 390, 520, 750, 941, 1024, 1340):
            page.set_viewport_size({"width": width, "height": 940})
            fit()
            assert field(".readout").evaluate_all("els=>els.every(e=>e.scrollWidth<=e.clientWidth+1)")
            if width == 390:
                shot("incident-mobile", "#incident")
                if windows:
                    shot("result-window-mobile", "#result-window")
                if exact:
                    shot("exact-mobile", "#exact-check")
                if controls:
                    shot("renderer-mobile", "#renderer-controls")
                    page.select_option("#renderer-path", "copied")
                    fit()
                    page.select_option("#renderer-path", "shared")
                if "stress" in incident:
                    shot("stress-mobile", "#stress")
                if redraw:
                    shot("redraw-mobile", "#redraw")
                if "points" in incident:
                    shot("points-mobile", "#point-maps")
                    click("#point-modes button:last-child")
                    fit()
                    shot("drawing-mobile", "#point-maps")
                    page.select_option("#point-path", "shared")
                    assert field("#point-fault").is_visible() and field("#point-reference").is_hidden()
        if exact:
            with page.expect_download() as action:
                click("#download-reads")
            assert action.value.suggested_filename == "Mirelle-exact-color.csv"
            with action.value.path().open(encoding="utf-8-sig", newline="") as data:
                assert [{k: int(v) for k, v in r.items()} for r in csv.DictReader(data)] == exact["reads"]
            page.select_option("#read-mode", "early")
        with page.expect_download() as action:
            click("#download-reads")
        with action.value.path().open(encoding="utf-8-sig", newline="") as data:
            assert [{k: int(v) for k, v in r.items()} for r in csv.DictReader(data)] == incident["reads"]
        if exact:
            page.select_option("#read-mode", "exact")
        if windows:
            with page.expect_download() as action:
                click("#download-window")
            assert action.value.suggested_filename == "Mirelle-result-window.csv"
            with action.value.path().open(encoding="utf-8-sig", newline="") as data:
                assert [{k: int(v) for k, v in r.items()} for r in csv.DictReader(data)] == windows["reads"]
        if exact:
            with page.expect_download() as action:
                click("#download-exact")
            assert action.value.suggested_filename == "Mirelle-exact-color.csv"
            with action.value.path().open(encoding="utf-8-sig", newline="") as data:
                assert [{k: int(v) for k, v in r.items()} for r in csv.DictReader(data)] == exact["reads"]
        if controls:
            with page.expect_download() as action:
                click("#download-renderer")
            assert action.value.suggested_filename == "Mirelle-renderer-controls.csv"
            with action.value.path().open(encoding="utf-8-sig", newline="") as data:
                assert list(csv.DictReader(data)) == [{k: str(v) for k, v in r.items()} for r in controls["reads"]]
        click("#incident summary")
        print("All 37 failed-read records, controls and embedded CSV matched")
    assert [v["key"] for v in chart[:2]] == ["linux", "wine"]
    assert field("#modes button").count() == len(chart)
    for group in chart:
        control = "#" + group["key"]
        click(control)
        assert field(control).get_attribute("aria-pressed") == "true"
        assert field("#modes [aria-pressed=true]").count() == 1
        assert field("#method").inner_text() == group["note"]
        assert field("#plot details").count() == len(group["rows"])
        for i, (label, limit, runs) in enumerate(group["rows"]):
            item = field("#plot details").nth(i)
            assert label in item.inner_text()
            assert (item.get_attribute("class") == "exceeded") == (max(runs) > limit)
            item.locator("summary").click()
            if "changes" in group:
                assert group["key"] == "display-history"
                bodies = item.locator(".playback-counts tbody")
                assert bodies.count() == len(runs) == len(group["labels"])
                assert label in item.locator("caption").inner_text()
                for j, clips in enumerate(group["changes"][i]):
                    body = bodies.nth(j)
                    assert body.locator("th").inner_text() == f'{j + 1:02} · {group["labels"][j]}'
                    sizes = [sum(c[k] for c in clips) for k in range(1, 4)]
                    assert sizes[0] == 1600
                    cells = body.locator("tr:first-child td")
                    assert cells.all_inner_texts()[1:] == [f"{count:,}" for count in sizes[1:]]
                    assert float(cells.first.inner_text().split()[0]) == runs[j]
                    assert body.locator(".late").count() == int(runs[j] > limit)
                    assert body.locator(".unseen").count() == int(sizes[0] > sizes[-1])
                    for gesture, planned, sent, seen in clips:
                        if sent < planned:
                            assert f"{gesture} · app skipped {planned-sent}" in body.inner_text()
                        if seen < sent:
                            assert f"{gesture} · reader missed {sent-seen} submitted" in body.inner_text()
                if i == 2:
                    for width in (320, 390, 720, 1380):
                        page.set_viewport_size({"width": width, "height": 880})
                        fit()
                    audit("playback-counts")
                    shot("playback-counts", "#plot details[open]")
                item.locator("summary").click()
                continue
            detail = item.locator("p").inner_text()
            assert detail.count("Session ") == len(runs)
            if i == group.get("peak_row"):
                assert label == "Longest action · max" and limit == 100
                peaks = group["overruns"]
                lines = item.locator(".overruns li").all_inner_texts()
                assert len(lines) == len(peaks)
                for text, (which, action, peak) in zip(lines, peaks, strict=True):
                    assert f"Session {which} · {action} · " in text and 100 < peak <= runs[which-1]
                assert {r[0] for r in peaks} == {n for n, time in enumerate(runs, 1) if time > limit}
            if "labels" in group:
                assert len(group["labels"]) == len(runs)
                assert all(f"Session {j} ({tag})" in detail for j, tag in enumerate(group["labels"], 1))
            item.locator("summary").click()
    click("#wine")
    assert field("#plot details").count() >= 4
    field("#plot summary").nth(2).click()
    shot("graph", "#timing")
    shot("verification", "#verification")
    assert field("#found").inner_text().endswith("117 cases")
    ids = []
    while True:
        ids.extend(field(".caseid").all_inner_texts())
        if field("#more").is_disabled():
            break
        click("#more")
    assert ids == [row["id"] for row in records()]
    click("#prior")
    click("#clear")
    page.fill("#search", "B05")
    assert field(".caseid").all_inner_texts() == ["B05"]
    field(".row summary").click()
    assert "50 ms" in field(".row dl").inner_text()
    page.select_option("#area", label="Diagnostics")
    assert field("#found").inner_text().startswith("No cases")
    click("#clear")
    field("#filters button").nth(4).click()
    assert "Fail" in field(".tag").first.inner_text()
    audit("filtered")
    click("#clear")
    for selector in ["[download='Mirelle-samples.zip']", "[download='Mirelle-examples.zip']",
                     "[download='Mirelle-0.1.1-cases.csv']"]:
        with page.expect_download() as action:
            click(selector)
        path = action.value.path()
        name = action.value.suggested_filename
        if name.endswith(".csv"):
            with path.open(encoding="utf-8-sig", newline="") as data:
                assert list(csv.DictReader(data)) == records()
        else:
            base = folder if name == "Mirelle-examples.zip" else packages
            assert path.read_bytes() == (base / name).read_bytes()
    print("117 observations and all embedded downloads match the source records")
    page.focus("#screen")
    page.keyboard.press("Home")
    assert field("#screen").input_value() == "0"
    page.keyboard.press("ArrowDown")
    assert field("#screen").input_value() == "1"
    page.focus("#enlarge")
    page.keyboard.press("Enter")
    expect(field("#shut")).to_be_focused()
    page.keyboard.press("Escape")
    expect(field("#enlarge")).to_be_focused()
    page.focus("#clips button:first-child")
    page.keyboard.press("Tab")
    page.keyboard.press("Space")
    expect(field("#pose-title")).to_have_text("Looking up")
    page.focus("#track button:first-child")
    page.keyboard.press("Tab")
    page.keyboard.press("Space")
    expect(field("#frame")).to_contain_text("Frame 2")
    page.focus("#search")
    page.keyboard.type("U09")
    expect(field(".caseid")).to_have_text("U09")
    page.focus(".row summary")
    page.keyboard.press("Enter")
    expect(field(".row dl")).to_be_visible()
    print("Keyboard, focus restoration and disclosure checks passed")
    (out / "audit.json").write_text(json.dumps(dict(browser=browser.version, issues=issues,
                                            accessibility=checks), indent=2), encoding="utf-8")
    assert not issues, issues
    assert not any(t["violations"] for t in checks.values()), "Review audit.json"
    page.close()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path)
    parser.add_argument("packages", type=Path)
    parser.add_argument("out", type=Path)
    parser.add_argument("--chromium", default=shutil.which("chromium"))
    parser.add_argument("--axe", type=Path, help="Optional local axe-core 4.11.1 minified script")
    args = parser.parse_args()
    with sync_playwright() as runtime:
        app = runtime.chromium.launch(headless=True, executable_path=args.chromium)
        try:
            guide(args.folder, args.packages, args.out, app, args.axe)
        finally:
            app.close()
