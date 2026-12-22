//! Short descriptions of models and icons, for comparison with the C++ program.

use std::fmt;
use strata_assets::Model;

/// All states of one block together: how many faces, a sum over every number in them,
/// and a hash of the names and tints of their textures.
#[derive(Default, Clone, Debug)]
pub struct Sums {
    pub faces: usize,
    pub sum: f64,
    pub textures: u32,
    at: usize,
}
impl Sums {
    pub fn add(&mut self, m: &Model, name: impl Fn(u16) -> (String, Option<[u8; 3]>)) {
        let mut put = |v: f32| {
            self.at += 1;
            self.sum += f64::from(v) * (1 + self.at % 13) as f64;
        };
        put(f32::from(u8::from(m.solid) + 2 * u8::from(m.glass) + 4 * u8::from(m.bright)));
        put(m.emission.into());
        for f in &m.faces {
            f.p.iter().chain([&f.normal]).flat_map(|p| p.to_array()).for_each(&mut put);
            f.uv.iter().flat_map(|p| p.to_array()).for_each(&mut put);
            put(f.cull.map_or(-1.0, f32::from));
        }
        m.pick.iter().flat_map(|(lo, hi)| [lo.to_array(), hi.to_array()]).flatten().for_each(&mut put);
        self.faces += m.faces.len();
        for f in &m.faces {
            let text = format!("{:?}", name(f.texture));
            self.textures =
                text.bytes().fold(self.textures, |h, b| (h ^ u32::from(b)).wrapping_mul(0x0100_0193));
        }
    }
}
impl fmt::Display for Sums {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {:.2} {:x}", self.faces, self.sum, self.textures)
    }
}

/// The color and opacity of one of 4 by 4 parts of a square picture.
pub fn average(rgba: &[u8], side: usize, x: usize, y: usize) -> [u8; 4] {
    let part = side / 4;
    let mut sum = [0u64; 4];
    for row in y * part..(y + 1) * part {
        for c in rgba[(row * side + x * part) * 4..][..part * 4].as_chunks::<4>().0 {
            let a = u64::from(c[3]);
            sum = [
                sum[0] + u64::from(c[0]) * a,
                sum[1] + u64::from(c[1]) * a,
                sum[2] + u64::from(c[2]) * a,
                sum[3] + a,
            ];
        }
    }
    let color = |k: usize| sum[k].checked_div(sum[3]).unwrap_or(0) as u8;
    [color(0), color(1), color(2), (sum[3] / (part * part) as u64) as u8]
}
