"""Keep independent timing jobs from loading the same Linux host at once."""
from contextlib import contextmanager
import os
from pathlib import Path
import stat
import sys
import tempfile


@contextmanager
def exclusive_trial(*, recording=True):
    """Serialize measurements across checkouts. Leave audits and native runners alone.

    The owner holds a kernel lock on the directory, with no PID file to
    expire. A short-lived Wine or Cargo child must never inherit the lock.
    """
    if not recording or sys.platform != "linux":
        yield
        return
    import fcntl
    path = Path(tempfile.gettempdir()) / f"mirelle-bench-{os.geteuid()}"
    path.mkdir(mode=0o700, exist_ok=True)
    fd = os.open(path, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW | os.O_CLOEXEC)
    try:
        owner = os.fstat(fd)
        if owner.st_uid != os.geteuid() or stat.S_IMODE(owner.st_mode) & 0o077:
            raise PermissionError("Expected a private benchmark directory")
        try:
            fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            print("Waiting for another Mirelle benchmark to finish before starting the timer.", flush=True)
            fcntl.flock(fd, fcntl.LOCK_EX)
        yield
    finally:
        os.close(fd)

