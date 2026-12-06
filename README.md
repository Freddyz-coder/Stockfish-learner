# Stockfish Learner

A desktop chess companion for **Arch Linux x86-64** (built with **Tauri v2**, **Rust**, **React**, **Mantine UI**, and **Chessground**) that learns your personal playing style from Lichess or Chess.com PGNs using **Behavioral Cloning (Listwise Softmax GBDT)** and pairs it with **Stockfish 19** tactical verification.

## Screenshots

| Home | Play | Puzzles |
| --- | --- | --- |
| ![Home screen](Screenshots/Base.png) | ![Play screen with Stockfish controls](Screenshots/ChessPlay.png) | ![Puzzle trainer with filters](Screenshots/puzzles.png) |

## Features

- **Offline Opening Recognition:** Bundles `ecoA.json`–`ecoE.json` and `eco_interpolated.json` from `JeffML/eco.json` (commit `36cfd9227f553dec1d39ee20fa0775eea8f8e165`).
- **Pure-Rust Behavioral Cloning Model:** Trains a 72-feature Listwise Softmax GBDT ranker + empirical opening policy directly from PGNs (`shakmaty` bitboards & Static Exchange Evaluation) with strict game-level `80 / 10 / 10` splits, requiring zero Stockfish MultiPV passes during training.
- **Stockfish-Verified Personalized Play:** Ranks all legal moves in a position, explicitly verifies out-of-Top-8 style candidates via Stockfish `searchmoves`, bounds risk with **Max Allowable Centipawn Loss**, and always keeps the engine's objectively strongest move as a fallback.
- **Honest Statistical Profiling:** Separates directly measured PGN statistics from heuristic estimates and disclosures of what cannot be observed from PGNs, with Wilson 95% confidence intervals and reliability badges (`Scarce`, `Limited`, `Good`, `Great`).
- **Play Modes:** `2 Player` (with Undo), `Custom Stockfish` ("Me" or "Another player"), and `Stockfish 19` (`go depth N`, `UCI_LimitStrength`, `UCI_Elo`). `Analysis Board` and the Settings `Danger Zone` (`Reset Application Data` / `Uninstall Application`) are included as disabled visual mockups in this version.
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
