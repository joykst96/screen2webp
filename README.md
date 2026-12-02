<div align="center">

<img src="assets/icon.svg" width="88" alt="">

# screen2webp

**Record a region of your screen as a tiny animated WebP.**<br>
Built for the short "click here, then here" clips that go into forum posts, docs and issues.

**English** · [한국어](README.ko.md)

<img src="docs/demo.en.webp" width="760" alt="Picking a region, adjusting it, recording, and stopping with F9">

<sub>Recorded with screen2webp itself — 18.5 s · 210 frames · 920×820 · <b>513 KB</b></sub>

</div>

## Why

A screen clip for a post has to behave like an image: paste it, and it plays. GIF does that but is limited to 256 colors and gets large quickly; video files are small, but most post editors won't embed them like an image.

Animated WebP is full color, plays wherever an image does, and — recorded the way screen2webp records it — stays small. This is the clip that was saved in the demo above:

<div align="center">

<img src="docs/result.en.webp" width="560" alt="The recorded clip: an animation test page">

<sub>7.8 s · 53 frames · 832×552 · <b>93 KB</b></sub>

</div>

## Highlights

<table>
<tr><td width="170"><b>Small files</b></td><td>A frame is written only when the screen actually changed, and only the changed pixels go into it. A still screen costs nothing, however long it lasts.</td></tr>
<tr><td width="170"><b>Real timing</b></td><td>Each frame carries the time that really passed, so playback runs at the speed you worked — no fixed frame rate to tune.</td></tr>
<tr><td width="170"><b>Fast to save</b></td><td>Frames are encoded on all cores and merged without re-encoding: 74 frames at 920×656 take 0.44 s instead of 2.42 s.</td></tr>
<tr><td width="170"><b>Lossless stills</b></td><td>The same picker takes a pixel-exact screenshot: lossless WebP, about 30% smaller than PNG, copied to the clipboard as it is saved.</td></tr>
<tr><td width="170"><b>Nothing in the shot</b></td><td>The red border and the stop bar always sit outside the region. The picker dims the screen like the Windows Snipping Tool and lets you fix the region before recording.</td></tr>
<tr><td width="170"><b>One 2 MB file</b></td><td>A single native executable. No runtime and no installer; nothing runs in the background unless you turn on the tray icon and its global shortcuts.</td></tr>
</table>

## How it stays small

<img src="docs/why-small.en.svg" alt="Fixed-interval recording keeps 24 frames; screen2webp keeps 9 and stores only the changed pixels">

1. **Only changed moments become frames.** The screen is checked a few times a second (`--fps`, 8 by default). If every pixel equals the previous frame, nothing is kept — the previous frame simply lasts longer.
2. **Real elapsed time is the frame duration.** There is no fixed frame rate in the file, so raising `--fps` makes motion smoother without making an idle screen any bigger.
3. **Only changed pixels are stored.** The region is captured pixel for pixel, so the background is identical between frames and libwebp (`minimize_size`) keeps just the part that differs.

So the size is set not by how long you record, but by **how much of the area changes, and how often**.

- Small: clicking buttons, opening menus, typing, progress bars.
- Larger: scrolling, dragging windows, big images changing at once, video. Narrow the region or lower `--fps` for those.

Measured on a 920×900 region: 15 s of a dialog opening and closing ≈ 600 KB; 8 s of an image being generated ≈ 480 KB; 28 s of three images changing ≈ 500 KB. On a 419×546 region, 8 s of ticking a box and pressing a button = 85 KB.

## Saving is fast

<img src="docs/parallel.en.svg" alt="Frames are split into chunks of four, encoded by one worker per core, and merged into one file without re-encoding">

Encoding animated WebP compactly means processing the frames one after another, which is slow. screen2webp hands chunks of four frames to one worker per core. Each worker is first fed the last frame of the previous chunk, so even the first frame of a chunk is stored as a difference; the encoded chunks are then copied into one file as they are.

Encoding time on 8 cores / 16 threads:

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

It has no console window, so double-clicking it does not open a terminal. Make a shortcut to it, or turn on **Stay in the background** in the settings and start it with a shortcut. If you plan to start it with Windows, first move it out of Downloads to a folder where it can stay — the shortcut points at that path.

**Build it yourself** with [Rust](https://rustup.rs) instead:

```powershell
cargo build --release
```

This produces `target\release\screen2webp.exe`. The icon is embedded when the Windows SDK resource compiler (`rc.exe`) is available; without it the build still works, just without an icon.

## How to use

<img src="docs/flow.en.svg" alt="Start, pick a region, then either adjust and record a video or capture an image instantly">

1. **Start it** — double-click, a global hotkey, or the tray icon. The screen dims and a bar appears at the top center, like the Windows Snipping Tool (Win+Shift+S).
2. **Choose what to make** on the left of the bar: **Video** (default) or **Image**; Tab switches between them. Then choose how to pick: **Rectangle** (drag), **Window** (click a window), **Full screen** (click a monitor) or **Last region**. Keys 1 · 2 · 3 switch the picking method; Esc or right-click cancels. The gear on the right of the bar opens the settings, and closing them returns to the picker.
3. **Image**: the shot is taken the moment you finish picking (when you release the drag, or click a window, a monitor or **Last region**), with no confirmation. It is saved as lossless WebP and copied to the clipboard, ready for Ctrl+V.
4. **Video**: picking does not start recording. The region gets handles and a **● Record** bar, so you can adjust it first:
   - Drag inside to move it, drag an edge or corner to resize it, or drag outside to pick again.
   - Arrow keys move it by 1 px (10 px with Shift); Ctrl+arrows resize it by moving the right and bottom edges.
   - **− 8 fps +** (or the − / + keys) sets the frame rate: 2 · 4 · 5 · 8 · 10 · 12 · 15 · 20 · 24 · 30. The value is kept for next time.
5. **● Record** (or Enter) starts recording. A red border means recording; the border and the stop bar are outside the region and never appear in the clip. Stop with **F9** or **■ Stop**. The stop bar then shows the encoding progress ("Encoding… 12/85"), and when it is done, Explorer shows the file (this can be turned off in the settings).

<p>
<img src="docs/pick.en.png" width="49%" alt="The picker: mode bar on top, the region with handles, and the record bar">
<img src="docs/record.en.png" width="49%" alt="Recording: red border around the region and the stop bar below it">
</p>

Files go to `Pictures\screen2webp` (changeable per kind in the settings): `rec-date-time.webp` for clips, `img-date-time.webp` for stills. When started from a terminal, one line reports duration, frames, dimensions and size.

## Still images

- Pixel-exact: no scaling (`--max-width` does not apply), no quality loss, no mouse cursor.
- Lossless WebP is about 30% smaller than the PNG of the same screen (a 1920×1080 desktop: 367 KB in 0.7 s, vs 616 KB as PNG). Give a `.png` path if you need PNG: `screen2webp shot.png --image`.
- The clipboard holds the picture itself, not a file, and keeps it after the program exits.
- There is no adjust step for images. If the region is off, pick again. Switching between Video and Image while picking discards the selection and starts over.
- `--image` opens the picker with **Image** selected. `--image --last` and `--image --region X,Y,W,H` capture immediately without the picker.

## Settings and tray

<p>
<img src="docs/settings-light.en.png" width="49%" alt="Settings window, light theme">
<img src="docs/settings-dark.en.png" width="49%" alt="Settings window, dark theme">
</p>

Open the settings from the gear on the picker bar, from the tray menu, or with `screen2webp --settings`.

- **Image folder** and **Video folder**: where each kind is saved. **Change** picks a folder; **Default** goes back to `Pictures\screen2webp`. A path given on the command line wins.
- **Open folder when done**: whether Explorer opens and shows the saved file after a capture, set separately for images and videos (both on at first). Turn it off for images if you paste right after capturing, so Explorer does not take focus. `--no-open` always suppresses it.
- **Stay in the background**: saving with this on adds a tray icon (four white corners and a red dot on a dark square) and starts listening for the shortcuts; saving with it off quits.
- **Image shortcut** and **Video shortcut** (default Ctrl+Shift+F10 and Ctrl+Shift+F9): click the field, then press the keys. Letters and digits need Ctrl or Alt; F1–F24 work alone. F9 alone is reserved for stopping a recording. **Clear** turns a shortcut off (the field then reads **None**). Esc cancels while a field is waiting for a key.
- **Theme**: **Auto** follows the Windows app mode, or choose **Light** or **Dark**. It colors this window only — the picker and the recording bars are always dark.
- **Language**: **Auto** (Korean on a Korean Windows, English everywhere else), **한국어** or **English**. It applies to whatever you open after saving; a copy already running in the tray restarts itself, so its menu and notifications switch too.
- Nothing changes until **Save** (Enter). **Cancel** (Esc) or closing the window leaves everything as it was.

While it runs in the tray:

- A shortcut opens the picker (the image shortcut opens it with **Image** selected). From there it works the same as when you double-click the program.
- Clicking the tray icon opens the picker; right-clicking opens a menu (**Record video** · **Capture image** · **Settings** · **Quit**).
- When a capture finishes, a notification shows the file name, size and folder. Click it to reveal the file. Errors show up there too. If **Open folder when done** is on for that kind, Explorer opens as well.
- If another program already owns a shortcut, a notification says so at startup; pick another key in the settings.
- If **Stay in the background** is on but the tray copy is not running, opening the picker once starts it again.

To start it with Windows, put a shortcut to `screen2webp.exe --tray` in the Startup folder (`shell:startup`).

Settings live in `~/.screen2webp-settings.json`. The environment variable `SCREEN2WEBP_LANG` (`en` or `ko`) overrides the language setting — handy for scripts (PowerShell: `$env:SCREEN2WEBP_LANG = 'en'`).

## Options

| Option | What it does | Default |
|---|---|---|
| `<file or folder>` | Where to save (`.webp`; `.png` also works for images) | the folder from the settings, or `Pictures\screen2webp` |
| `--image` | Capture one lossless image instead of recording; also copied to the clipboard | |
| `--last` | Reuse the last region and start right away, no picker | |
| `--region X,Y,W,H` | Give the region in screen pixels and start right away, no picker | |
| `--seconds N` | Stop by itself after N seconds | until you stop it |
| `--key ctrl+alt+r` | Stop hotkey | F9 |
| `--max-width N` | Scale down if wider than N (0 = never) | 920 |
| `--max-still N` | Shorten idle stretches to N seconds | 0 (real time) |
| `--fps N` | How many times a second the screen is checked, at most. In the picker, the record bar starts at this value (if omitted, at the value you last chose there) | 8 |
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
- The stop bar goes below the region; when there is no room, it moves above, then right, then left, then to another monitor. If the region covers every monitor, there is no bar and F9 is the only way to stop.
- A region that reaches off-screen is clipped to the visible part. If `--last` points entirely off-screen after a monitor change, it refuses to start and says so.
- Moments when the screen cannot be captured (lock screen and the like) are skipped and recording continues afterwards; the previous frame simply lasts longer (`--max-still` can shorten it).
- On a scaled monitor the physical pixels are captured (text is 1.5× at 150%). Clips wider than 920 px are scaled down unless `--max-width 0`.
- If another program owns F9 as a global hotkey, the stop button loses its `(F9)` label. Use the button or pick another key with `--key`.
- Because it has no console window, a terminal gets the prompt back immediately. To wait for it in a script, read its output (`screen2webp.exe … | Out-Host`, or `subprocess.run` in Python).
- Parallel encoding uses more memory (about 300–340 MB at peak for 920×900 on 16 threads).

## License

MIT — see [LICENSE](LICENSE).
