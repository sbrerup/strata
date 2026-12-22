//! Flies through a project in a small window and logs every frame:
//! `STRATA_FRAME_LOG=out.csv fly SECONDS X Y WIDTH HEIGHT [PROJECT]`.

use strata::gui::{Start, Trial, run_trial};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let n = |i: usize, or: i32| args.get(i).and_then(|a| a.parse().ok()).unwrap_or(or);
    let (seconds, mut at) = (f64::from(n(0, 5)), 0.0);
    let trial = Trial {
        at: (n(1, 60), n(2, 60)),
        size: (n(3, 1000) as u32, n(4, 700) as u32),
        step: Box::new(move |editor, dt| {
            at += dt;
            // A steady turn: every shown frame must differ by the same angle.
            editor.tools.camera.turn(f64::to_radians(30.0) * dt, 0.0, false);
            at < seconds
        }),
    };
    if let Err(e) = run_trial(
        strata_assets::Assets::open(),
        args.get(5).map_or(Start::Sample, |p| Start::File(p.into())),
        trial,
    ) {
        eprintln!("{e}");
        std::process::exit(1);
    }
}
