<div align="center">

<img src="assets/icon.svg" width="88" alt="">

# screen2webp

**Record a region of your screen as a tiny animated WebP.**<br>
Built for the short "click here, then here" clips that go into forum posts, docs and issues.

**English** · [한국어](README.ko.md)

<img src="docs/demo.en.webp" width="760" alt="Picking a region, adjusting it, recording, and stopping with F9">

<sub>Recorded with screen2webp itself — 17 s · 189 frames · 920×820 · <b>255 KB</b></sub>

</div>

## Why

A screen clip for a post has to behave like an image: paste it, and it plays. GIF does that but is limited to 256 colors and gets large quickly; video files are small but most editors won't inline them.

Animated WebP is full color, plays wherever an image does, and — recorded the way screen2webp records it — stays small. This is the clip that was saved in the demo above:

<div align="center">

<img src="docs/result.en.webp" width="560" alt="The recorded clip: a settings panel being operated">

<sub>7.4 s · 44 frames · 832×552 · <b>31 KB</b></sub>

</div>

## Highlights

<table>
<tr><td width="170"><b>Small files</b></td><td>A frame is written only when the screen actually changed, and only the changed pixels go into it. A still screen costs nothing, however long it lasts.</td></tr>
<tr><td width="170"><b>Real timing</b></td><td>Each frame carries the time that really passed, so playback runs at the speed you worked — no fixed frame rate to tune.</td></tr>
<tr><td width="170"><b>Fast to save</b></td><td>Frames are encoded on all cores and merged without re-encoding: 74 frames at 920×656 take 0.44 s instead of 2.42 s.</td></tr>
<tr><td width="170"><b>Lossless stills</b></td><td>The same picker takes a pixel-exact screenshot: lossless WebP, about 30% smaller than PNG, copied to the clipboard as it is saved.</td></tr>
<tr><td width="170"><b>Nothing in the shot</b></td><td>The red border and the stop bar always sit outside the region. The picker dims the screen like the Windows Snipping Tool and lets you fix the region before recording.</td></tr>
<tr><td width="170"><b>One 2 MB file</b></td><td>A single native executable. No runtime, no installer, no background service unless you turn on the tray icon and its global hotkeys.</td></tr>
</table>

## How it stays small

<img src="docs/why-small.en.svg" alt="Fixed-interval recording keeps 24 frames; screen2webp keeps 9 and stores only the changed pixels">

1. **Only changed moments become frames.** The screen is checked a few times a second (`--fps`, 8 by default). If every pixel equals the previous frame, nothing is kept — the previous frame simply lasts longer.
2. **Real elapsed time is the frame duration.** There is no fixed frame rate in the file, so raising `--fps` makes motion smoother without making an idle screen any bigger.
3. **Only changed pixels are stored.** The region is captured pixel for pixel, so the background is identical between frames and libwebp (`minimize_size`) keeps just the part that differs.

So the size is set not by how long you record, but by **how much of the area changes, and how often**.

- Small: clicking buttons, opening menus, typing, progress bars.
- Larger: scrolling, dragging windows, big images changing at once, video. Narrow the region or lower `--fps` for those.

Measured on a 920×900 region: 15 s of a dialog opening and closing ≈ 600 KB; 8 s of an image being generated ≈ 480 KB; 28 s of three images changing ≈ 500 KB; 8 s of ticking a box and pressing a button at 419×546 = 85 KB.

## Saving is fast

<img src="docs/parallel.en.svg" alt="Frames are split into chunks of four, encoded by one worker per core, and merged into one file without re-encoding">

Encoding animated WebP well is slow when done frame after frame. screen2webp hands chunks of four frames to one worker per core. Each worker is first fed the last frame of the previous chunk, so even the first frame of a chunk is stored as a difference; the encoded chunks are then copied into one file as they are.

Time to encode, 8 cores / 16 threads:

| Clip | Single thread | Parallel | File |
|---|---:|---:|---:|
| 74 frames · 920×656 | 2.42 s | **0.44 s** | 1173 KB |
| 42 frames · 740×608 | 0.52 s | **0.16 s** | 150 KB |
| 52 frames · 453×506 | 0.76 s | **0.14 s** | 330 KB |
| 60 frames · 920×900 | 1.09 s | **0.30 s** | 204 KB |
| 300 frames · 920×900, busy screen | 7.04 s | **1.49 s** | 944 KB |

The parallel result decodes to the same video: same frame count and durations, file size within 0.1%, PSNR within 0.1 dB.

## Get it

Windows 10 / 11, 64-bit. Download `screen2webp.exe` from the [latest release](https://github.com/joykst96/screen2webp/releases/latest) and run it — a single file, no installer and no runtime. The file is not code-signed, so Windows SmartScreen may warn the first time you run it ("More info" → "Run anyway"); the release notes list its SHA-256.

It is a windowless program: double-click it, make a shortcut to it, or let it live in the tray. If you plan to start it with Windows, first move it out of Downloads to a folder where it can stay — the shortcut points at that path.

**Build it yourself** with [Rust](https://rustup.rs) instead:

```powershell
cargo build --release
```

This produces `target\release\screen2webp.exe`. The icon is embedded when the Windows SDK resource compiler (`rc.exe`) is available; without it the build still works, just without an icon.

## How to use

<img src="docs/flow.en.svg" alt="Start, pick a region, then either adjust and record a video or capture an image instantly">

1. **Start it** — double-click, a global hotkey, or the tray icon. The screen dims and a bar appears at the top, like the Windows Snipping Tool (Win+Shift+S).
2. **Choose what to make** on the left of the bar — **Video** (default) or **Image**; Tab switches. Then choose how to pick: **Rectangle** (drag), **Window** (click a window), **Full screen** (click a monitor), or **Last region**. Keys 1 · 2 · 3 switch the mode; Esc or right-click cancels.
3. **Image**: the shot is taken the moment you finish picking. It is saved as lossless WebP and copied to the clipboard, ready for Ctrl+V.
4. **Video**: picking does not start recording. The region gets handles and a **● Record** bar, so you can fix it first:
   - drag inside to move, drag an edge or corner to resize, drag outside to pick again;
   - arrow keys move by 1 px (Shift: 10 px), Ctrl+arrows resize;
   - **− N fps +** (or the − / + keys) sets the frame rate: 2 · 4 · 5 · 8 · 10 · 12 · 15 · 20 · 24 · 30. It is remembered.
5. **● Record** (or Enter) starts. A red border means recording; the border and the stop bar are outside the region and never appear in the clip. Stop with **F9** or **■ Stop**.

<p>
<img src="docs/pick.en.png" width="49%" alt="The picker: mode bar on top, the region with handles, and the record bar">
<img src="docs/record.en.png" width="49%" alt="Recording: red border around the region and the stop bar below it">
</p>

Files go to `Pictures\screen2webp` (changeable per kind in the settings): `rec-date-time.webp` for clips, `img-date-time.webp` for stills. When started from a terminal, one line reports duration, frames, dimensions and size.

## Still images

- Pixel-exact: no scaling (`--max-width` does not apply), no quality loss, no mouse cursor.
- Lossless WebP is about 30% smaller than the PNG of the same screen (a 1920×1080 desktop: 367 KB vs 616 KB). Give a `.png` path if you need PNG: `screen2webp shot.png --image`.
- The clipboard holds the picture itself, not a file, and keeps it after the program exits.
- There is no adjust step for images. If the region is off, pick again.
- `--image` opens the picker with **Image** selected. `--image --last` and `--image --region X,Y,W,H` capture immediately without the picker.

## Settings and tray

<p>
<img src="docs/settings-light.en.png" width="49%" alt="Settings window, light theme">
<img src="docs/settings-dark.en.png" width="49%" alt="Settings window, dark theme">
</p>

Open the settings from the gear on the picker bar, from the tray menu, or with `screen2webp --settings`.

- **Image folder** and **Video folder**: where each kind is saved. **Change** picks a folder; **Default** goes back to `Pictures\screen2webp`. A path given on the command line wins.
- **Open folder when done**, separately for images and videos. Turn it off for images if you paste right after capturing, so Explorer does not take focus. `--no-open` always suppresses it.
- **Stay in the background**: adds a tray icon and listens for the shortcuts.
- **Image shortcut** and **Video shortcut** (default Ctrl+Shift+F10 and Ctrl+Shift+F9): click the field, then press the keys. Letters and digits need Ctrl or Alt; F1–F24 work alone. F9 alone is reserved for stopping a recording. **Clear** turns a shortcut off.
- **Theme**: **Auto** follows the Windows app mode, or choose **Light** or **Dark**. It colors this window only — the picker and the recording bars are always dark.
- **Language**: **Auto** (Korean on a Korean Windows, English everywhere else), **한국어** or **English**. It applies to whatever you open after saving; a copy already staying in the tray restarts itself to pick it up.
- Nothing changes until **Save** (Enter). **Cancel** (Esc) or closing the window leaves everything as it was.

While it stays in the tray:

- a shortcut opens the picker (the image shortcut opens it with **Image** selected);
- clicking the tray icon opens the picker; right-clicking shows a menu (record video · capture image · settings · quit);
- a notification shows the file name, size and folder when a capture finishes — click it to reveal the file. Errors show up there too;
- if another program already owns a shortcut, a notification says so at startup.

To start it with Windows, put a shortcut to `screen2webp.exe --tray` in the Startup folder (`shell:startup`).

Settings live in `~/.screen2webp-settings.json`. The environment variable `SCREEN2WEBP_LANG` (`en` or `ko`) overrides the language setting — handy for scripts (PowerShell: `$env:SCREEN2WEBP_LANG = 'en'`).

## Options

| Option | What it does | Default |
|---|---|---|
| `<file or folder>` | Where to save (`.webp`; `.png` also works for images) | the folder from the settings, or `Pictures\screen2webp` |
| `--image` | Capture one lossless image instead of recording; also copied to the clipboard | |
| `--last` | Reuse the last region, no picker | |
| `--region X,Y,W,H` | Give the region in screen pixels, no picker | |
| `--seconds N` | Stop by itself after N seconds | until you stop it |
| `--key ctrl+alt+r` | Stop hotkey | F9 |
| `--max-width N` | Scale down if wider than N (0 = never) | 920 |
| `--max-still N` | Shorten idle stretches to N seconds | 0 (real time) |
| `--fps N` | How many times a second the screen is checked, at most | 8, or the value last chosen in the picker |
| `--quality N` | Quality 0–100 | 78 |
| `--lead N` / `--tail N` | Cap on how long the first frame is shown / how long the last frame is held | 0.8 / 2.5 |
| `--no-cursor` / `--no-clicks` | Do not draw the cursor / the red ring while a button is held | drawn |
| `--frames` | Also keep the frames as PNG (for checking) | |
| `--no-ui` | No border or stop bar (with `--region` and `--seconds`, for scripts) | |
| `--no-open` | Do not open Explorer afterwards | follows the settings |
| `--settings` | Open the settings window | |
| `--tray` | Stay in the background (tray icon and hotkeys) | |

## Good to know

- The cursor is not part of a screen capture, so an arrow is drawn in. The real cursor shape (hand, I-beam) is not reproduced.
- The stop bar goes below the region, or above → right → left → another monitor when there is no room. If the region covers every monitor, there is no bar and F9 is the only way to stop.
- A region that reaches off-screen is clipped to the visible part. If `--last` points entirely off-screen after a monitor change, it refuses to start and says so.
- Moments when the screen cannot be captured (lock screen and the like) are skipped; recording continues afterwards.
- On a scaled monitor the physical pixels are captured (text is 1.5× at 150%). Clips wider than 920 px are scaled down unless `--max-width 0`.
- If another program owns F9 as a global hotkey, the stop button loses its `(F9)` label. Use the button or pick another key with `--key`.
- Being a windowless program, it returns the prompt immediately when started from a terminal. To wait for it in a script, read its output (`screen2webp.exe … | Out-Host`, or `subprocess.run` in Python).
- Parallel encoding uses more memory (about 300–340 MB at peak for 920×900 on 16 threads).

## License

MIT — see [LICENSE](LICENSE).
