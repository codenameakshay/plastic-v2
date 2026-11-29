use anyhow::{Result, ensure};
use plastic_core::color::Sliders;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AutoMode {
    /// Temperature and tint only: the frame's mean becomes neutral grey.
    WhiteBalance,
    /// Exposure and contrast only: the robust black and white luma points become 0 and 255.
    Color,
}

/// `base` with the mode's own sliders solved for `rgba`, a frame rendered with those sliders at zero.
/// Temperature and tint are offsets after every other slider, and exposure and contrast act on
/// the frame as rendered, so both solves are exact when nothing between them clips.
// ponytail: levels ignore gamma and the later saturation, highlight and white-balance steps; solve jointly if a user stacks them.
pub fn solve(rgba: &[u8], mode: AutoMode, base: &Sliders) -> Result<Sliders> {
    ensure!(!rgba.is_empty() && rgba.len().is_multiple_of(4), "auto colour needs a nonempty RGBA frame");
    let pixels = rgba.as_chunks::<4>().0;
    let mut out = base.clone();
    match mode {
        AutoMode::WhiteBalance => {
            let mean = [0, 1, 2].map(|c| pixels.iter().map(|p| f64::from(p[c])).sum::<f64>() / pixels.len() as f64 / 255.);
            let [r, g, b] = mean;
            // R += 0.1t - 0.05k, G += 0.1k, B -= 0.1t + 0.05k (plastic_core::color::sliders).
            out.temperature = (500. * (b - r)).clamp(-100., 100.) as f32;
            out.tint = (100. * ((r + b) / 2. - g) / 0.15).clamp(-100., 100.) as f32;
        }
        AutoMode::Color => {
            let mut luma: Vec<u32> = pixels.iter().map(|p| 2126 * u32::from(p[0]) + 7152 * u32::from(p[1]) + 722 * u32::from(p[2])).collect();
            luma.sort_unstable();
            // ponytail: 0.5% / 99.5% percentiles ignore specks and clipped highlights; expose them if users ask.
            let at = |q: f64| f64::from(luma[((luma.len() - 1) as f64 * q).round() as usize]) / 10_000. / 255.;
            let (black, white) = (at(0.005), at(0.995));
            ensure!(white - black >= 4. / 255., "the frame has no tonal range to stretch");
            // v' = (v * 2^exposure - 0.5) * contrast + 0.5 maps black to 0 and white to 1.
            // ponytail: contrast stops at the editor's +100; a flatter frame keeps its midpoint at grey instead.
            out.exposure = (-(white + black).log2()).clamp(-5., 5.) as f32;
            out.contrast = (200. * black / (white - black)).min(100.) as f32;
        }
    }
    Ok(out)
}

impl AutoMode {
    /// Sliders this mode writes, reset so the measuring render does not include them.
    pub fn cleared(self, sliders: &Sliders) -> Sliders {
        let mut s = sliders.clone();
        match self {
            Self::WhiteBalance => (s.temperature, s.tint) = (0., 0.),
            Self::Color => (s.exposure, s.contrast) = (0., 0.),
        }
        s
    }
}
