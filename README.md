# Mihon Manager

A desktop app (Tauri 2 + Vue 3 + Rust) that turns a folder of downloaded
doujinshi into a library the **local source of Mihon / Aniyomi** can read:

- **scan** the library: every doujinshi, its chapters, page count, cover and
  `ComicInfo.xml` status;
- **write the metadata** the reader expects (`ComicInfo.xml`), by hand or
  extracted from an E-Hentai / ExHentai or niyaniya.moe gallery link;
- **organize** a fresh download: cover + `Chapter 1` folder, then moved into the
  library;
- **optimize** the pages to WebP, which is where the disk space is saved.

Everything runs offline. The only network requests the app makes are the two
metadata lookups (E-Hentai and niyaniya.moe), and only when you press the
button.

## Requirements

| Tool | Version |
|---|---|
| Node.js | 20 or newer |
| Rust | 1.87 or newer (`rustup default stable`) |
| C/C++ build tools | MSVC (Visual Studio Build Tools) on Windows |
| WebView2 | already present on Windows 10/11 |

## Getting started

```bash
npm install
npm run tauri dev      # development: Vite on port 3000 plus the Tauri window
```

```bash
npm run tauri build    # release binary: src-tauri/target/release/mihon-manager.exe (and installers)
```

## Tests

```bash
npm test               # vitest: parsers and helpers, the composables and the two screens
npm run build          # vue-tsc (type check) + vite (production bundle)

cd src-tauri
cargo test             # organizer, optimizer and settings
cargo test measures_the_savings_on_a_library_sample -- --ignored --nocapture
cargo test measures_the_encoder_choices -- --ignored --nocapture
cargo test measures_the_thread_scaling -- --ignored --nocapture
```

The measurement tests are `#[ignore]`d because they depend on the machine and take
a while. They read the library given by `MIHON_LIBRARY`, else the one stored in the
settings, else `Documents\Mihon Room\Biblioteca`, and they write nothing to the
library: the sample is copied to a temporary folder first.

## The screens

### Library scanner

The first screen scans the library — one folder per doujinshi, each with chapter
subfolders full of images — and lists every entry with its chapter count, page
count and badges for the cover and the `ComicInfo.xml`. Chapters and pages are
sorted naturally, so `10.jpg` comes after `9.jpg`.

The settings panel holds the three folders and the optimizer policy; the counters
on the buttons show how many releases are waiting in the organizer folder and how
many doujinshi are still to be optimized (`done/total`).

### ComicInfo editor

Clicking a doujinshi opens its metadata: title, artists, groups, parodies,
characters, tags, languages, pages (read only, taken from the scan) and status.

- **Gallery link**: paste an E-Hentai or niyaniya.moe URL and press
  `Extract Data`. The E-Hentai API is reached through Rust
  (`api.e-hentai.org` and `api.schale.network` are the only hosts allowed in
  `src-tauri/capabilities/default.json`), the title is cleaned of the
  `(Convention)` / `[Circle]` decorations, the translated title is preferred, and
  artists, groups, parodies, characters and tags are filled in.
- **niyaniya.moe link**: the same button takes a `niyaniya.moe/g/<id>/<key>`
  gallery. One request per click, no retries, and the page count keeps coming from
  the scan.
- **Secondary links**: extra gallery URLs of either source, one per line, merge
  their tags, artists, groups, parodies and characters into the matching fields;
  the tags are filtered. The default `original` of Parodies is dropped when a
  link brings an actual parody.
- **Tag filter**: `Filter Tags` keeps only what the reader can display. Tags in
  `src/assets/valid_tags.txt` are kept, tags in
  `src/assets/tag_substitutions.json` are replaced by their equivalent, tags in
  `src/assets/invalid_tags.txt` are dropped silently, and anything else is
  reported so it can be added to one of those lists.
- **Generate** writes `ComicInfo.xml` inside the doujinshi folder: element order,
  the `xs:PublishingStatusTachiyomi` element and CRLF line endings are pinned by
  the fixture in `src/utils/__fixtures__`, and a test compares both.

## Organizer

`Organize` walks the organizer folder and, for every release:

1. creates `cover.<ext>` from the first image when the folder has no cover yet;
2. creates a `Chapter 1` folder and moves the loose images into it;
3. moves the whole folder into the library, never overwriting an existing one
   (`name (2)`, `name (3)`, ...).

## Optimizer

`Optimize Images` converts the library into the optimized folder in parallel — one
file per thread, as many threads as the CPU — and reports progress to the UI. Every
page is encoded with libwebp method 6 whether or not the result is smaller than the
source, and the chapter folders are packed into `.cbz` at the end of the run unless
`Pack into .cbz` is turned off.

### Policy

| Setting | Default | Meaning |
|---|---|---|
| Max width | 1600 px | pages wider than this are resized, aspect kept; narrower pages are **never** enlarged |
| WebP quality | 75 | lossy quality, from 40 to 100 |
| Encoder effort | 6 | libwebp's `method`, from 0 (fastest) to 6 (slowest and smallest); a measured `4` encodes at ~40% of the time for +0.4% of the bytes and the same quality |
| Pack into .cbz | on | every chapter folder is zipped into `<folder>.cbz` and deleted from the optimized folder |
| Output | `<name>.webp` | encoded from raw pixels, so no EXIF/ICC/XMP is carried over |

**Why the width is the dimension that is capped.** Mihon and Aniyomi draw every
page fit to the width of the screen and you scroll down for the rest, so on a phone
read in landscape the page is scaled to the long side of the screen. Capping the
*height* instead shrinks a portrait page to `max_height / aspect` of width, which is
what turns a 2255x3200 page into a 761 px wide one — enlarged 3.16x by the reader
and visibly blurred. 1600 keeps a run as fast and as small as the original Python
script; the long side of the screen (2408 on a Galaxy M53 in landscape) is the
sharper setting, at the price of 1.3-2.25x more pixels per page.

### Rules

- a file whose extension is in the convertible list (`jpg`, `jpeg`, `png`, `bmp`,
  `tiff`, `webp`) is decoded, resized when it is wider than the cap and written as
  `<name>.webp` with libwebp method 6, **whether or not the result is smaller** than
  the source, replacing whatever an earlier run left there;
- anything else (a GIF, `ComicInfo.xml`, text files) is copied under its own name,
  and only when the optimized folder does not hold it yet;
- **a page that is already a lossy WebP narrower than the cap is kept as it is**:
  encoding it again returns 97.4% of its own size on average, so the 2.6% it buys is
  not worth a second generation of quality. A wider one comes back at 74.8% because
  the cap shrinks it, and a lossless WebP is always worth converting;
- an animated WebP and a GIF are copied with every frame intact: flattening either of
  them would throw every frame but the first away (an APNG, a `.png`, is still
  flattened to its first frame);
- transparency is preserved: the lossy path encodes the alpha near-losslessly;
- a page whose extension lies about its format is decoded by its magic bytes, so it
  still reaches the optimized folder instead of being skipped.

### Resuming a run

Tens of thousands of pages take hours, so a run that is interrupted has to be worth
resuming. Every doujinshi whose last file was written is appended to
`.optimize-done` inside the optimized folder, whose first line is the policy
signature: the next run skips those folders and only does what is missing. When the
run finishes, the log is dropped and the `.optimize-policy` marker takes over; a log
written by another policy is discarded on the spot, because those folders have to be
rebuilt from the library. A page that failed is reported — with the reason — to the
log file, never by stopping the run.

### Chapters as `.cbz`

At the end of a run, every folder of the optimized library that holds pages and has
no sub folders is zipped into `<folder>.cbz` next to it, and the folder is deleted. A
folder with sub folders is a series, so it stays a folder with its cover and its
`ComicInfo.xml` — and so does a folder that already holds a `.cbz` from an earlier
run, which is the only way to tell a series from a chapter once its chapters were
packed. The `.cbz` files only replace the folders inside the optimized library: the
library itself is never touched.

The entries are **stored**, not deflated: the pages are already compressed, so
deflating a measured chapter (27 pages, 33 MiB) saved 1 KiB while costing 8.6x the
CPU, and a stored archive is also cheaper for the phone to read.

## Folders, settings and logs

Defaults, all editable in the app:

| Setting | Default | What it holds |
|---|---|---|
| Organizer | `Documents\Mihon Room\Organizer` | releases waiting to be organized |
| Library | `Documents\Mihon Room\Biblioteca` | doujinshi folders with their chapters and `ComicInfo.xml` |
| Optimized | `Documents\Mihon Room\Biblioteca_Otimizada` | what is copied to the phone |

`settings.json` lives in `%APPDATA%\com.luans.mihon-manager`, and the log of a run
— one line per file that failed, with the reason — in
`%LOCALAPPDATA%\com.luans.mihon-manager\logs`. Values outside the accepted ranges
fall back to the defaults, so a hand edited file cannot break a run.

## Reading on the phone

Copy the optimized folder to the phone and add it as a **local source** in
Aniyomi / Mihon (Settings → Browse → Local source), pointing at the folder that
holds the doujinshi. Any reading mode works; the long strip mode is the one that
uses the fit-width behaviour the width cap is tuned for.

## Known limitations

- The niyaniya.moe metadata comes from an endpoint the site does not document: it
  can change or disappear without notice. The app makes one request per link,
  never a crawl, and reports the failure instead of retrying.
- That lookup needs the `unsafe-headers` feature of `tauri-plugin-http`
  (`src-tauri/Cargo.toml`), because the API rejects any request without
  `Origin: https://niyaniya.moe` and the plugin drops the headers the fetch spec
  calls forbidden. Only the two hosts pinned in `capabilities/default.json` are
  reachable, and the E-Hentai request is unaffected.
- A page narrower than the width cap cannot be made sharper: the app never invents
  pixels, and the reader will enlarge it.
- The first optimization of a large library takes hours, because libwebp method 6
  is doing the work. Changing the width, the quality or the encoder effort starts
  another full run.
- The cover is a second copy of the first page of a release, because that is the
  file the reader expects.
- A WebP that the cap shrinks is encoded again, so it loses a generation of
  quality; one the cap would not touch is kept as it is.
- An APNG (a `.png`) is flattened to its first frame; an animated WebP and a GIF
  are copied with every frame intact.

## Development notes

- The interface is one Vue 3 app styled with Tailwind CSS 4, whose tokens (the
  zinc surfaces, the purple accent, the translucent panels) live in
  `src/index.pcss`.
- The backend is Rust: `src-tauri/src/settings.rs` owns the folders and the
  optimizer policy, `commands.rs` owns the organizer, the optimizer and the
  measurements.
- `legacy/Weight Reduction Multiprocessing.py` is the standalone Python script the
  optimizer replaced, kept for reference. Nothing in the app uses it.

- The tests run with `npm test` (vitest): the parsers and helpers, the
  composables and the two screens. `test-setup.ts` restores the jsdom
  `localStorage`, which the Node 22+ global of the same name shadows.

## Trademarks

Mihon, Aniyomi and Tachiyomi are projects of their own authors; this app is not
affiliated with them. The name is used descriptively, to say which reader the
library it prepares is for.

## License

Released under the MIT license — see [LICENSE](LICENSE).
