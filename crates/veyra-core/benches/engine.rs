use std::{hint::black_box, time::Instant};
use veyra_core::{Document, Rope, Selection};

fn main() {
    let line = "fn update(index: usize) { let text = \"Veyra 🦀\"; }\n";
    let size = std::env::var("VEYRA_BENCH_MIB")
        .ok()
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(32);
    let sample = line.repeat(size.clamp(1, 512) * 1024 * 1024 / line.len());
    let start = Instant::now();
    let rope = Rope::from_reader(black_box(sample.as_bytes())).unwrap();
    println!(
        "open_bytes={}\nopen_ms={:.3}\nlines={}",
        rope.len(),
        start.elapsed().as_secs_f64() * 1000.0,
        rope.lines()
    );

    let mut document = Document::scratch("benchmark.rs", &sample);
    document.set_selections(
        (0..32)
            .map(|i| Selection::caret(rope.line_start(i * (rope.lines() - 1) / 32)))
            .collect(),
    );
    let mut samples = Vec::with_capacity(1500);
    for _ in 0..1500 {
        let start = Instant::now();
        document
            .edit_selections(black_box("λ"), false, false)
            .unwrap();
        samples.push(start.elapsed().as_secs_f64() * 1_000_000.0);
        assert!(document.undo());
    }
    samples.sort_by(f64::total_cmp);
    println!(
        "edits=1500\ncursors=32\nedit_p50_us={:.3}\nedit_p95_us={:.3}\nedit_p99_us={:.3}",
        samples[749], samples[1424], samples[1484]
    );
    black_box(document);
}
