# Frosted open panel + uninstall notes — design

Date: 2026-12-13
Status: awaiting approval (no code written yet)
Scope: small change to the Tweaked WindyLand build

## Intent and why

When WindyLand's notch opens on hover, the expanded panel should get the
frosted-glass look of OpenPixel 0.5.150 (`%LOCALAPPDATA%\Programs\OpenPixel`):
a rounded, dark, translucent-looking surface with the desktop blurred behind
it, matching the reference screenshot.

Second, smaller ask: make sure the tweaked repo can be uninstalled. It already
can — `windyland.exe --uninstall` (`src/uninstall.rs`) is wired to the tray
menu, removes startup, closes the app, optionally deletes data, and hands over
to Inno's `unins000.exe` (or self-deletes a copied exe). A standalone script
would duplicate that, so the plan is to document it (README + release notes)
instead of shipping a redundant `uninstall.ps1`.

## Goals

- Expanded (hover-open) panel draws a frozen, blurred snapshot of the screen
  behind it, dimmed by a dark tint, blended into the existing rounded
  silhouette.
- No DWM acrylic (not available to `UpdateLayeredWindow`) and no per-frame
  screen capture.
- Graceful fallback to today's opaque black if capture or bitmap creation
  fails; hit-testing and behavior unchanged.
- New Settings > General toggle "Frosted when open" (persisted).
- README "This fork" section: features, one-line install, uninstall.

## Non-goals

- Live blur of moving windows/video behind the panel. A live capture from the
  same window would capture WindyLand itself (feedback), so the backdrop is a
  snapshot taken at open (same trade-off as most notch apps).
- Recreating OpenPixel's pill/filter layout inside WindyLand's clipboard tab.
- Toast, collapsed-notch, and menu-bar rendering stay as they are.

## Approaches considered

- A. Plain translucent tint, no blur. Cheapest, always live, but not frosted.
- B. Frozen frosted snapshot. Chosen. Closest to the reference; one capture
  per open; backdrop can go stale while open.
- C. Live frosted. Rejected: layered windows cannot use DWM acrylic, and
  live GDI capture would include WindyLand's own pixels.

## How it works (decided)

1. Capture: when the panel transitions to expanded (hover or click open),
   capture the panel's final screen rect with GDI (`GetDC(None)` +
   `CreateCompatibleBitmap` + `BitBlt SRCCOPY`, same pattern as
   `src/modules/snip.rs`). Physical pixels via `origin` and `scale`.
2. Blur: downscale 2x, two-pass box blur (radius ~14-16 DIP), upscale when
   drawn. One-off cost on open; target well under ~15 ms.
3. Draw: in `render()` (`src/app.rs:1358`), when expanded and the toggle is
   on, fill the notch geometry (`fill_geometry`) with the blurred bitmap
   (D2D B8G8R8A8, `ALPHA_MODE_IGNORE`, recreated on render-target `gen`
   changes), then draw `col::NOTCH` at ~0.50-0.58 alpha as the tint, then
   push the content layer exactly as now. Bitmap is anchored to the final
   panel rect so it stays stable while the open animation grows the
   silhouette.
4. The snapshot may include the collapsed pill or a dock bar behind the
   panel; blur plus tint hides this — accepted.
5. Invalidate on every open; no refresh while open. Moving the notch while
   expanded is not a scenario (drag closes or re-opens).
6. Fallback: missing/failed snapshot renders the current opaque NOTCH.
7. Settings: `frost_open` in `src/store.rs` (default off, consistent with
   `clear_idle`), new toggle row under "See-through when closed"
   (`src/app.rs:1774` area), selftest covers flipping and persistence like
   the 12-hour toggle test.
8. Docs: README section listing tweaks (see-through closed notch, hide over
   maximized, top-edge placement, frosted open panel), install one-liner,
   and uninstall (`windyland.exe --uninstall`, tray menu, Add/Remove
   Programs when installed via setup). Release notes get the same note.
9. Ship after verification: build with `.\build.ps1 -SkipInstaller`,
   isolated selftest, deploy to `%LOCALAPPDATA%\Programs\WindyLand`, visual
   check, then commit/push and refresh the release asset.

## Verification

- `cargo build --release` clean; selftest with `WINDYLAND_DATA_DIR` set and
  CWD `D:\WindyLand`: 0 FAIL.
- Manual: open over colorful wallpaper -> blurred backdrop, readable text;
  toggle off -> opaque as before; fullscreen still hides the notch; top-edge
  raise intact; multi-monitor/DPI move.
- Perf: temporary `dlog` timing for capture+blur, keep open cost < ~15 ms.

## Builder calls (proposed; can be changed)

- Tint alpha and blur radius tuned against the OpenPixel screenshot.
- Toggle default off (like "See-through when closed"); can be flipped to on
  if fresh installs should match this profile.
- No `uninstall.ps1`; documentation only (say so if you want the file).
- Whether to publish a new release/tag for this (and whether to also flip
  `clear_idle=1` / `update_check=0` defaults then).
