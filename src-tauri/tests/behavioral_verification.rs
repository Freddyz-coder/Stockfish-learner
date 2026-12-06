use std::collections::HashSet;
use std::path::PathBuf;

use shakmaty::{Chess, Position, uci::UciMove};
use stockfish_learner_lib::db::StoredGameRow;
use stockfish_learner_lib::eco::EcoBook;
use stockfish_learner_lib::engine::CandidateEval;
use stockfish_learner_lib::ml::train_behavioral_model_from_games;
use stockfish_learner_lib::play::select_personalized_move;

#[test]
fn closed_loop_engine_reproduces_distinct_player_tendencies() {
    let eco_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("resources")
        .join("eco");
    let eco = EcoBook::load_from_dir(&eco_dir).unwrap();

    // Corpus A: 1. e4 player who plays Italian / Ruy Lopez and avoids queen trades
    let mut games_a = Vec::new();
    let pgn_a1 = "1. e4 e5 2. Nf3 Nc6 3. Bc4 Bc5 4. c3 Nf6 5. d3 d6 6. Bb3 a6 7. O-O Ba7 8. Nbd2 O-O 9. Re1 h6 10. h3 1-0";
    let pgn_a2 = "1. e4 e5 2. Nf3 Nc6 3. Bb5 a6 4. Ba4 Nf6 5. O-O Be7 6. Re1 b5 7. Bb3 d6 8. c3 O-O 9. h3 Na5 10. Bc2 1-0";
    for i in 0..16 {
        let split = if i < 12 { "train" } else if i < 14 { "val" } else { "test" };
        games_a.push(StoredGameRow {
            id: i as i64,
            source_category: "platform_human".into(),
            player_color: "white".into(),
            result: "win".into(),
            speed: Some("blitz".into()),
            played_at: None,
            eco_code: Some("C50".into()),
            opening_name: Some("Italian Game".into()),
            ply_count: 20,
            has_evals: false,
            has_clocks: false,
            split_group: split.into(),
            pgn_text: if i % 2 == 0 { pgn_a1 } else { pgn_a2 }.into(),
        });
    }

    // Corpus B: 1. d4 Queen's Gambit player
    let mut games_b = Vec::new();
    let pgn_b1 = "1. d4 d5 2. c4 e6 3. Nc3 Nf6 4. Bg5 Be7 5. e3 O-O 6. Nf3 Nbd7 7. Rc1 c6 8. Bd3 dxc4 9. Bxc4 Nd5 10. Bxe7 Qxe7 1-0";
    let pgn_b2 = "1. d4 Nf6 2. c4 e6 3. Nc3 Bb4 4. e3 O-O 5. Bd3 d5 6. Nf3 c5 7. O-O Nc6 8. a3 Bxc3 9. bxc3 dxc4 10. Bxc4 1-0";
    for i in 0..16 {
        let split = if i < 12 { "train" } else if i < 14 { "val" } else { "test" };
        games_b.push(StoredGameRow {
            id: (100 + i) as i64,
            source_category: "platform_human".into(),
            player_color: "white".into(),
            result: "win".into(),
            speed: Some("blitz".into()),
            played_at: None,
            eco_code: Some("D37".into()),
            opening_name: Some("Queen's Gambit Declined".into()),
            ply_count: 20,
            has_evals: false,
            has_clocks: false,
            split_group: split.into(),
            pgn_text: if i % 2 == 0 { pgn_b1 } else { pgn_b2 }.into(),
        });
    }

    let tmp_dir = std::env::temp_dir().join(format!(
        "sf_learner_cl_test_{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let model_a = train_behavioral_model_from_games(
        &games_a,
        600,
        &eco,
        &tmp_dir.join("model_a.bin"),
    )
    .unwrap();
    let model_b = train_behavioral_model_from_games(
        &games_b,
        600,
        &eco,
        &tmp_dir.join("model_b.bin"),
    )
    .unwrap();

    // Test closed-loop move selection from starting position when Stockfish rates d2d4 slightly above e2e4
    let start_pos = Chess::default();
    let ranked_a = model_a.rank_legal_moves(&start_pos, 0, Some(&eco));
    let ranked_b = model_b.rank_legal_moves(&start_pos, 0, Some(&eco));

    let sf_evals = vec![
        CandidateEval {
            uci: "d2d4".into(),
            depth: 12,
            multipv: 1,
            score_cp: 32,
            mate_in: None,
            pv: vec!["d2d4".into()],
        },
        CandidateEval {
            uci: "e2e4".into(),
            depth: 12,
            multipv: 2,
            score_cp: 24,
            mate_in: None,
            pv: vec!["e2e4".into()],
        },
        CandidateEval {
            uci: "c2c4".into(),
            depth: 12,
            multipv: 3,
            score_cp: 20,
            mate_in: None,
            pv: vec!["c2c4".into()],
        },
    ];
    let top8: HashSet<String> = sf_evals.iter().map(|e| e.uci.clone()).collect();

    // Player A (1. e4 specialist) overrides slight 8cp difference to play e2e4!
    let choice_a = select_personalized_move(&ranked_a, &sf_evals, &top8, 0.80, 1.0, 120, true, 7);
    assert_eq!(choice_a.chosen_uci, "e2e4", "expected Player A to choose e2e4, got {}", choice_a.chosen_uci);

    // Player B (1. d4 specialist) chooses d2d4!
    let choice_b = select_personalized_move(&ranked_b, &sf_evals, &top8, 0.80, 1.0, 120, true, 7);
    assert_eq!(choice_b.chosen_uci, "d2d4", "expected Player B to choose d2d4, got {}", choice_b.chosen_uci);

    // Verify 0% style influence makes Player A fall back to Stockfish #1 (d2d4)
    let choice_a_zero_style = select_personalized_move(&ranked_a, &sf_evals, &top8, 0.0, 1.0, 120, true, 7);
    assert_eq!(choice_a_zero_style.chosen_uci, "d2d4");
    assert!(choice_a_zero_style.fallback_used);

    // Also test position after 1. e4 e5 2. Nf3 Nc6: Player A picks Bc4 or Bb5
    let mut pos_3 = Chess::default();
    for u in ["e2e4", "e7e5", "g1f3", "b8c6"] {
        let m: UciMove = u.parse().unwrap();
        let mv = m.to_move(&pos_3).unwrap();
        pos_3 = pos_3.play(mv).unwrap();
    }
    let ranked_a3 = model_a.rank_legal_moves(&pos_3, 4, Some(&eco));
    assert!(ranked_a3[0].uci == "f1c4" || ranked_a3[0].uci == "f1b5");

    let _ = std::fs::remove_dir_all(&tmp_dir);
}
