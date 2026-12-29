"""B13 movement and accounting controls. No worker is needed for the fixtures."""
import json
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

import budgets
import pans


class Movements(unittest.TestCase):
    def setUp(self):
        where = TemporaryDirectory()
        self.addCleanup(where.cleanup)
        self.root = Path(where.name)
        for q in pans.QUALITIES:
            sub = self.root / f"quality-{q}"
            sub.mkdir()
            (sub / "quality.txt").write_text(str(q))
            (sub / "complete.csv").write_text(
                f"quality,prepare_us,verified,overlap_checks,return_checks\n{q},321001,20,186,186\n")
            with (sub / "rows.csv").open("w") as f:
                print("order,row,width,height,fit_us,actual_us,fit_live,actual_live,fit_calls,actual_calls", file=f)
                for i in range(21):
                    dims = "1024,1024" if i % 20 else "3000,4000"
                    fit = 4489216 if i % 20 else 4358144
                    print(f"{i},{i%20},{dims},471231,13000,{fit},4489216,1,0", file=f)
            with (sub / "pans.csv").open("w") as f:
                print("round,x,y,relative_x,jump_us,pan_us,return_us,peak_live,jump_calls,pan_calls,return_calls", file=f)
                for i in range(31):
                    for x,y in pans.POSITIONS:
                        offset = 64 if x < 1372 else -64
                        print(f"{i},{x},{y},{offset},160000,9900,9876,1703936,1,0,0", file=f)
        self.update()

    def update(self):
        results = [pans.session(self.root / f"quality-{q}", q) for q in pans.QUALITIES]
        (self.root / "summary.json").write_text(json.dumps(dict(lane="libjpeg-turbo", tile_edge=384, sha256="c"*64,
                worker_sha256="b"*64, harness_sha256="a"*64, sessions=results)))

    def test_jump_outliers_fail_only_the_correct_location_quality_and_direction(self):
        good = budgets.collect("pans", self.root)
        self.assertEqual((good["missed"], len(good["metrics"])), (0,57))
        with self.assertRaisesRegex(ValueError, "Windows decoder"):
            budgets.collect("pans", self.root, native=True)
        p = self.root / "quality-85/pans.csv"
        p.write_text(p.read_text().replace(",0,0,64,160000,", ",0,0,64,250001,", 3))
        with self.assertRaisesRegex(ValueError, "statistics changed"):
            budgets.collect("pans", self.root)
        self.update()
        miss = budgets.collect("pans", self.root)
        self.assertTrue(miss["failed"])
        self.assertEqual([(v["series"],v["metric"]) for v in miss["metrics"] if v["status"]=="miss"],
                         [("85","JPEG jump at 0,0 p95")])

    def test_cold_requests_warm_returns_and_twenty_file_publication_are_required(self):
        for key, before, after in [
            ("rows", "0,0,3000,4000", "0,1,3000,4000"),
            ("rows", "4358144", "4489216"),
            ("rows", ",4489216,1,0", ",4489216,0,0"),
            ("pans", "0,0,64,160000", "0,0,-64,160000"),
            ("pans", "160000", "0"),
            ("pans", "1703936", "8388609"),
            ("pans", ",1,0,0\n", ",1,1,0\n"),
            ("pans", ",1,0,0\n", ",0,0,0\n"),
            ("complete", "20,186,186", "19,186,186"),
            ("complete", "20,186,186", "20,186,185"),
        ]:
            p = self.root / f"quality-75/{key}.csv"
            text = p.read_text()
            self.assertIn(before,text)
            with self.subTest(before=before,after=after):
                p.write_text(text.replace(before, after, 1))
                with self.assertRaises(ValueError):
                    pans.session(p.parent, 75)
                p.write_text(text)
        p = self.root / "quality-90/pans.csv"
        p.write_text("\n".join(p.read_text().splitlines()[:-1]))
        with self.assertRaises(ValueError):
            pans.session(p.parent, 90)

    def counters(self, native=False):
        header = ("round,x,y,step,elapsed_us,parent_cpu_100ns,worker_cpu_100ns,"
                  "jobs,processes,peak_commit,read_bytes,written_bytes")
        for q in pans.QUALITIES:
            path = self.root / f"quality-{q}" / "counters.csv"
            with path.open("w") as f:
                print(header, file=f)
                for n in range(31):
                    for x, y in pans.POSITIONS:
                        for step, elapsed in enumerate((160000, 9900, 9876)):
                            worker = 0 if step else (9000000 if n == 0 else 1800000)
                            job = "1,1,4096,55006,10" if native and step == 0 else "-1,-1,-1,-1,-1"
                            print(f"{n},{x},{y},{step},{elapsed},12000,{worker},{job}", file=f)
        method = "job-object" if native else "getrusage"
        results = [pans.session(self.root / f"quality-{q}", q, method) for q in pans.QUALITIES]
        (self.root / "summary.json").write_text(json.dumps(dict(
            lane="WIC" if native else "libjpeg-turbo", sha256="c"*64, tile_edge=384, accounting=method,
            worker_sha256="b"*64, harness_sha256="a"*64, sessions=results)))

    def test_jump_cpu_excludes_warmup_and_can_exceed_elapsed(self):
        self.counters()
        row = pans.audit(self.root)[0]["cpu"]["0,0"]
        self.assertEqual(row["jump"]["worker_ms"], dict(n=30, median=180, p95=180, max=180))
        self.assertEqual(row["pan"]["worker_ms"]["max"], 0)
        self.assertEqual(row["return"]["broker_ms"]["median"], 1.2)
        self.assertEqual(budgets.collect("pans", self.root)["missed"], 0)

    def test_cache_hits_cannot_consume_worker_cpu(self):
        self.counters()
        p = self.root / "quality-75/counters.csv"
        text = p.read_text()
        for before, after in [
            ("0,0,0,1,9900,12000,0,", "0,0,0,1,9900,12000,10,"),
            ("0,0,0,2,9876,12000,0,", "0,0,0,2,9876,12000,10,"),
            ("0,0,0,2,9876,", "0,0,0,2,9877,"),
            ("0,0,0,1,9900,", "0,0,0,2,9900,"),
            ("0,0,0,0,160000,", "1,0,0,0,160000,"),
            (",9000000,", ",0,"), (",12000,", ",-1,"),
            ("-1,-1,-1,-1,-1", "1,1,4096,55006,10"),
        ]:
            with self.subTest(before=before, after=after):
                self.assertIn(before, text)
                p.write_text(text.replace(before, after, 1))
                with self.assertRaises(ValueError):
                    pans.audit(self.root)
        p.write_text("\n".join(text.splitlines()[:-1]))
        with self.assertRaisesRegex(ValueError, "558 records"):
            pans.audit(self.root)
        p.rename(p.with_suffix(".missing"))
        with self.assertRaisesRegex(ValueError, "counter files"):
            pans.audit(self.root)

    def test_native_job_memory_is_required_for_each_uncached_jump(self):
        self.counters(native=True)
        row = pans.audit(self.root, native=True)[0]["cpu"]["5,3721"]
        self.assertEqual(row["jump"]["peak_commit"], 4096)
        p = self.root / "quality-75/counters.csv"
        text = p.read_text()
        for value in ("2,2,4096,55006,10", "1,1,805306369,55006,10", "-1,-1,-1,-1,-1", "1,0,1,0,0"):
            p.write_text(text.replace("1,1,4096,55006,10", value, 1))
            with self.assertRaises(ValueError):
                pans.audit(self.root, native=True)

    def test_pan_accounting_must_match_the_decoder_and_summary(self):
        self.counters()
        path = self.root / "summary.json"
        summary = json.loads(path.read_text())
        path.write_text(json.dumps(dict(summary, accounting="job-object")))
        with self.assertRaisesRegex(ValueError, "decoder"):
            pans.audit(self.root)
        summary["sessions"][0]["cpu"]["0,0"]["jump"]["worker_ms"]["p95"] += 1
        path.write_text(json.dumps(summary))
        with self.assertRaisesRegex(ValueError, "statistics changed"):
            pans.audit(self.root)

