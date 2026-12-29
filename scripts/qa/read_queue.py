"""Verify one ordered classification for every sample, even when the classifier was late."""
from bisect import bisect_right
from summarize import ensure, table


def check(reads, timing):
    ensure(reads and len(reads) == len(timing), "Dropped or extra processing entry")
    finished = []
    longest_read = longest_gap = longest_check = backlog = 0
    last = 0
    for i, (sample, mark) in enumerate(zip(reads, timing, strict=True)):
        start, end = int(sample["start_us"]), int(sample["end_us"])
        begin, done = int(mark["checking_us"]), int(mark["checked_us"])
        ensure([int(mark[k]) for k in ("read", "start_us", "end_us")] == [i, start, end],
               "Processing a different screen sample")
        ensure(last <= start <= end <= begin <= done and (not finished or finished[-1] <= begin),
               "Out-of-order screen or processing clock")
        ensure(i < 64 or finished[i - 64] <= start, "Overwrote a pending image")
        if i:
            longest_gap = max(longest_gap, start - last)
        longest_read = max(longest_read, end - start)
        longest_check = max(longest_check, done - begin)
        backlog = max(backlog, i + 1 - bisect_right(finished, end))
        last = end
        finished.append(done)
    return dict(checked=len(finished), max_read_us=longest_read, max_gap_us=longest_gap,
                max_check_us=longest_check, peak_pending=backlog)


def audit(folder, info, reads):
    path = folder / "processing.csv"
    if "capture" not in info:
        ensure(not path.exists(), "Unmarked capture queue")
        return {}
    ensure(info["capture"] == "bounded-64" and path.is_file(), "Missing or unknown screen queue")
    return dict(processing=check(reads, table(path)))

def stall(folder, reads, delay_ms):
    # The second Look must actually be captured before the first
    # classification is returned. A delayed timestamp alone is insufficient.
    clocks = table(folder / "processing.csv")
    first = next((i for i, row in enumerate(reads) if int(row["frame"]) == 1), None)
    ensure(first is not None, "No first Look drawing")
    hold = clocks[first]
    end = int(hold["checked_us"])
    ensure(end - int(hold["checking_us"]) >= delay_ms * 1000 and
           any(int(row["frame"]) == 2 and int(row["end_us"]) < end for row in reads[first + 1:]),
           "No second Look captured while classification paused")

