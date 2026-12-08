use criterion::{black_box, criterion_group, criterion_main, Criterion};
use sonami::{render, zones, Audio, Input, Rect, Sim};

fn bench(c: &mut Criterion) {
    let (home, roam) = zones(Rect::new(95.0, 2.0, 104.0, 38.0));
    let input = Input { home, roam, dock: None, audio: Audio::Metronome, reduced_motion: false };
    let mut sim = Sim::new(1, 200, 113, home);
    for _ in 0..600 {
        sim.step(1.0 / 60.0, &input);
    }
    let mut rgba = vec![0u8; 200 * 113 * 4];
    c.bench_function("rendu 200x113", |b| b.iter(|| render(black_box(&sim), &mut rgba)));
    c.bench_function("pas de simulation 1/60 s", |b| b.iter(|| sim.step(black_box(1.0 / 60.0), &input)));
}

criterion_group!(benches, bench);
criterion_main!(benches);
