# Wayland / Hyprland Manual Smoke Checklist (T-P8-09 / D9)

> **Note:** Per Decision D9, automated GUI evals (`H1–H10`, `G4`, `I1`, `I9`) target isolated **X11 (`Xvfb` + `at-spi2-core` + `xdotool`)** environments. Do **not** report X11 eval pass rates as Wayland results. Run this manual checklist on the host Hyprland/Wayland session.

## Preconditions
- `fam-desktop` built (`cargo build -p fam-desktop`)
- `hyprctl` available in `$PATH` (`HYPRLAND_INSTANCE_SIGNATURE` set)

## Checklist
- [ ] **1. App Discovery (`apps_list` / `apps_search`)**: Confirm `.desktop` entries from `/usr/share/applications` and `~/.local/share/applications` resolve cleanly without shell execution.
- [ ] **2. Window Listing (`windows_list`)**: Confirm `hyprctl clients -j` returns active Hyprland windows with workspace IDs and titles.
- [ ] **3. App Launch (`app_open`)**: Launch an allowlisted app via argv array (e.g., `fx-calc` or text editor) and verify its window appears.
- [ ] **4. Focus Guard (G4)**: Confirm `isGuardedFocusWindow()` blocks synthetic input when a terminal (`kitty`, `alacritty`, `ghostty`), `sudo` prompt, or `polkit` dialog is focused.
- [ ] **5. Graceful Close**: Close the launched app window cleanly and verify no orphan process remains.
