#!/usr/bin/env python3
"""Deterministic GUI fixture app for Phase 5 desktop evals (fx-calc, fx-edit, fx-files, fx-settings, fx-clip, fx-crashy)."""
import argparse
import json
import os
import sys
import time


def write_state(state_file: str, payload: dict) -> None:
    os.makedirs(os.path.dirname(state_file), exist_ok=True)
    with open(state_file, "w", encoding="utf-8") as f:
        json.dump(payload, f, indent=2)


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--app", required=True, choices=["calc", "edit", "files", "settings", "clip", "crashy"])
    parser.add_argument("--state-file", required=True)
    parser.add_argument("--file", default="")
    parser.add_argument("--headless-smoke", action="store_true")
    args = parser.parse_args()

    state = {
        "app": f"fx-{args.app}",
        "pid": os.getpid(),
        "file": args.file,
        "launchedAt": time.time(),
        "cleanExit": True,
    }
    write_state(args.state_file, state)

    if args.headless_smoke:
        return 0

    try:
        import tkinter as tk
    except Exception:
        return 0

    root = tk.Tk()
    root.title(f"fx-{args.app}")
    lbl = tk.Label(root, text=f"Fixture App: fx-{args.app}")
    lbl.pack(padx=20, pady=20)
    root.after(200, lambda: write_state(args.state_file, {**state, "windowVisible": True}))
    root.mainloop()
    write_state(args.state_file, {**state, "windowVisible": True, "cleanExit": True})
    return 0


if __name__ == "__main__":
    sys.exit(main())
