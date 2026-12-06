# Puzzle Database Folder

Drop any compressed chess puzzle archive or raw puzzle file into this folder:

- **Lichess Puzzle CSV archives:** `.csv.zst`, `.csv.gz`, `.csv.bz2`, `.csv.xz`, `.zip`, `.tar.zst`, `.tar.gz`, `.tar.bz2`, `.tar.xz`, `.tar`, or `.csv`
  (Columns: `PuzzleId,FEN,Moves,Rating,RatingDeviation,Popularity,NbPlays,Themes,GameUrl,OpeningTags`)
- **PGN Puzzle Collections:** `.pgn` (or `.zip` / `.tar.*` / `.gz` / `.zst` containing `.pgn` with `[FEN "..."]`)
- **JSON / JSONL Puzzle Collections:** `.json` / `.jsonl`

Open **Puzzles** in the app and click **Scan & Import PuzzleDatabase/** (or it will automatically scan `ChessApp/PuzzleDatabase/` on launch/visit) to uncompress and load your puzzles!
