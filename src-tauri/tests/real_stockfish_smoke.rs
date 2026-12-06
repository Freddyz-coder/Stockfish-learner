use std::path::PathBuf;

use stockfish_learner_lib::db::StoredGameRow;
use stockfish_learner_lib::eco::EcoBook;
use stockfish_learner_lib::engine::EngineManager;
use stockfish_learner_lib::ml::train_behavioral_model_from_games;
use stockfish_learner_lib::play::choose_custom_stockfish_move;

#[tokio::test]
async fn real_stockfish_binary_smoke_and_custom_move_selection() {
    let workspace_stockfish = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .join("stockfish");

    let (found_bin, searched) = EngineManager::find_binary(None, false, &workspace_stockfish);
    let Some(bin_path) = found_bin else {
        eprintln!(
            "Skipping real_stockfish_binary_smoke_and_custom_move_selection: no binary found in {:?}",
            searched
        );
        return;
    };
    println!("Discovered real Stockfish binary: {}", bin_path.display());

    let manager = EngineManager::new();
    let status = manager
        .probe_status(None, false, &workspace_stockfish)
        .await;
    println!("Probed EngineStatus: {:?}", status);
    assert!(status.found);
    assert!(status.supports_limit_strength);
    assert!(status.supports_multipv);
    assert!(status.uci_elo_min <= status.uci_elo_max);

    // Raw Stockfish evaluation at depth 8 with MultiPV 3
    let start_fen = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
    let evals = manager
        .evaluate_position(
            None,
            false,
            &workspace_stockfish,
            start_fen,
            8,
            3,
            None,
            false,
            1500,
        )
        .await
        .expect("real Stockfish MultiPV 3 evaluation failed");
    println!("Stockfish MultiPV 3 from start: {:?}", evals);
    assert_eq!(evals.len(), 3);

    // Raw Stockfish with UCI_LimitStrength=true and UCI_Elo=1500
    let limited_evals = manager
        .evaluate_position(
            None,
            false,
            &workspace_stockfish,
            start_fen,
            6,
            1,
            None,
            true,
            1500,
        )
        .await
        .expect("real Stockfish UCI_LimitStrength evaluation failed");
    println!("Stockfish Limited Elo=1500 from start: {:?}", limited_evals);
    assert!(!limited_evals.is_empty());

    // Train a behavioral model (1. e4 player) and test choose_custom_stockfish_move end-to-end with real Stockfish
    let eco_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("resources")
        .join("eco");
    let eco = EcoBook::load_from_dir(&eco_dir).unwrap();
    let mut games = Vec::new();
    let pgn = "1. e4 e5 2. Nf3 Nc6 3. Bb5 a6 4. Ba4 Nf6 5. O-O Be7 6. Re1 b5 7. Bb3 d6 8. c3 O-O 1-0";
    for i in 0..12 {
        let split = if i < 8 { "train" } else if i < 10 { "val" } else { "test" };
        games.push(StoredGameRow {
            id: i as i64,
            source_category: "platform_human".into(),
            player_color: "white".into(),
            result: "win".into(),
            speed: Some("blitz".into()),
            played_at: None,
            eco_code: Some("C65".into()),
            opening_name: Some("Ruy Lopez".into()),
            ply_count: 16,
            has_evals: false,
            has_clocks: false,
            split_group: split.into(),
            pgn_text: pgn.into(),
        });
    }

    let tmp_dir = std::env::temp_dir().join(format!(
        "sf_learner_real_sf_{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let artifact = train_behavioral_model_from_games(
        &games,
        600,
        &eco,
        &tmp_dir.join("model.bin"),
    )
    .unwrap();

    let decision = choose_custom_stockfish_move(
        &manager,
        None,
        false,
        &workspace_stockfish,
        &[],
        8,
        &artifact,
        Some(&eco),
        0.75,
        120,
        true,
    )
    .await
    .expect("choose_custom_stockfish_move failed against real Stockfish");
    println!("Real Custom Stockfish decision from start: {:?}", decision);
    assert_eq!(decision.chosen_uci, "e2e4");

    // Verify force_restart cleans up and probes again cleanly
    let restarted = manager
        .force_restart(None, false, &workspace_stockfish)
        .await
        .unwrap();
    assert!(restarted.found);

    let _ = std::fs::remove_dir_all(&tmp_dir);
}
