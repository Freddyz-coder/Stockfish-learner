use std::fs;
use std::os::unix::fs::PermissionsExt;

use stockfish_learner_lib::engine::EngineManager;

#[tokio::test]
async fn uci_supervisor_handles_handshake_options_searchmoves_and_crash_recovery() {
    let tmp_dir = std::env::temp_dir().join(format!(
        "sf_learner_uci_mock_{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&tmp_dir).unwrap();

    let marker_file = tmp_dir.join("crash_once.marker");
    let script_path = tmp_dir.join("mock_stockfish.sh");
    let script = format!(
        r#"#!/usr/bin/env bash
MARKER="{marker}"
while IFS= read -r line; do
  case "$line" in
    uci)
      echo "id name Stockfish 19"
      echo "option name MultiPV type spin default 1 min 1 max 500"
      echo "option name UCI_LimitStrength type check default false"
      echo "option name UCI_Elo type spin default 1320 min 1320 max 3190"
      echo "uciok"
      ;;
    isready)
      echo "readyok"
      ;;
    "setoption name UCI_Elo value 1800")
      ;;
    go*)
      if [ ! -f "$MARKER" ]; then
        touch "$MARKER"
        echo "info string CRITICAL ERROR: simulated crash"
        exit 1
      fi
      if [[ "$line" == *"searchmoves a2a3"* ]]; then
        echo "info depth 8 multipv 1 score cp -15 pv a2a3 e7e5"
        echo "bestmove a2a3"
      else
        echo "info depth 8 multipv 1 score cp 28 pv e2e4 e7e5"
        echo "info depth 8 multipv 2 score cp 22 pv d2d4 d7d5"
        echo "bestmove e2e4"
      fi
      ;;
    quit)
      exit 0
      ;;
  esac
done
"#,
        marker = marker_file.display()
    );
    fs::write(&script_path, script).unwrap();
    let mut perms = fs::metadata(&script_path).unwrap().permissions();
    perms.set_mode(0o755);
    fs::set_permissions(&script_path, perms).unwrap();

    let manager = EngineManager::new();
    let status = manager
        .probe_status(Some(script_path.to_str().unwrap()), false, &tmp_dir)
        .await;
    assert!(status.found);
    assert!(status.is_stockfish_19);
    assert_eq!(status.uci_elo_min, 1320);
    assert_eq!(status.uci_elo_max, 3190);
    assert!(status.supports_limit_strength);

    // First search triggers simulated crash on attempt 0; EngineManager must restart & succeed on attempt 1!
    let start_fen = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
    let evals = manager
        .evaluate_position(
            Some(script_path.to_str().unwrap()),
            false,
            &tmp_dir,
            start_fen,
            8,
            2,
            None,
            true,
            1800,
        )
        .await
        .expect("EngineManager should recover automatically from simulated crash");
    assert_eq!(evals.len(), 2);
    assert_eq!(evals[0].uci, "e2e4");

    // Verify searchmoves forwarding
    let sm = vec!["a2a3".to_string()];
    let sm_evals = manager
        .evaluate_position(
            Some(script_path.to_str().unwrap()),
            false,
            &tmp_dir,
            start_fen,
            8,
            1,
            Some(&sm),
            false,
            1500,
        )
        .await
        .unwrap();
    assert_eq!(sm_evals[0].uci, "a2a3");
    assert_eq!(sm_evals[0].score_cp, -15);

    let _ = fs::remove_dir_all(&tmp_dir);
}
