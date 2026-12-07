# Changelog

All notable changes to Stockfish Learner are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.3.0] - 2026-12-07

### Added

- **Chess clock:** configurable initial minutes and per-move increment, independent countdowns
  for White and Black, active-side highlighting, low-time warnings, and a reset/redo control.
  The clock starts with **Start game** or on the first move, applies the increment after every
  completed move, and adjudicates a timeout with the correct PGN result.
- **Move-history keyboard navigation:** the left and right arrow keys step back and forward one
  move at a time, stopping at the initial and current positions. Navigation is ignored while
  typing, using menus, or when a dialog is open.
- **Game sharing dialog:** a square, three-tab dialog for copying the PGN, copying the current
  FEN, and downloading the PGN through the native save dialog.
- **PGN save support:** a new backend command and native save-dialog permission for writing
  exported PGN files.
- **Timeout coverage:** a Rust unit test verifies that timeouts produce the correct game result.

### Changed

- Application version bumped to `0.3.0`.
- **PGN and FEN fields** remain selectable in the share dialog despite the application-wide
  `user-select: none` styling.
- **Clock increments** apply after every completed move, including the first move.

## [0.2.0] - 2026-12-06

### Added

- **Puzzle theme exclusion:** a new "Exclude themes" filter (comma- or space-separated) removes
  any matching puzzle type from rotation, alongside the existing include filter.
- **Puzzle import diagnostics:** scans and archive imports now report skipped files and the
  reason, instead of silently importing nothing.
- **Puzzle filter feedback:** when no puzzle matches the selected difficulty and theme filters,
  the Puzzles page explains what to widen or clear.
- **Changelog** covering both the initial application and this release.

### Changed

- **Difficulty presets are now even and contiguous:** All ELO, Beginner (100–600),
  Intermediate (601–1200), Advanced (1201–1800), and Master (1800+).
- **Theme filters accept multiple terms** (for example `fork, pin`) for both inclusion and
  exclusion; the previous query treated the whole input as one literal substring.
- **Puzzle hint buttons simplified** to "Hint 1", "Hint 2", and "Hint Shown" (removed the
  redundant parenthetical labels).
- **PGN parsing streams** from the decompressor instead of buffering the entire decompressed
  file in memory; large `.pgn`/`.pgn.zst` game archives no longer need a full-file allocation.
- **Compression support broadened:** concatenated/multi-member gzip, bzip2, and xz streams are
  read completely, and ZIP archives using bzip2 or zstd entry compression now import.
- **Import source tracking** remembers files that yielded no puzzles, so huge non-puzzle PGNs
  are not re-read on every scan, and zero-yield files are excluded from the source list.
- Application version bumped to `0.2.0`.

### Fixed

- Standard game PGN archives (`.pgn`, `.pgn.zst`) no longer fail silently: they are reported as
  containing no `[FEN "..."]` puzzle positions, which is the actual reason game databases cannot
  be imported as puzzles.
- A corrupt or unsupported archive no longer aborts the entire puzzle scan; other files still
  import and the bad file is reported.
- Truncated or corrupt compressed PGN streams are reported as errors rather than being treated
  as empty puzzle files.
- The "ignore one already-shown puzzle" fallback now respects the include/exclude theme filters
  instead of returning an excluded puzzle.

## [0.1.0] - 2026-12-06

### Added

- **Initial release** of Stockfish Learner: an Arch Linux x86-64 desktop chess companion built
  with Tauri v2, Rust, React, Mantine UI, and Chessground.
- **Play modes:** 2 Player with Undo, Custom Stockfish ("Me" or "Another player"), and
  Stockfish 19 with depth, `UCI_LimitStrength`, and `UCI_Elo` controls.
- **Custom Stockfish style layer:** behavioral cloning ranks legal moves and steers Stockfish
  toward the player's style, with Stockfish verification and a maximum-allowable-centipawn-loss
  risk bound.
- **Lichess and Chess.com sync:** account checks, game download, deduplication, ECO opening
  classification, and game-level 80/10/10 train/validation/test splits.
- **Offline opening recognition** using the bundled `ecoA.json`–`ecoE.json` and
  `eco_interpolated.json` books from `JeffML/eco.json`.
- **Pure-Rust behavioral model:** a 72-feature Listwise Softmax GBDT ranker plus empirical
  opening policy trained directly from PGNs with `shakmaty` bitboards and static exchange
  evaluation; no Stockfish MultiPV passes during training.
- **Honest statistical profiling:** measured-versus-heuristic metrics, Wilson 95% confidence
  intervals, and `Scarce` / `Limited` / `Good` / `Great` reliability badges.
- **Puzzle trainer:** Lichess puzzle CSV, JSON/JSONL, and FEN-tagged PGN import from `.zip`,
  `.tar*`, `.gz`, `.zst`, `.bz2`, and `.xz` archives; two-stage hints, difficulty and theme
  filters, streaks, and solved statistics.
- **Local SQLite storage** with standard Linux application data/configuration directories,
  settings for board theme and coordinates, and a Settings Danger Zone for reset/uninstall.
- **Stockfish 19 discovery** in the development tree, the packaged application data directory,
  or any user-selected executable path, plus engine version warnings.
