//! Ink in skin. It sits under the surface: it takes away part of the skin's own light, and the white shine on
//! the skin stays on top of it. All light is linear.

use crate::matting::gaussian_blur;

/// How much red, green and blue light black ink stops; skin lets some back, the bluest the most.
const FADED: [f32; 3] = [0.96, 0.945, 0.92];
/// Photo files keep colour in coarse blocks, so it is evened out over this many pixels.
const SMEARED: f32 = 4.0;
/// Skin is at least this much redder than it is blue. A grey photo isn't, and shine can't be told from skin there.
const REDDER: f32 = 1.1;

/// The usual colour of the pixels `skin` says are skin; white when there are none.
#[must_use]
pub fn usual_light(light: &[[f32; 3]], skin: &[bool]) -> [f32; 3] {
    [0, 1, 2].map(|k| {
        let mut on: Vec<f32> = light.iter().zip(skin).filter(|(p, skin)| **skin && p[k].is_finite()).map(|(p, _)| p[k]).collect();
        let half = on.len() / 2;
        if on.is_empty() { 1.0 } else { *on.select_nth_unstable_by(half, f32::total_cmp).1 }
    })
}

/// The white shine on each pixel of `w` × `h` skin whose usual colour is `usual`: what is left of its light after as
/// much as possible of the skin's own colour. Shine only adds light, so skin no brighter than usual has none.
#[must_use]
pub fn shine(light: &[[f32; 3]], w: usize, h: usize, usual: [f32; 3]) -> Vec<f32> {
    if usual[0] < REDDER * usual[2] || light.len() != w * h {
        return vec![0.0; light.len()];
    }
    let mean = |p: &[f32; 3]| (p[0] + p[1] + p[2]) / 3.0;
    let redness: Vec<f32> = light.iter().map(|p| (p[0] - p[2]) / mean(p).max(1e-3)).collect();
    let evened = gaussian_blur(&redness, w, h, SMEARED);
    let of = |(p, redness): (&[f32; 3], f32)| {
        let own = redness * mean(p).max(1e-3) / (usual[0] - usual[2]);
        let most = (mean(p) - mean(&usual)).min(p[0].min(p[1]).min(p[2])).max(0.0);
        (mean(p) - own * mean(&usual)).clamp(0.0, most)
    };
    light.iter().zip(evened).map(of).collect()
}

/// Skin of this `light` and `shine` with ink in it that stops the share `stops` of red, green and blue light.
#[must_use]
pub fn inked(light: [f32; 3], shine: f32, stops: [f32; 3]) -> [f32; 3] {
    [0, 1, 2].map(|k| light[k] - (light[k] - shine).max(0.0) * FADED[k] * stops[k].clamp(0.0, 1.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ink_darkens_the_skin_and_the_shine_stays() {
        let (skin, wet) = ([0.5, 0.3, 0.2], [0.8, 0.6, 0.5]);
        let (w, h) = (60, 20);
        let light: Vec<[f32; 3]> = (0..w * h).map(|i| if i % w < 40 { skin } else { wet }).collect();
        let usual = usual_light(&light, &vec![true; w * h]);
        assert_eq!(usual, skin);
        let shine = shine(&light, w, h, usual);
        let (dull, bright) = (10 * w + 10, 10 * w + 55);
        assert!(shine[dull] < 0.01 && shine[bright] > 0.1, "{} and {}", shine[dull], shine[bright]);
        let black = |i: usize| inked(light[i], shine[i], [1.0; 3]);
        assert!(black(dull)[0] < skin[0] * 0.1);
        assert!(black(bright)[0] > black(dull)[0] + 0.1, "shine lies on top of the ink");
        assert_eq!(inked(skin, 0.0, [0.0; 3]), skin, "no ink changes nothing");
    }

    #[test]
    fn a_grey_photo_has_no_shine() {
        let light = [[0.2; 3], [0.9; 3]];
        assert_eq!(shine(&light, 2, 1, [0.2; 3]), [0.0; 2]);
    }
}
