<p align="center"><img src="assets/wordmark.svg" alt="Reders" width="420"></p>

# Reders

A minimal, black & white e-book library and reader for Linux and Android, written in Rust (egui).

## Run

```sh
cargo run --release              # open the library
cargo run --release -- book.epub # import & open a file (or a folder)
./install.sh                     # install to ~/.local/bin + app launcher entry
```

PDF support needs poppler (`pdftoppm`, `pdftotext`, `pdfinfo`).

## Android

The same app (shared code in `src/`) with a phone layout: a floating liquid-glass tab bar
(press and slide to switch tabs; the selection swells into a clear water-drop lens), bottom
sheets, a built-in file browser, tap zones for turning pages, pinch to zoom, and a scrubber.
While reading full screen the status bar hides. PDFs are rendered with PDFium.

```sh
rustup target add aarch64-linux-android
android/build.sh             # → target/android/reders.apk
android/build.sh --install   # build, install and launch on a phone over adb
android/build.sh --abi all   # arm64 + x86_64 (emulator)
```

Needs the Android SDK (build-tools, a platform), the NDK, and a JDK (Android Studio's
bundled one is found automatically). PDFium is downloaded on the first build. On first use
the app asks for "All files access" so it can read books from Downloads, Books, Documents.

## Formats
EPUB (with images, TOC and anchors) · PDF (page view or reflowed text) · FB2 · CBZ comics · TXT · Markdown · HTML

## Features
- **Library**: grid and list views, covers (grayscale by default), search, six sort orders, Continue Reading, a detail panel, ratings, statuses, favorites, collections, tags, metadata editing, custom covers, drag & drop import, auto-scanned folders
- **Reader**: serif or sans text, size, line spacing, column width, justify and indent controls; a TOC drawer; in-book search with jump and flash; bookmarks; paragraph highlights with notes; Markdown export of notes; a seekable progress bar; time left in the chapter; auto-hiding toolbars; fullscreen
- **PDF and comics**: lazily rendered pages, zoom, page jump, inverted pages in dark mode
- **Stats**: today, week, streaks, a 30-day chart, a yearly goal ring, most-read books
- **Motion**: theme cross-fade, view transitions, staggered grids, a sliding sidebar indicator, springy buttons, sliding drawers and toasts; *Reduce motion* turns it all off
- **Keyboard**: Ctrl+K command palette; `← →` chapter or page, `Space` page down, `T` contents, `N` notes, `B` bookmark, `/` search, `D` theme, `F` fullscreen

Data lives in `~/.local/share/reders/library.json` and covers in `~/.cache/reders/`.
