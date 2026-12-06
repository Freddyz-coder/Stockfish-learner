use std::path::PathBuf;

use stockfish_learner_lib::db::StoredGameRow;
use stockfish_learner_lib::eco::EcoBook;
use stockfish_learner_lib::ml::train_behavioral_model_from_games;

#[test]
fn release_scale_training_and_inference_benchmark() {
    let eco_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("resources")
        .join("eco");
    let eco = EcoBook::load_from_dir(&eco_dir).unwrap();

    let pgn_templates = [
        "1. e4 e5 2. Nf3 Nc6 3. Bb5 a6 4. Ba4 Nf6 5. O-O Be7 6. Re1 b5 7. Bb3 d6 8. c3 O-O 9. h3 Nb8 10. d4 Nbd7 11. Nbd2 Bb7 12. Bc2 Re8 13. Nf1 Bf8 14. Ng3 g6 1-0",
        "1. e4 c5 2. Nf3 d6 3. d4 cxd4 4. Nxd4 Nf6 5. Nc3 a6 6. Be3 e5 7. Nb3 Be6 8. f3 Be7 9. Qd2 O-O 10. O-O-O Nbd7 11. g4 b5 12. g5 b4 13. Ne2 Ne8 14. f4 1-0",
        "1. d4 d5 2. c4 e6 3. Nc3 Nf6 4. Bg5 Be7 5. e3 O-O 6. Nf3 Nbd7 7. Rc1 c6 8. Bd3 dxc4 9. Bxc4 Nd5 10. Bxe7 Qxe7 11. O-O Nxc3 12. Rxc3 e5 13. dxe5 Nxe5 14. Nxe5 Qxe5 1-0",
    ];

    let mut games = Vec::with_capacity(1000);
    for i in 0..1000 {
        let split = if i < 800 {
            "train"
        } else if i < 900 {
            "val"
        } else {
            "test"
        };
        games.push(StoredGameRow {
            id: i as i64,
            source_category: "platform_human".into(),
            player_color: "white".into(),
            result: "win".into(),
            speed: Some("blitz".into()),
            played_at: None,
            eco_code: Some("C65".into()),
            opening_name: Some("Benchmark Game".into()),
            ply_count: 28,
            has_evals: false,
            has_clocks: false,
            split_group: split.into(),
            pgn_text: pgn_templates[i % pgn_templates.len()].into(),
        });
    }

    let tmp_path = std::env::temp_dir().join(format!(
        "sf_learner_bench_{}.bin",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));

    let artifact = train_behavioral_model_from_games(&games, 1000, &eco, &tmp_path).unwrap();
    let v = &artifact.validation;
    println!(
        "1000-game release bench: train_pos={}, test_pos={}, duration_ms={}, model_kb={:.1}, p50_ms={:.3}, p95_ms={:.3}, top1={:.1}%, top3={:.1}%",
        v.train_positions,
        v.test_positions,
        v.training_duration_ms,
        v.model_size_bytes as f64 / 1024.0,
        v.inference_p50_ms,
        v.inference_p95_ms,
        v.top1_accuracy * 100.0,
        v.top3_accuracy * 100.0,
    );
    assert!(v.training_duration_ms < 60_000, "training took {} ms", v.training_duration_ms);
    assert!(v.inference_p95_ms < 2.0, "p95 inference {} ms >= 2.0 ms", v.inference_p95_ms);
    assert!(v.top1_accuracy > v.random_baseline_top1);
    let _ = std::fs::remove_file(&tmp_path);
}
