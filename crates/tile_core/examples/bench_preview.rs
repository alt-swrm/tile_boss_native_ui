//! Usage: cargo run --release --example bench_preview -- <image> [max_side]
use std::time::Instant;

fn main() {
    let mut args = std::env::args().skip(1);
    let path = args
        .next()
        .expect("usage: bench_preview <image> [max_side]");
    let max_side: u32 = args.next().map_or(2048, |s| s.parse().expect("max_side"));

    let t = Instant::now();
    let img = tile_core::imaging::load(path.as_ref()).expect("decode");
    println!(
        "decode  {}x{}  {:?}",
        img.width(),
        img.height(),
        t.elapsed()
    );

    let t = Instant::now();
    let p = tile_core::imaging::preview(&img, max_side).expect("preview");
    println!("preview {}x{}  {:?}", p.width(), p.height(), t.elapsed());

    for side in [256, 1024] {
        let t = Instant::now();
        let th = tile_core::browse::thumbnail(path.as_ref(), side).expect("thumbnail");
        println!(
            "thumbnail {}x{}  {:?}",
            th.width(),
            th.height(),
            t.elapsed()
        );
    }
}
