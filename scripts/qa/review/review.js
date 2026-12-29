"use strict";
(() => {
  const byId = id => document.getElementById(id);
  const element = (tag, text, className) => {
    const node = document.createElement(tag);
    if (text !== undefined) node.textContent = text;
    if (className) node.className = className;
    return node;
  };
  const { poses, screens, tests, chart, incident } = JSON.parse(byId("data").textContent);
  byId("reader").src = poses[0].images[0];
  const formatIndex = n => String(n).padStart(2, "0");
  const picker = byId("screen");
  screens.forEach((shot, i) => picker.add(new Option(formatIndex(i + 1) + "  ·  " + shot.title, i)));
  let position = 1;
  function show(index) {
    position = (index + screens.length) % screens.length;
    const shot = screens[position];
    picker.value = String(position);
    byId("screen-title").textContent = shot.title;
    byId("screen-note").textContent = shot.text;
    byId("counter").textContent = formatIndex(position + 1) + " / " + screens.length;
    byId("capture").src = shot.image;
    byId("capture").alt = "Mirelle window under Wine. " + shot.title + ". " + shot.text;
  }
  picker.onchange = () => show(+picker.value);
  byId("previous").onclick = () => show(position - 1);
  byId("forward").onclick = () => show(position + 1);
  byId("enlarge").onclick = () => {
    byId("large-label").textContent = screens[position].title;
    byId("full").src = screens[position].image;
    byId("full").alt = byId("capture").alt;
    byId("large").showModal();
  };
  byId("large").onclose = () => byId("enlarge").focus({preventScroll: true});
  byId("shut").onclick = () => byId("large").close();
  show(position);

  const reduce = matchMedia("(prefers-reduced-motion: reduce)");
  const check = byId("still");
  const play = byId("play");
  const clipButtons = byId("clips");
  const track = byId("track");
  let clip = poses[2], frame = 0, timer = 0;
  function paint(i) {
    frame = i;
    byId("pose").src = clip.images[frame];
    byId("pose").alt = "Mirelle, " + clip.title.toLowerCase() + ", drawing " + (frame + 1);
    const n = clip.images.length;
    byId("frame").textContent = n === 1 ? "Still drawing" :
      "Frame " + (frame + 1) + " / " + n + "  ·  " + (100 * n) + " ms";
    [...track.children].forEach((button, j) => button.setAttribute("aria-pressed", j === frame));
  }
  function halt() {
    cancelAnimationFrame(timer);
    timer = 0;
    play.textContent = clip.images.length === 1 ? "Still" : "Play once";
  }
  function selectClip(i) {
    clip = poses[i];
    halt();
    const n = clip.images.length;
    [...clipButtons.children].forEach((button, j) => button.setAttribute("aria-pressed", j === i));
    byId("pose-title").textContent = clip.title;
    byId("pose-desc").textContent = clip.text;
    byId("reduction").textContent = reduce.matches ? "Your system requests reduced motion. Playback is off." :
      check.checked ? "The held drawing is shown. Playback is off." : "Playback starts only when you choose it.";
    track.replaceChildren();
    for (let j = 0; j < n; j++) {
      const button = element("button", String(j + 1));
      button.setAttribute("aria-label", "Frame " + (j + 1) + " of " + n);
      button.onclick = () => { halt(); paint(j); };
      track.append(button);
    }
    track.hidden = check.checked || n === 1;
    play.disabled = check.checked || n === 1;
    paint(check.checked ? n - 1 : 0);
  }
  poses.forEach((pose, i) => {
    const button = element("button", pose.title);
    button.onclick = () => selectClip(i);
    clipButtons.append(button);
  });
  let preferred = false;
  function setMotion() {
    check.disabled = reduce.matches;
    check.checked = reduce.matches || preferred;
    selectClip(poses.indexOf(clip));
  }
  check.onchange = () => { preferred = check.checked; setMotion(); };
  reduce.addEventListener("change", setMotion);
  play.onclick = () => {
    if (timer) { halt(); return; }
    if (check.checked || clip.images.length === 1) return;
    play.textContent = "Stop";
    paint(0);
    const start = performance.now();
    let changed = start;
    const draw = () => {
      // Measure from actual updates. A delayed callback may have a stale
      // frame timestamp. Skip expired poses on the original 100 ms grid.
      const now = performance.now();
      const elapsed = Math.max(0, now - start);
      const i = Math.min(clip.images.length - 1, Math.floor(elapsed / 100));
      if (i !== frame && now - changed >= 35) {
        paint(i);
        changed = performance.now();
      }
      if (elapsed < clip.images.length * 100 || frame !== i) timer = requestAnimationFrame(draw);
      else halt();
    };
    timer = requestAnimationFrame(draw);
  };
  document.addEventListener("visibilitychange", () => { if (document.hidden) halt(); });
  setMotion();

  if (incident) {
    const entries = incident.reads;
    const chooser = byId("read-number");
    const before = byId("read-prev"), after = byId("read-next");
    const investigation = byId("incident");
    investigation.hidden = false;
    const savedLink = byId("saved-link");
    savedLink.hidden = false;
    const openSaved = () => {
      halt();
      investigation.open = true;
      investigation.querySelector("summary").focus({preventScroll:true});
      investigation.scrollIntoView({block:"start"});
    };
    savedLink.addEventListener("click", openSaved);
    window.addEventListener("hashchange", () => {
      if (location.hash === "#incident") openSaved();
    });
    if (location.hash === "#incident") openSaved();
    const source = byId("read-mode");
    const download = byId("download-reads");
    byId("read-mode-control").hidden = !incident.exact;
    if (incident.copied) {
      byId("retest-title").textContent = "All 37 affected transitions passed both retests";
      const summary = byId("retest-summary");
      summary.hidden = false;
      summary.textContent = "On both the shared and copied displays, GDI and X11 saw drawing 11 immediately followed by 12 in all 37 affected plays, including warm-up.";
    }
    const count = n => n.toLocaleString("en-US");
    if (incident.embedded) {
      const note = byId("package-art");
      note.textContent = "We checked the executable inside the ZIP. All " + incident.embedded.frames +
        " drawings and their frame index match the artwork from the screen test byte for byte.";
      note.hidden = false;
    }
    const comparison = (id, data, label, note) => {
      const {runs, updates} = data;
      byId(id + "-title").textContent = count((runs.length - 1) * updates) + " forced updates, zero faulty reads";
      byId(id).hidden = false;
      byId(id + "-note").textContent = note;
      runs.forEach((run, i) => {
        const tr = element("tr"), title = element("th", label(run, i));
        title.scope = "row";
        tr.append(title);
        for (const source of [run.gdi, run.x11]) {
          tr.append(element("td", count(source.unknown) + " / " + count(source.reads)));
        }
        byId(id + "-rows").append(tr);
      });
    };
    if (incident.detection) {
      const trials = Object.values(incident.detection).flatMap(path => Object.values(path));
      const full = trials.flatMap(reader => Object.values(reader)).reduce((sum, row) => sum + row.inside, 0);
      const note = byId("fault-check");
      note.textContent = (incident.exact ? "In the earlier tests, we" : "We") + " deliberately put two black points and a mixed drawing into separate runs on the same 37 plays. Both readers caught both faults on every play. They rejected all " +
        full.toLocaleString("en-US") + " complete views of the damage.";
      note.hidden = false;
    }
    if (incident.windows) {
      const result = incident.windows;
      byId("result-window").hidden = false;
      byId("download-window").href = result.download;
      byId("window-summary").textContent = "All " + count(result.exact_screen_reads) +
        " screen reads matched the artwork exactly. The server recorded " + count(result.changes) +
        " changes. Each of the 37 affected plays showed drawing 11 followed by 12 on both displays.";
      for (const [path, name] of [["shared", "Shared"], ["copied", "Copied"]]) {
        const values = result.displays[path];
        const row = element("tr"), heading = element("th", name);
        heading.scope = "row";
        row.append(heading, element("td", count(values.changes)), element("td", count(values.reads)));
        byId("window-rows").append(row);
      }
    }
    if (incident.exact) {
      const check = incident.exact;
      byId("retest-summary").textContent += " The latest test matched all " + count(check.clean_reads) +
        " ordinary and rapid observations exactly. Switch tests to compare the timing of any play.";
      byId("exact-check").hidden = false;
      byId("download-exact").href = check.download;
      byId("exact-summary").textContent = "Yes. Both readers caught every planted fault. They also saw drawing 11 followed by 12 on all 37 plays on each display. All " +
        count(check.clean_reads) + " readings from ordinary playback and rapid updates matched.";
      const groups = Object.values(check.timing);
      const expected = groups.reduce((n, r) => n + r.planned, 0);
      const seen = groups.reduce((n, r) => n + r.observed, 0);
      const note = seen === expected ? "" : " " + count(expected - seen) +
        " expired before the next update. Both readers saw every change the app sent.";
      byId("exact-timing").textContent = "Each reader saw " + count(seen) + " of " + count(expected) +
        " scheduled changes across five scales." + note;
      for (const [mode, fault, label] of [
        ["shared", "black", "Black · shared"], ["copied", "mixed", "Mixed · copied"],
        ["shared", "one_level", "One level · shared"], ["copied", "one_level", "One level · copied"]
      ]) {
        const row = element("tr"), name = element("th", label);
        name.scope = "row";
        row.append(name);
        for (const reader of ["gdi", "x11"]) {
          const key = mode + "_" + reader + "_rejected_" + fault;
          row.append(element("td", count(check.reads.reduce((sum, r) => sum + r[key], 0))));
        }
        byId("exact-rows").append(row);
      }
      const path = byId("exact-path"), clip = byId("exact-clip");
      function tableForClip() {
        const trial = check.timing[path.value];
        const title = clip.value + " · " + path.selectedOptions[0].text;
        const tbody = byId("scale-rows");
        byId("scale-caption").textContent = title;
        tbody.replaceChildren();
        const percent = dpi => Math.round(100 * dpi / 96) + "%";
        const ms = us => (us / 1000).toFixed(3);
        let seen = 0, scheduled = 0;
        for (const point of trial.scales.filter(p => p.clip === clip.value)) {
          seen += point.observed;
          scheduled += point.planned;
          const tr = element("tr"), scale = element("th", percent(point.dpi));
          scale.scope = "row";
          tr.append(scale, element("td", point.observed + "/" + point.planned),
            element("td", ms(point.gdi_p95_us)), element("td", ms(point.x11_p95_us)));
          tbody.append(tr);
        }
        const pauses = trial.expired.filter(p => p.clip === clip.value);
        const comments = pauses.map(p => {
          const play = p.play ? "play " + p.play : "warm-up";
          const which = p.drawings.length === 1 ? "Drawing " : "Drawings ";
          return which + p.drawings.join(", ") + " expired at " + percent(p.dpi) + " in " + play +
            ". Playback resumed at " + ms(p.resumed_us) + " ms.";
        });
        const total = count(seen) + " of " + count(scheduled) + " measured changes seen.";
        byId("scale-note").textContent = title + ". " + total + " " + (comments.join(" ") || "No drawings expired.");
      }
      byId("exact-scales").hidden = false;
      path.addEventListener("change", tableForClip);
      clip.addEventListener("change", tableForClip);
      tableForClip();
    }
    if (incident.renderer) {
      const tests = incident.renderer;
      const choice = byId("renderer-path");
      byId("renderer-controls").hidden = false;
      byId("download-renderer").href = tests.download;
      byId("renderer-summary").textContent = "The same test program ran on " + tests.cpus.length +
        " logical processors. Each trial sent 3,500 updates. With both fixes on, all " +
        count(tests.corrected_reads) + " readings from the six repeats matched the artwork exactly.";
      const showControls = () => {
        const shared = choice.value === "shared";
        const mode = shared ? "shared" : "copied";
        const rows = byId("renderer-rows");
        rows.replaceChildren();
        byId("renderer-caption").textContent = (shared ? "Shared memory" : "Copied pixels") +
          " · Faulty readings / total";
        tests.groups[mode].forEach((run, i) => {
          const name = i ? "Fixed · " + i : shared ? "Wait off" : "Full redraw";
          const tr = element("tr"), title = element("th", name);
          title.scope = "row";
          tr.append(title);
          for (const reader of [run.gdi, run.x11]) {
            tr.append(element("td", count(reader.unknown) + " / " + count(reader.reads)));
          }
          rows.append(tr);
        });
        byId("renderer-note").textContent = shared
          ? "Reusing the bitmap before the display server finished reading it brought back black pixels. Both readers detected them."
          : "Redrawing the whole window brought back mixed drawings. Updating only the changed area removed them in all three repeats.";
      };
      choice.addEventListener("change", showControls);
      showControls();
    }
    if (incident.stress) {
      const {runs, updates} = incident.stress;
      comparison("stress", incident.stress, (run, i) => run.reply ? "On · " + i : "Off",
        "Turning off the wait brought back black pixels. With it on, both readers recognized every sample in all " + (runs.length - 1) + " repeats. Each run used the same test build, the same pair of drawings and " + count(updates) + " updates on a fresh shared-memory display.");
    }
    if (incident.copied?.redraw) {
      const {runs} = incident.copied.redraw;
      comparison("redraw", incident.copied.redraw, (run, i) => run.full_redraw ? "Full" : "Changed · " + i,
        "With full redraws the X11 reader caught " + count(runs[0].x11.mixed) + " samples containing parts of both drawings. With the smaller area both readers saw complete drawings in all " + (runs.length - 1) + " repeats. The app waited for the display in every run.");
    }
    if (incident.points) {
      const records = incident.points;
      const path = byId("point-path"), reading = byId("point-read");
      const full = byId("point-whole"), detail = byId("point-detail");
      const [x, y, w, h] = records.focus;
      detail.width = w;
      detail.height = h;
      const box = byId("point-box");
      for (const [key, value] of Object.entries({left:x, top:y, width:w, height:h})) {
        box.style[key] = value * 100 / full.width + "%";
      }
      const steps = {hold:"Still", identical:"Repeated", burst:"Burst", rapid:"3 ms wait", paced:"100 ms wait"};
      const colors = {
        A:["Drawing 11 only","#00776f"], B:["Drawing 12 only","#be4327"],
        C:["Both drawings","#b4bfca"], K:["Black","#101a24"], X:["Other unmatched","#783c9b"]
      };
      const labels = byId("point-key");
      const values = {};
      for (const [tag, [label, color]] of Object.entries(colors)) {
        const name = element("dt", label);
        const swatch = element("span");
        swatch.style.backgroundColor = color;
        name.prepend(swatch);
        values[tag] = element("dd");
        labels.append(name, values[tag]);
      }
      const indices = [];
      for (let i = 0; i < records.spans.length; i += 2) {
        for (let j = records.spans[i]; j < records.spans[i+1]; j++) indices.push(j);
      }
      const modes = [...byId("point-modes").children];
      const reference = byId("point-reference");
      const syncView = mode => {
        const zoom = detail.getContext("2d");
        zoom.clearRect(0, 0, w, h);
        zoom.drawImage(full, x, y, w, h, 0, 0, w, h);
        modes.forEach((button, i) => button.setAttribute("aria-pressed", i === mode));
        byId("point-caption").textContent = mode ? "Source drawing " + (10 + mode) : "All opaque points";
        byId("point-fault").hidden = mode !== 0;
        reference.hidden = mode === 0;
        if (mode) {
          reference.textContent = "Saved, frame " + (mode + 1) + " of 8. This is the artwork used by the renderer at 200% scale. Select Fault map to return to the same failed read.";
        }
      };
      const showMap = () => {
        const row = records.observations[Number(reading.value)];
        const context = full.getContext("2d");
        context.clearRect(0, 0, full.width, full.height);
        const totals = {A:0, B:0, C:0, K:0, X:0};
        let start = 0;
        for (const [, kind, length] of row.runs.matchAll(/([ABCKX])([0-9]+)/g)) {
          const end = start + Number(length);
          totals[kind] += Number(length);
          context.fillStyle = colors[kind][1];
          // The encoded spans skip transparent pixels, including holes in the art.
          while (start < end) {
            const first = indices[start++];
            while (start < end && indices[start] === indices[start-1] + 1 && indices[start] % full.width !== 0) start++;
            context.fillRect(first % full.width, Math.floor(first / full.width), indices[start-1] - first + 1, 1);
          }
        }
        if (start !== records.opaque) throw new Error("Incomplete point map");
        syncView(0);
        const found = totals.K ? "Black region" : totals.X ? "Unexpected colors" : "Mixed drawings";
        byId("point-interval").textContent = found + " · " + row.reader.toUpperCase() +
          " read " + count(row.read) + " · " + (row.begin / 1000).toFixed(3) +
          " to " + (row.end / 1000).toFixed(3) + " ms";
        for (const key of Object.keys(values)) values[key].textContent = count(totals[key]);
        const summary = byId("point-description");
        if (row.split) {
          summary.textContent = "Among points where the drawings differ, " +
            row.split.map(([first,last,frame,n]) => count(n) + " points on rows " + first + "–" + last +
              " matched drawing " + frame).join(" and ") + ". Row numbering starts at zero.";
        } else if (totals.K) {
          summary.textContent = "Black covered " + (totals.K * 100 / records.opaque).toFixed(2) +
            "% of the opaque area. The two readers recorded " + count(records.same_black[row.path]) +
            " identical patterns with black regions in this test.";
        } else {
          summary.textContent = "This read has no single horizontal boundary between the two drawings.";
        }
      };
      modes[0].onclick = showMap;
      const saved = poses.find(p => p.name === "saved");
      for (const mode of [1, 2]) {
        const img = new Image();
        const button = modes[mode];
        button.disabled = true;
        img.onload = () => { button.disabled = false; };
        img.src = saved.images[mode];
        button.onclick = () => {
          const ctx = full.getContext("2d");
          ctx.clearRect(0, 0, full.width, full.height);
          ctx.drawImage(img, 0, 0);
          syncView(mode);
        };
      }
      const choosePath = () => {
        reading.replaceChildren();
        let selection, best = -1;
        records.observations.forEach((row, i) => {
          if (row.path !== path.value) return;
          reading.add(new Option(steps[row.scenario] + " · " + row.reader.toUpperCase() +
            " · " + count(row.read), i));
          // Start with a clear example. Keep every other failure selectable.
          const score = path.value === "copied" ? Number(row.scenario === "paced") :
            [...row.runs.matchAll(/K([0-9]+)/g)].reduce((n, part) => n + Number(part[1]), 0);
          if (score > best) { selection = i; best = score; }
        });
        reading.value = String(selection);
        showMap();
      };
      byId("point-maps").hidden = false;
      byId("points-verdict").textContent = "With both fixes on, the two readers recognized all " +
        count(records.corrected) + " readings across six fresh repeats. With one fix off, they recorded " +
        count(records.observations.length) + " failures. Inspect any of them below.";
      reading.onchange = showMap;
      path.onchange = choosePath;
      choosePath();
    }
    const recordings = chart.find(section => section.key === "display-history");
    const historyNames = recordings?.labels;
    // The matching test binary is identified by hash, independent of label,
    // session order or pass status. Show every exception in either group.
    const comparisons = (index = null) => {
      const summaries = [];
      for (const same of [true, false]) {
        const group = incident.history.filter((_, i) => (recordings.runners[i] === recordings.retest) === same);
        if (!group.length) continue;
        const runs = group.length + (group.length === 1 ? " test" : " tests");
        const values = index === null ? group.flat() : group.map(row => row[index]);
        const seen = values.filter(value => value === "observed").length;
        const result = count(seen) + " of " + count(values.length);
        if (index === null) {
          summaries.push((same ? "Retest build" : "Other builds") + " · " + result + " pairs across " + runs + ".");
        } else {
          summaries.push((same ? "Retest build" : "Other builds") + " · " + result + " sessions.");
        }
      }
      return summaries.join(" ");
    };
    const nextMiss = byId("next-miss");
    const exceptions = [];
    if (incident.history) {
      entries.forEach((r, i) => {
        if (incident.history.some(session => session[i] !== "observed")) exceptions.push(i);
      });
      const text = byId("history-note");
      text.hidden = false;
      text.textContent = "The five-scale tests also checked each affected play at 200%. " +
        (incident.exact ? "Retest build refers to the earlier two-scale comparison. " : "") +
        comparisons() + (exceptions.length ? " Use the missed pair button to inspect each exception." : "");
    }
    entries.forEach((r, i) => {
      const label = r.play ? "Saved " + r.play : "Warm-up";
      chooser.add(new Option(formatIndex(i + 1) + " / " + entries.length + "  ·  " + label, i));
    });
    const stamp = t => (t / 1000).toFixed(3) + " ms";
    const showRead = n => {
      chooser.value = String(n);
      before.disabled = n === 0;
      after.disabled = n === entries.length - 1;
      const r = entries[n], s = r.request_us, t = r.retest_request_us;
      const current = source.value === "exact" && incident.exact?.reads[n];
      download.href = current ? incident.exact.download : incident.download;
      download.download = current ? "Mirelle-exact-color.csv" : "Mirelle-37-transitions.csv";
      download.querySelector("span").textContent = current ? "Download 37 exact comparisons" :
        (incident.exact ? "Download 37 earlier comparisons" : "Download all 37 rows");
      if (current) {
        const faults = (mode, kind) => "GDI " + current[mode + "_gdi_rejected_" + kind] +
          ", X11 " + current[mode + "_x11_rejected_" + kind];
        const note = byId("fault-read");
        note.textContent = "Complete reads rejected in the exact color test. Black points (" +
          faults("shared", "black") + "). Mixed drawing (" + faults("copied", "mixed") + ").";
        note.hidden = false;
      } else if (incident.detection) {
        const rejected = ({gdi, x11}) => "GDI " + gdi[r.play].inside + ", X11 " + x11[r.play].inside;
        const note = byId("fault-read");
        note.textContent = "Complete reads rejected on this play in the separate fault tests. Black points (" +
          rejected(incident.detection.shared) + "). Mixed drawing (" + rejected(incident.detection.copied) + ").";
        note.hidden = false;
      } else {
        byId("fault-read").hidden = true;
      }
      if (incident.windows) {
        const row = incident.windows.reads[n];
        const line = byId("window-read");
        line.textContent = "In the result window, drawing 11 stayed visible for " +
          row.shared_drawing11_ms + " ms on the shared display and " +
          row.copied_drawing11_ms + " ms on the copied display before drawing 12 appeared.";
        line.hidden = false;
      }
      if (incident.exact) {
        const item = incident.exact.reads[n];
        const pair = mode => "GDI " + item[mode + "_gdi_rejected_one_level"] +
          ", X11 " + item[mode + "_x11_rejected_one_level"];
        const line = byId("exact-read");
        line.textContent = "Separate one-level color test on this play. Shared (" + pair("shared") +
          "). Copied (" + pair("copied") + ").";
        line.hidden = false;
      }
      if (incident.history) {
        const outcomes = incident.history.map(session => session[n]);
        const observed = outcomes.filter(value => value === "observed").length;
        const text = ["Additional checks of this pair at 200%.", comparisons(n)];
        outcomes.forEach((value, i) => {
          if (value === "observed") return;
          const [kind, ...which] = value.split("-");
          const label = "Display history session " + (i + 1) + " (" + historyNames[i] + ")";
          if (kind === "skipped") text.push(label + " skipped drawing " + which.join(" and ") + ".");
          else if (kind === "missed") text.push(label + " missed the pair on " + which.join(" and ").toUpperCase() + ".");
          else text.push(label + " contained an unidentified read.");
        });
        if (incident.exact && observed < outcomes.length) {
          text.push("In the latest exact test, both readers saw 11 followed by 12 on this play on both displays.");
        }
        byId("additional-plays").textContent = text.join(" ");
        byId("additional-plays").classList.toggle("flagged", observed < outcomes.length);
        byId("additional-plays").hidden = false;
        if (exceptions.length) {
          const next = exceptions.find(i => i > n) ?? exceptions[0];
          const play = entries[next].play;
          nextMiss.hidden = false;
          nextMiss.textContent = "Show missed pair · " + (play ? "Saved " + play : "Warm-up");
          nextMiss.disabled = next === n;
          nextMiss.onclick = () => showRead(next);
        }
      }
      const rows = [
        ["Original · GDI", r.previous_end_us - s, r.next_end_us - s],
        [incident.copied ? "Shared · GDI" : "Retest · GDI", r.gdi_last11_us - t, r.gdi_first12_us - t],
        [incident.copied ? "Shared · X11" : "Retest · X11", r.x11_last11_us - t, r.x11_first12_us - t],
      ];
      if (incident.copied) {
        const c = r.copy_retest_request_us;
        rows.push(["Copied · GDI", r.copy_gdi_last11_us - c, r.copy_gdi_first12_us - c],
                  ["Copied · X11", r.copy_x11_last11_us - c, r.copy_x11_first12_us - c]);
      }
      if (current) {
        const sources = ["shared_gdi", "shared_x11", "copied_gdi", "copied_x11"];
        sources.forEach((key, i) => {
          rows[i + 1][1] = current[key + "_last11_us"];
          rows[i + 1][2] = current[key + "_first12_us"];
        });
      }
      const early = Math.min(...rows.map(v => v[1])) - 1500;
      const late = Math.max(...rows.map(v => v[2])) + 1500;
      const scale = time => 100 * (time - early) / (late - early) + "%";
      const detail = byId("bad-time");
      detail.replaceChildren(element("strong", "Original fault at " + stamp(r.end_us - s)),
        element("span", "CSV row " + r.csv_row + " · read lasted " + (r.end_us - r.begin_us) + " µs"));
      const bars = byId("read-bars");
      bars.replaceChildren();
      rows.forEach(([label, a, b], i) => {
        const line = element("div", undefined, "read-line");
        const graph = element("div", undefined, "read-graph");
        graph.setAttribute("aria-hidden", "true");
        const highlight = element("i");
        highlight.style.left = scale(a);
        highlight.style.right = scale(late + early - b);
        graph.append(highlight);
        if (!i) {
          const missed = element("b", "×");
          missed.style.left = scale(r.end_us - s);
          graph.append(missed);
        }
        line.append(element("strong", label), graph,
          element("span", "11 at " + stamp(a) + "  →  12 at " + stamp(b)));
        bars.append(line);
      });
    };
    const transport = {copied:"copied",shared:"shared-memory",synchronous:"synchronous"}[incident.transport];
    byId("retest-method").textContent = "Each line connects the last read of drawing 11 to the first of 12, timed from the start of the same numbered play. The red × marks the failed read. " +
      (incident.copied ? "Each retest uses its own clock." : "Both readers recognized this transition on the " + transport + " display.");
    before.onclick = () => showRead(chooser.selectedIndex - 1);
    after.onclick = () => showRead(chooser.selectedIndex + 1);
    source.onchange = () => showRead(chooser.selectedIndex);
    chooser.onchange = () => showRead(chooser.selectedIndex);
    showRead(0);
  }

  const ms = x => x.toLocaleString("en", {maximumFractionDigits: 3}) + " ms";
  function playbackTable(group, index) {
    const [name, limit, values] = group.rows[index];
    const table = element("table", undefined, "playback-counts");
    table.append(element("caption", name + " · 1,600 changes per session. Sent shows how many the app submitted. Seen shows how many the reader observed."));
    const head = table.createTHead().insertRow();
    for (const text of ["Session", "Worst p95", "Sent", "Seen"]) {
      const h = element("th", text);
      h.scope = "col";
      head.append(h);
    }
    const counts = n => n.toLocaleString("en");
    values.forEach((value, i) => {
      const body = table.createTBody();
      const row = body.insertRow();
      const label = element("th", formatIndex(i + 1) + " · " + group.labels[i]);
      label.scope = "row";
      row.append(label);
      const missed = [];
      let sent = 0, seen = 0;
      for (const [clip, planned, submitted, observed] of group.changes[index][i]) {
        sent += submitted;
        seen += observed;
        const missing = planned - submitted, unseen = submitted - observed;
        if (missing) missed.push(clip + " · app skipped " + missing + (missing === 1 ? " frame" : " frames"));
        if (unseen) missed.push(clip + " · reader missed " + unseen + (unseen === 1 ? " submitted frame" : " submitted frames"));
      }
      row.append(element("td", ms(value), value > limit ? "late" : ""),
        element("td", counts(sent), sent < 1600 ? "short" : ""),
        element("td", counts(seen), seen < sent ? "short" : ""));
      if (missed.length) {
        const detail = body.insertRow().insertCell();
        detail.colSpan = 4;
        detail.className = "unseen";
        detail.textContent = "Session " + (i + 1) + "  /  " + missed.join("  ·  ");
      }
    });
    return table;
  }
  function plot(mode) {
    chart.forEach((field, i) => byId(field.key).setAttribute("aria-pressed", mode === i));
    const values = chart[mode].rows;
    const scale = Math.max(1.2, ...values.map(([, target, runs]) => Math.max(...runs) / target * 1.1));
    const area = byId("plot");
    area.replaceChildren();
    for (const [index, [name, target, runs]] of values.entries()) {
      const high = Math.max(...runs);
      const row = element("details");
      const title = element("summary");
      const bar = element("span", undefined, "bar");
      bar.setAttribute("aria-hidden", "true");
      bar.append(element("i"));
      bar.style.setProperty("--pct", 100 * high / (target * scale) + "%");
      bar.style.setProperty("--mark", 100 / scale + "%");
      const numbers = element("span", "", "numbers");
      numbers.append(element("strong", ms(high)), " / " + ms(target));
      const verdict = high > target ? "Above the target" : "Within the target";
      numbers.setAttribute("aria-label", verdict + ". " + ms(high) + " against " + ms(target));
      if (high > target) row.className = "exceeded";
      title.append(element("span", name), bar, numbers);
      row.append(title);
      if (chart[mode].changes) {
        row.append(playbackTable(chart[mode], index));
      } else {
        const samples = runs.map((run, i) => {
          const label = chart[mode].labels?.[i];
          return "Session " + (i + 1) + (label ? " (" + label + ")" : "") + " at " + ms(run);
        }).join("  ·  ");
        row.append(element("p", verdict + ". " + samples + "."));
      }
      if (index === chart[mode].peak_row && chart[mode].overruns?.length) {
        const list = element("ul", undefined, "overruns");
        list.setAttribute("aria-label", "Peak times above 100 ms by action");
        for (const [session, action, peak] of chart[mode].overruns) {
          list.append(element("li", "Session " + session + " · " + action + " · " + ms(peak)));
        }
        row.append(list);
      }
      area.append(row);
    }
    byId("method").textContent = chart[mode].note;
  }
  chart.forEach((field, i) => {
    const button = element("button", field.title);
    button.id = field.key;
    button.setAttribute("aria-controls", "plot");
    button.onclick = () => plot(i);
    byId("modes").append(button);
  });
  plot(0);

  const areas = byId("area");
  const search = byId("search");
  const pagesize = 10;
  let status = "All", page = 0;
  const filters = ["All", "Pass", "In progress", "Blocked", "Fail"];
  const records = tests.map(row => ({...row, words:Object.values(row).join(" ").toLowerCase()}));
  [...new Set(records.map(row => row.group))].forEach(group => areas.add(new Option(group, group)));
  const buttons = filters.map(name => {
    const button = element("button", name);
    button.append(element("b"));
    button.onclick = () => { status = name; render(0); };
    byId("filters").append(button);
    return button;
  });
  function testRow(row) {
    const wrapper = element("details", undefined, "row");
    const summary = element("summary");
    summary.append(element("span", row.id, "caseid"), element("span", row.status, "tag " + row.status.toLowerCase().replace(" ", "-")),
                   element("span", row.observation));
    const info = element("dl");
    for (const [key, value] of [["Area", row.group], ["Procedure", row.action], ["Pass rule", row.rule],
                               ["Evidence", row.record], ["Source", row.plan]]) {
      info.append(element("dt", key), element("dd", value));
    }
    wrapper.append(summary, info);
    return wrapper;
  }
  function render(nextPage) {
    const terms = search.value.trim().toLowerCase().split(/\s+/);
    const relevant = records.filter(row => (!areas.value || row.group === areas.value) && terms.every(term => row.words.includes(term)));
    const include = name => name === "All" ? relevant : relevant.filter(row => row.status === name);
    filters.forEach((key, i) => {
      buttons[i].setAttribute("aria-pressed", key === status);
      buttons[i].lastChild.textContent = include(key).length;
    });
    const result = include(status);
    const total = Math.ceil(result.length / pagesize);
    page = Math.max(0, Math.min(nextPage, total - 1));
    const offset = page * pagesize;
    byId("found").textContent = result.length ? "Showing " + (offset + 1) + "–" + Math.min(offset + pagesize,result.length) +
      " of " + result.length + (result.length === 1 ? " case" : " cases") : "No cases match. Try a different area or reset the filters.";
    byId("cases").replaceChildren(...result.slice(offset, offset + pagesize).map(testRow));
    byId("prior").disabled = page === 0;
    byId("more").disabled = page === total - 1;
    byId("page").textContent = "Page " + (page + 1) + " of " + total;
    byId("paging").hidden = total <= 1;
  }
  function move(direction) {
    render(page + direction);
    const title = byId("cases").querySelector("summary");
    title.focus({preventScroll:true});
    byId("found").scrollIntoView({block:"start"});
  }
  byId("prior").onclick = () => move(-1);
  byId("more").onclick = () => move(1);
  byId("clear").onclick = () => { status = "All"; search.value = ""; areas.value = ""; render(0); };
  areas.onchange = search.oninput = () => render(0);
  render(0);
})();
