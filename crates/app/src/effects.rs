//! FrankerFaceZ's effects: words like `ffzW` that change the emote before them.
//! The movements and timing are the same as in its browser extension.

use chat_core::emotes::effect::*;
use image::RgbaImage;

/// What has to be done to the pixels, since the GPU only moves and scales.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Look {
    pub flip_x: bool,
    pub flip_y: bool,
    red: bool,
    cursed: bool,
    /// In degrees, like `turn`.
    hue: i32,
    pub turn: i32,
}

/// How an emote is drawn at one moment. Distances are for one 32 px tall.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub look: Look,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    /// Scales from the bottom instead of the middle.
    pub standing: bool,
}

const MOVING: u32 = SLIDE | APPEAR | LEAVE | ROTATE | RAINBOW | SHAKE | JAM | BOUNCE;

pub fn moves(effects: u32) -> bool {
    effects & MOVING != 0
}

/// Percent of the way, then X, Y, width and height.
type Key = [f32; 5];

const APPEARING: [Key; 12] = [
    [0., -18., 0., 0., 0.],
    [20., -18., 0., 0.1, 0.1],
    [25., -16., 0.12, 0.2, 0.2],
    [30., -14., -1.2, 0.3, 0.3],
    [35., -12., 0.24, 0.4, 0.4],
    [40., -10., -2., 0.5, 0.5],
    [45., -8., 1.2, 0.6, 0.6],
    [50., -6., -2.1, 0.7, 0.7],
    [55., -4., 1.6, 0.8, 0.8],
    [60., -2., -2.7, 0.9, 0.9],
    [65., 0., 0., 1., 1.],
    [100., 0., 0., 1., 1.],
];
const LEAVING: [Key; 13] = [
    [0., 0., 0., 1., 1.],
    [39.99, 0., 0., 1., 1.],
    [40., 0., -2.7, -0.9, 0.9],
    [45., -2., 1.6, -0.8, 0.8],
    [50., -4., -2.1, -0.7, 0.7],
    [55., -6., 1.2, -0.6, 0.6],
    [60., -8., -2., -0.5, 0.5],
    [65., -10., 0.24, -0.4, 0.4],
    [70., -12., -1.2, -0.3, 0.3],
    [75., -14., 0.12, -0.2, 0.2],
    [80., -16., 0., -0.1, 0.1],
    [85., -18., 0., 0., 0.],
    [100., -18., 0., 0., 0.],
];
const SHAKING: [Key; 11] = [
    [0., 1., 1., 1., 1.],
    [10., -1., -2., 1., 1.],
    [20., -3., 0., 1., 1.],
    [30., 3., 2., 1., 1.],
    [40., 1., -1., 1., 1.],
    [50., -1., 2., 1., 1.],
    [60., -3., 1., 1., 1.],
    [70., 3., 1., 1., 1.],
    [80., -1., -1., 1., 1.],
    [90., 1., 2., 1., 1.],
    [100., 1., -2., 1., 1.],
];
/// Percent of the way, X, Y and degrees.
const JAMMING: [[f32; 4]; 11] = [
    [0., -2., -2., -6.],
    [10., -1.5, -2., -8.],
    [20., 1., -1.5, -8.],
    [30., 3., 2.5, -6.],
    [40., 3., 4., -2.],
    [50., 2., 4., 3.],
    [60., 1., 4., 3.],
    [70., -0.5, 3., 2.],
    [80., -1.25, 1., 0.],
    [90., -1.75, -0.5, -2.],
    [100., -2., -2., -5.],
];
/// Half of it; the other half is the same, facing the other way.
const BOUNCING: [[f32; 3]; 7] = [
    [0., -1.2, 0.3],
    [10., -1., 0.4],
    [30., -0.9, 0.8],
    [50., -0.8, 1.],
    [70., -0.9, 0.8],
    [90., -1., 0.4],
    [100., -1.2, 0.3],
];

/// What is `at` percent of the way through some keyframes.
fn between<const N: usize>(keys: &[[f32; N]], at: f32) -> [f32; N] {
    let next = keys.partition_point(|key| key[0] <= at).clamp(1, keys.len() - 1);
    let (a, b) = (keys[next - 1], keys[next]);
    let part = ((at - a[0]) / (b[0] - a[0])).clamp(0., 1.);
    std::array::from_fn(|ix| a[ix] + (b[ix] - a[ix]) * part)
}

/// How far into a loop of `length` ms, in percent.
fn percent(now: u64, length: u64) -> f32 {
    (now % length) as f32 / length as f32 * 100.
}

/// `now` is None if nothing should move.
pub fn pose(effects: u32, now: Option<u64>) -> Pose {
    let has = |effect| effects & effect != 0;
    let mut look = Look {
        flip_x: has(FLIP_X),
        flip_y: has(FLIP_Y),
        red: has(HYPER_RED),
        cursed: has(CURSED),
        ..Look::default()
    };
    let (mut standing, mut turn) = (false, 0.);
    let mut key = [0., 0., 0., 1., 1.];
    if let Some(now) = now {
        // As in a browser, one movement replaces another.
        if has(BOUNCE) {
            standing = true;
            // It turns around a quarter of the way in.
            let at = percent(now + 125, 500) * 2.;
            let [_, width, height] = between(&BOUNCING, at % 100.);
            key = [0., 0., 0., if at < 100. { -width } else { width }, height];
        } else if has(JAM) {
            let [_, x, y, degrees] = between(&JAMMING, percent(now, 600));
            (key, turn) = ([0., x, y, 1., 1.], degrees);
        } else if has(SHAKE) {
            key = between(&SHAKING, percent(now, 100));
        } else if has(ROTATE) && !has(SLIDE) {
            turn = (percent(now, 1500) / 100. * 36.).floor() * 10.;
        } else if has(APPEAR) && (!has(LEAVE) || now % 6000 < 3000) {
            key = between(&APPEARING, percent(now, 3000));
        } else if has(LEAVE) {
            key = between(&LEAVING, percent(now, 3000));
        }
        if has(RAINBOW) {
            look.hue = (percent(now, 2000) / 100. * 36.) as i32 * 10;
        }
    }
    let [_, mut x, mut y, width, height] = key;
    // All of that happens to the flipped picture.
    if look.flip_x {
        (x, turn) = (-x, -turn);
    }
    if look.flip_y {
        (y, turn) = (-y, -turn);
    }
    look.flip_x ^= width < 0.;
    look.turn = turn.round() as i32;
    Pose { look, x, y, width: width.abs(), height, standing }
}

/// How far a picture that repeats has moved to the left, from 0 to 1.
/// `width` is for an emote that is 32 px tall.
pub fn slid(now: u64, width: f32) -> f32 {
    percent(now, ((500. * width / 32.) as u64).max(1)) / 100.
}

type Matrix = [[f32; 3]; 3];

/// Colors go from 0 to 1, red first.
fn recolor(color: [f32; 3], look: Look, hue: &Matrix) -> [f32; 3] {
    let each = |c: [f32; 3], f: &dyn Fn(f32) -> f32| c.map(|v| f(v).clamp(0., 1.));
    let mix = |c: [f32; 3], m: &Matrix| {
        m.map(|row| (row[0] * c[0] + row[1] * c[1] + row[2] * c[2]).clamp(0., 1.))
    };
    let mut c = color;
    if look.red {
        const SEPIA: Matrix = [[0.393, 0.769, 0.189], [0.349, 0.686, 0.168], [0.272, 0.534, 0.131]];
        c = mix(each(c, &|v| v * 0.2), &SEPIA);
        c = each(c, &|v| v * 2.2);
        c = each(c, &|v| (v - 0.5) * 3. + 0.5);
        c = mix(c, &saturate(8.));
    }
    if look.cursed {
        c = mix(c, &saturate(0.));
        c = each(c, &|v| v * 0.7);
        c = each(c, &|v| (v - 0.5) * 2.5 + 0.5);
    }
    if look.hue != 0 { mix(c, hue) } else { c }
}

/// How bright each color looks.
const LIGHT: [f32; 3] = [0.213, 0.715, 0.072];

fn saturate(by: f32) -> Matrix {
    let own = |row, column| if row == column { by } else { 0. };
    std::array::from_fn(|r| std::array::from_fn(|c| LIGHT[c] * (1. - by) + own(r, c)))
}

fn turn_hue(degrees: i32) -> Matrix {
    const SIN: Matrix = [[-0.213, -0.715, 0.928], [0.143, 0.140, -0.283], [-0.787, 0.715, 0.072]];
    let (sin, cos) = (degrees as f32).to_radians().sin_cos();
    let gray = saturate(0.);
    let own = saturate(1.);
    std::array::from_fn(|r| {
        std::array::from_fn(|c| gray[r][c] + cos * (own[r][c] - gray[r][c]) + sin * SIN[r][c])
    })
}

/// Makes a changed copy of a BGRA picture. `stretch` is how much wider it is
/// drawn. A turned picture gets room for its corners; also returns how much
/// larger that made it.
pub fn bake(pixels: &[u8], size: (u32, u32), look: Look, stretch: f32) -> (RgbaImage, [f32; 2]) {
    let (width, height) = (size.0 as f32, size.1 as f32);
    let hue = turn_hue(look.hue);
    let pixel = |x: i32, y: i32| -> [f32; 4] {
        if x < 0 || y < 0 || x >= size.0 as i32 || y >= size.1 as i32 {
            return [0.; 4];
        }
        let x = if look.flip_x { size.0 as i32 - 1 - x } else { x };
        let y = if look.flip_y { size.1 as i32 - 1 - y } else { y };
        let at = (y as usize * size.0 as usize + x as usize) * 4;
        std::array::from_fn(|ix| f32::from(pixels[at + ix]) / 255.)
    };
    let colored = |[blue, green, red, alpha]: [f32; 4]| {
        let [red, green, blue] = recolor([red, green, blue], look, &hue);
        image::Rgba([blue, green, red, alpha].map(|v| (v * 255.).round() as u8))
    };
    if look.turn == 0 && (stretch - 1.).abs() < 0.05 {
        let copy = |x, y| colored(pixel(x as i32, y as i32));
        return (RgbaImage::from_fn(size.0, size.1, copy), [1., 1.]);
    }
    let wide = width * stretch;
    let (sin, cos) = (look.turn as f32).to_radians().sin_cos();
    let room = |a: f32, b: f32| (a * cos.abs() + b * sin.abs()).ceil().max(1.);
    let (out_width, out_height) = (room(wide, height), room(height, wide));
    let image = RgbaImage::from_fn(out_width as u32, out_height as u32, |x, y| {
        // Where this pixel comes from.
        let (x, y) = (x as f32 + 0.5 - out_width / 2., y as f32 + 0.5 - out_height / 2.);
        let from_x = ((x * cos + y * sin) + wide / 2.) / stretch - 0.5;
        let from_y = (y * cos - x * sin) + height / 2. - 0.5;
        let (left, top) = (from_x.floor(), from_y.floor());
        let (right, down) = (from_x - left, from_y - top);
        let mut sum = [0.; 4];
        for (dx, dy, part) in [
            (0, 0, (1. - right) * (1. - down)),
            (1, 0, right * (1. - down)),
            (0, 1, (1. - right) * down),
            (1, 1, right * down),
        ] {
            let color = pixel(left as i32 + dx, top as i32 + dy);
            // What can't be seen has no say in the color.
            let part = part * color[3];
            (0..3).for_each(|ix| sum[ix] += color[ix] * part);
            sum[3] += part;
        }
        let alpha = sum[3];
        if alpha > 0. {
            sum = [sum[0] / alpha, sum[1] / alpha, sum[2] / alpha, alpha];
        }
        colored(sum)
    });
    (image, [out_width / wide, out_height / height])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn effects_move_and_stay_put() {
        let still = pose(BOUNCE | JAM | RAINBOW | APPEAR, None);
        assert_eq!((still.look, still.width, still.height), (Look::default(), 1., 1.));
        let cursed = pose(CURSED, None).look;
        assert!(cursed != Look::default(), "that one doesn't move");

        assert_eq!(pose(APPEAR, Some(0)).width, 0.);
        assert_eq!(pose(APPEAR, Some(2900)).width, 1.);
        assert_eq!(pose(LEAVE, Some(100)).width, 1.);
        assert_eq!(pose(LEAVE, Some(2900)).height, 0.);
        assert_eq!(pose(APPEAR | LEAVE, Some(2900)).width, 1.);
        assert_eq!(pose(APPEAR | LEAVE, Some(5900)).width, 0.);
        assert_eq!(pose(ROTATE, Some(375)).look.turn, 90);
        assert_eq!(pose(ROTATE | FLIP_X, Some(375)).look.turn, -90);

        let bounce = |now| {
            let pose = pose(BOUNCE, Some(now));
            ((pose.width * 10.).round(), (pose.height * 10.).round(), pose.look.flip_x)
        };
        assert_eq!(bounce(0), (8., 10., false));
        assert_eq!(bounce(100), (10., 4., false));
        assert_eq!(bounce(250), (8., 10., true));
        assert_eq!((slid(0, 32.), slid(250, 32.), slid(250, 64.)), (0., 0.5, 0.25));
    }

    #[test]
    fn pictures_are_flipped_turned_and_colored() {
        // Red, then see-through green, in BGRA.
        let pixels = [0, 0, 255, 255, 0, 255, 0, 0];
        let look = |effects, now| pose(effects, now).look;
        let bake = |look| bake(&pixels, (2, 1), look, 1.).0;
        assert_eq!(bake(look(FLIP_X, None)).get_pixel(1, 0).0, [0, 0, 255, 255]);

        // A quarter turn to the right puts the left side on top.
        let turned = bake(look(ROTATE, Some(375)));
        assert!(turned.height() >= 2 && turned.width() <= 2);
        let seen = |y| turned.enumerate_pixels().filter(|p| p.1 == y).map(|p| p.2.0[3]).max();
        assert!(seen(0) > seen(turned.height() - 1));

        let [blue, green, red, alpha] = bake(look(CURSED, None)).get_pixel(0, 0).0;
        assert!(blue == green && green == red && alpha == 255);
        let (wide, larger) = super::bake(&pixels, (2, 1), Look::default(), 2.);
        assert_eq!((wide.dimensions(), larger), ((4, 1), [1., 1.]));
        // A third of the way around, red is mostly green.
        let [blue, green, red, _] = bake(look(RAINBOW, Some(667))).get_pixel(0, 0).0;
        assert!(green > red && green > blue);
        let [blue, green, red, _] =
            super::bake(&[200; 4], (1, 1), look(HYPER_RED, None), 1.).0.get_pixel(0, 0).0;
        assert!(red > green && red > blue);
    }
}
