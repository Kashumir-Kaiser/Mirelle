"""Select only measurements with configured output paths in a combined GUI run."""
import os
import sys


OUTPUTS = {
    "MIRELLE_COVER_REPLAY": "b06_cover_replay",
    "MIRELLE_DIAGNOSTIC_TRIALS": "d10_matched_progress_and_cancel",
    "MIRELLE_DROP_TEST": "b04_drop_to_responsive_cancel_and_native_counts",
    "MIRELLE_FIELD_PAIR": "b05_standalone_field",
    "MIRELLE_PASTE_TEST": "b05_private_clipboard_paste_undo_and_approval",
    "MIRELLE_PRESENTATION": "b06_presented_frames",
    "MIRELLE_PROFILE_SET": "b01_b16_launch_comparison",
    "MIRELLE_RESULT_WINDOW": "b06_saved_result_window",
    "MIRELLE_SETTLED": "b03_d10_settled_states",
    "MIRELLE_STARTUP": "b01_warm_launch_and_picker",
    "MIRELLE_TIMED_CLIPS": "b06_submissions",
    "MIRELLE_UI_KEYS": "b05_keyboard_range_sizes",
    "MIRELLE_UI_STRESS": "b05_b07_cycles_and_input",
}


def exclusions(env):
    return ["--skip=" + case for name, case in OUTPUTS.items() if not env.get(name)]


if __name__ == "__main__":
    if sys.argv[1:] not in ([], ["--base"]):
        raise SystemExit("Use --base to run the ordinary desktop tests without measurement sessions.")
    for rule in exclusions({} if "--base" in sys.argv else os.environ):
        print(rule)
