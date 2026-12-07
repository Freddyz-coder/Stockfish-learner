# Stockfish Learner

A desktop chess companion for **Arch Linux x86-64** (built with **Tauri v2**, **Rust**, **React**, **Mantine UI**, and **Chessground**) that learns your personal playing style from Lichess or Chess.com PGNs using **Behavioral Cloning (Listwise Softmax GBDT)** and pairs it with **Stockfish 19** tactical verification.

**Current release:** `0.3.0` (2026-12-07)

## Screenshots

| Home | Play | Puzzles |
| --- | --- | --- |
| ![Home screen](Screenshots/Base.png) | ![Play screen with Stockfish controls](Screenshots/ChessPlay.png) | ![Puzzle trainer with filters](Screenshots/puzzles.png) |

<p align="center">
  <a href="CHANGELOG.md"><img src="https://img.shields.io/github/package-json/v/Freddyz-coder/Stockfish-learner?label=version&style=flat-square&color=blue" alt="Version"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-GPL--3.0--or--later-2CBE4E?style=flat-square" alt="License: GPL-3.0-or-later"></a>
  <a href="https://archlinux.org"><img src="https://img.shields.io/badge/-Arch%20Linux%20x86--64-1793D1?style=flat-square&logo=archlinux&logoColor=white" alt="Arch Linux x86-64"></a>
  <a href="https://tauri.app"><img src="https://img.shields.io/badge/-Tauri%20v2-24C8D8?style=flat-square&logo=tauri&logoColor=white" alt="Tauri v2"></a>
  <a href="https://www.rust-lang.org"><img src="https://img.shields.io/badge/-Rust-DEA584?style=flat-square&logo=rust&logoColor=black" alt="Rust"></a>
  <a href="https://react.dev"><img src="https://img.shields.io/badge/-React-61DAFB?style=flat-square&logo=react&logoColor=black" alt="React"></a>
  <a href="https://www.typescriptlang.org"><img src="https://img.shields.io/badge/-TypeScript-3178C6?style=flat-square&logo=typescript&logoColor=white" alt="TypeScript"></a>
  <a href="https://mantine.dev"><img src="https://img.shields.io/badge/-Mantine-339AF0?style=flat-square&logo=mantine&logoColor=white" alt="Mantine"></a>
  <a href="https://www.sqlite.org"><img src="https://img.shields.io/badge/-SQLite-003B57?style=flat-square&logo=sqlite&logoColor=white" alt="SQLite"></a>
</p>

## Features

- **Offline Opening Recognition:** Bundles `ecoA.json`–`ecoE.json` and `eco_interpolated.json` from `JeffML/eco.json` (commit `36cfd9227f553dec1d39ee20fa0775eea8f8e165`).
- **Pure-Rust Behavioral Cloning Model:** Trains a 72-feature Listwise Softmax GBDT ranker + empirical opening policy directly from PGNs (`shakmaty` bitboards & Static Exchange Evaluation) with strict game-level `80 / 10 / 10` splits, requiring zero Stockfish MultiPV passes during training.
- **Stockfish-Verified Personalized Play:** Ranks all legal moves in a position, explicitly verifies out-of-Top-8 style candidates via Stockfish `searchmoves`, bounds risk with **Max Allowable Centipawn Loss**, and always keeps the engine's objectively strongest move as a fallback.
- **Honest Statistical Profiling:** Separates directly measured PGN statistics from heuristic estimates and disclosures of what cannot be observed from PGNs, with Wilson 95% confidence intervals and reliability badges (`Scarce`, `Limited`, `Good`, `Great`).
- **Play Modes:** `2 Player` (with Undo), `Custom Stockfish` ("Me" or "Another player"), and `Stockfish 19` (`go depth N`, `UCI_LimitStrength`, `UCI_Elo`). `Analysis Board` and the Settings `Danger Zone` (`Reset Application Data` / `Uninstall Application`) are included as disabled visual mockups in this version.
- **Timed Games:** configurable initial minutes and per-move increment, independent countdown clocks, reset/redo controls, low-time warnings, and timeout adjudication with saved results.
- **History Review & Export:** `←` / `→` keyboard navigation steps through the game one move at a time, while the square share dialog copies PGN/FEN or downloads the PGN through the native save dialog.
- **Puzzle Trainer:** Imports Lichess puzzle CSV, JSON/JSONL, and `[FEN]`-tagged PGN from compressed archives, with difficulty bands, include/exclude theme filters, two-stage hints, streaks, and solved statistics.

## Stockfish 19 Setup

Stockfish 19 is **never bundled or modified**. Download the official Stockfish 19 Linux x86-64 binary and place it in:
- **Development:** `./stockfish/stockfish` (or `./stockfish/stockfish-ubuntu-x86-64-avx2`)
- **Packaged Arch Linux install:** `~/.local/share/io.stockfishlearner.desktop/stockfish/` (exact path is displayed in **Settings → About**), or select any custom executable path in **Settings → Engine**.

## Development & Packaging (Arch Linux x86-64)

```bash
# Run frontend + Tauri desktop app in dev mode
pnpm tauri dev

# Run backend unit, UCI supervisor, and closed-loop behavioral tests
cargo test --manifest-path src-tauri/Cargo.toml --offline

# Build release binary and Arch Linux pacman PKGBUILD bundle
pnpm tauri build -- --offline
```

## License

- Application code: **GPL-3.0-or-later** (see `LICENSE`, required by `@lichess-org/chessground`, `shakmaty`, and `pgn-reader`).
- Bundled `eco.json` data: **MIT License** (see `src-tauri/resources/eco/LICENSE` and `src-tauri/resources/NOTICE`).
