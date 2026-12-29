# Local development and test host limits

This page records what cannot be run in the unprivileged chat VM, with the
exact failing condition, so the next person does not repeat it, and the CI
substitute that does run the check.

## Desktop window under Xvfb in the local chat VM

The local chat VM cannot run the desktop `winit` window under Xvfb.

Exact failing condition:

- `/usr/share/X11/xkb` is missing. `libxkbcommon` (used by `winit` on X11)
  needs the XKB data files there before it can create a window.
- The package that provides them is `xkb-data`, and the chat VM has no root,
  so `sudo apt-get install -y xkb-data` cannot be run.
- With the data missing, `xvfb-run -a ./terrane-app --smoke ...` and
  `xvfb-run -a cargo test -p terrane-app --test window_pixel` fail before a
  frame is presented. Installing only `xvfb` is not enough; `xkb-data`
  (plus `libxkbcommon0` and `libxkbcommon-x11-0`) is also needed.
- The VM also has no hardware GPU; any window test here would use software
  Vulkan (Mesa lavapipe).

Do not try to install system packages or run the window test in the chat VM.
Use the CI job instead.

CI substitute (`.github/workflows/ci.yml`, job
`Window pixel baseline (Xvfb)`, `ubuntu-24.04`):

- Installs `mesa-vulkan-drivers libvulkan1 xvfb xkb-data libxkbcommon-x11-0
  libxkbcommon0 libx11-xcb1 libxcursor1 libxrandr2 libxi6` and checks
  `test -d /usr/share/X11/xkb`.
- Runs `xvfb-run -a -s "-screen 0 1600x1000x24" cargo test -p terrane-app
  --locked --test window_pixel -- --test-threads=1 --nocapture` with
  `TERRANE_REQUIRE_DISPLAY=1`, `TERRANE_REQUIRE_GPU=1` and the lavapipe Vulkan
  ICD (`VK_ICD_FILENAMES` / `VK_DRIVER_FILES` =
  `/usr/share/vulkan/icd.d/lvp_icd.json`).
- Uploads the `window-pixel` artifact: the captured real window frame,
  golden and diff images and the compare log.
- The golden `crates/terrane-app/tests/golden/window-1440x900-dark.png` came
  from the first CI run of this job on an ubuntu-24.04 runner with llvmpipe
  (LLVM 20.1.2, Vulkan software renderer, surface format Bgra8UnormSrgb);
  it was not produced in the chat VM.
- The job compares pixels on software Vulkan only. No hardware GPU pixel
  baseline exists. The Windows desktop job (`Desktop tests (Windows)`, if
  present in `ci.yml`) runs the desktop tests and the pixel snapshot format
  check on `windows-latest`; it does not compare pixels against the Linux
  golden. macOS has no desktop test job.

Other browser evidence that is CI-only: Playwright Firefox and WebKit cannot
create a WebGL context in the local chat VM (Firefox launches without WebGL;
WebKit is reported in `web/checks/webkit.json` with `untested: true` there).
CI runs both under Xvfb on ubuntu-24.04 with software GL, recorded separately
from Chromium in `firefox.json` and `webkit.json`. Linux WebKit is not Safari
on macOS or iOS, and those stay untested.
