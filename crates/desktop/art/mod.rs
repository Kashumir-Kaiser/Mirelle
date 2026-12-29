//! Build-time animation drawings in the original illustration's 1254-unit space.
//! Feet and books never move. Each page follows the spine, independently of
//! the eyelids, ribbon, pen and cover. There is no runtime vector renderer.
use tiny_skia::*;
mod gestures;
pub const SIZE: u32 = 384;
const INK: u32 = 0x291b30;
const BRASS: u32 = 0xe9b95a;
const GOLD: u32 = 0xffe19d;
const PAPER: u32 = 0xfff2d9;
const INDIGO: u32 = 0x182b49;
type Point2 = (f32, f32);
fn paint(rgb: u32) -> Paint<'static> {
    let mut paint = Paint::default();
    paint.set_color_rgba8((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8, 255);
    paint
}
fn shape(pix: &mut Pixmap, path: &Path, color: u32) {
    pix.fill_path(
        path,
        &paint(color),
        FillRule::Winding,
        Transform::identity(),
        None,
    )
}
fn line(pix: &mut Pixmap, path: &Path, color: u32, thickness: f32) {
    pix.stroke_path(
        path,
        &paint(color),
        &Stroke {
            width: thickness,
            line_cap: LineCap::Round,
            line_join: LineJoin::Round,
            ..Default::default()
        },
        Transform::identity(),
        None,
    );
}
fn polygon(points: &[Point2]) -> Path {
    let mut p = PathBuilder::new();
    p.move_to(points[0].0, points[0].1);
    for &(x, y) in &points[1..] {
        p.line_to(x, y);
    }
    p.close();
    p.finish().unwrap()
}
fn arc(a: Point2, b: Point2, c: Point2) -> Path {
    let mut p = PathBuilder::new();
    p.move_to(a.0, a.1);
    p.quad_to(b.0, b.1, c.0, c.1);
    p.finish().unwrap()
}
fn shine(pix: &mut Pixmap, x: f32, y: f32, r: f32) {
    let star = polygon(&[
        (x, y - r),
        (x - r * 0.24, y - r * 0.2),
        (x - r * 0.78, y),
        (x - r * 0.24, y + r * 0.2),
        (x, y + r),
        (x + r * 0.24, y + r * 0.2),
        (x + r * 0.78, y),
        (x + r * 0.24, y - r * 0.2),
    ]);
    line(pix, &star, 0xb6732f, 2.);
    shape(pix, &star, GOLD);
}
fn eye(pix: &mut Pixmap, left: bool, lower: f32) {
    let ((a, b, c), (cx, cy, r)) = if left {
        (
            ((567., 277.), (611., 212.), (635., 263.)),
            (611. + 4. * lower, 251. + 20. * lower, 19.),
        )
    } else {
        (
            ((692., 233.), (716., 179.), (733., 236.)),
            (714. + 4. * lower, 222. + 15. * lower, 13.),
        )
    };
    if lower > 0.4 {
        let skin = if left {
            arc((570., 259.), (608., 207.), (639., 239.))
        } else {
            arc((696., 218.), (716., 191.), (731., 207.))
        };
        line(pix, &skin, 0xf6dbd1, if left { 16. } else { 11. });
    }
    let mut outline = PathBuilder::new();
    outline.move_to(a.0, a.1);
    outline.quad_to(b.0, b.1, c.0, c.1);
    if left {
        outline.quad_to(594., 286., a.0, a.1);
    } else {
        outline.quad_to(703., 254., a.0, a.1);
    }
    outline.close();
    let eye = outline.finish().unwrap();
    shape(pix, &eye, 0xfff8f5);
    let mut clip = Mask::new(pix.width(), pix.height()).unwrap();
    clip.fill_path(&eye, FillRule::Winding, true, Transform::identity());
    let mut disk = |x, y, r, color| {
        let path = PathBuilder::from_circle(x, y, r).unwrap();
        pix.fill_path(
            &path,
            &paint(color),
            FillRule::Winding,
            Transform::identity(),
            Some(&clip),
        );
    };
    disk(cx, cy, r + 2., 0x271b34);
    disk(cx, cy, r - 0.4, 0x7084ba);
    disk(cx, cy + 5., r * 0.74, 0xb9ddfa);
    disk(cx, cy, r * 0.43, 0x24203b);
    disk(cx + r * 0.23, cy - r * 0.26, r * 0.22, 0xffffff);
    disk(cx - r * 0.39, cy + r * 0.18, r * 0.1, 0xffffff);
    let mut lid = PathBuilder::new();
    lid.move_to(a.0, a.1);
    lid.quad_to(b.0, b.1 - 7., c.0, c.1 - 7.);
    lid.quad_to(b.0, b.1 + 42. * lower, a.0, a.1);
    shape(pix, &lid.finish().unwrap(), 0xf2d3cb);
    let lash = arc(a, (b.0, b.1 + 42. * lower), (c.0, c.1 - 7.));
    line(pix, &lash, 0x341f27, if left { 7. } else { 5. });
    if left {
        line(
            pix,
            &arc((555., 277.), (566., 277.), (576., 270.)),
            0x28121c,
            4.,
        );
    }
}

fn leaf(pix: &mut Pixmap, frame: u8) {
    if !(1..=4).contains(&frame) {
        return;
    }
    // Two corners at different heights give the paper a curl across the binding.
    let (tx, ty, bx, by, bend) = match frame {
        1 => (720., 583., 746., 638., -9.),
        2 => (614., 524., 685., 552., -22.),
        3 => (566., 537., 647., 584., -22.),
        _ => (612., 611., 628., 667., -12.),
    };
    let mut page = PathBuilder::new();
    page.move_to(754., 671.);
    page.quad_to((tx + 754.) * 0.5 + bend, ty + 14., tx, ty);
    page.quad_to((tx + bx) * 0.5 + 14., (ty + by) * 0.5 - 15., bx, by);
    page.quad_to((bx + 788.) * 0.5, by - 9., 787., 697.);
    page.quad_to(780., 684., 754., 671.);
    let p = page.finish().unwrap();
    shape(pix, &p, if frame == 3 { 0xe6c895 } else { PAPER });
    line(pix, &p, 0x673f2d, 3.);
    line(
        pix,
        &arc(
            (780., 688.),
            ((bx + 778.) * 0.5, by - 14.),
            (bx - 4., by - 5.),
        ),
        0xcf9b5a,
        2.,
    );
    for i in 1..=4 {
        let u = i as f32 * 0.14;
        let start = (754. + (787. - 754.) * u, 674. + 19. * u);
        let (x, y) = (tx + (bx - tx) * u, ty + (by - ty) * u);
        line(
            pix,
            &arc(start, ((start.0 + x) * 0.5, y), (x, y + 5.)),
            0xd3ad7e,
            1.4,
        );
    }
}
fn cover(pix: &mut Pixmap, frame: u8) {
    if !(2..=6).contains(&frame) {
        return;
    }
    // The spine stays in the hand. The moving board travels in front
    // of the cloak, unforeshortening when it lands on the left pages.
    // Nothing outside the original cutout is repainted or re-masked.
    let lift: f32 = [0., 0., 0.88, 0.07, 0., 0.35, 1.][frame as usize];
    // The narrow rear board remains in her right hand as the fore-edge
    // closes. The gilt line follows the fold instead of crossing her fingers.
    let mut back = PathBuilder::new();
    back.move_to(738., 662.);
    back.quad_to(786., 660., 840., 646.);
    back.line_to(855., 645.);
    back.line_to(870., 654.);
    back.quad_to(820., 669., 778., 694.);
    back.close();
    let back = back.finish().unwrap();
    shape(pix, &back, INDIGO);
    line(pix, &back, INK, 6.);
    line(pix, &back, BRASS, 2.);
    line(
        pix,
        &arc((767., 669.), (813., 658.), (853., 649.)),
        BRASS,
        2.,
    );
    line(
        pix,
        &arc((773., 680.), (813., 664.), (857., 653.)),
        BRASS,
        2.,
    );
    let at = |u: f32, v: f32| {
        let on_edge = |closed: f32, raised: f32| closed + (raised - closed) * lift;
        let x = on_edge(575. + 27. * v, 588. + 115. * v);
        let y = on_edge(688. + 54. * v, 524. + 30. * v);
        let curl = 4. * u * (1. - u);
        (
            x * (1. - u) + (737. + 42. * v) * u + 2. * curl,
            y * (1. - u) + (653. + 40. * v) * u - (15. + 5. * lift) * curl,
        )
    };
    let board = |a: f32, b: f32| {
        let mut corners = Vec::with_capacity(26);
        for i in 0..=12 {
            corners.push(at(a + (1. - 2. * a) * i as f32 / 12., b));
        }
        for i in (0..=12).rev() {
            corners.push(at(a + (1. - 2. * a) * i as f32 / 12., 1. - b));
        }
        polygon(&corners)
    };
    let cover = board(0., 0.);
    let mut p = paint(INDIGO);
    p.shader = LinearGradient::new(
        Point::from_xy(670., 630. - lift * 122.),
        Point::from_xy(750., 710.),
        vec![
            GradientStop::new(0., Color::from_rgba8(74, 104, 143, 255)),
            GradientStop::new(1., Color::from_rgba8(24, 34, 59, 255)),
        ],
        SpreadMode::Pad,
        Transform::identity(),
    )
    .unwrap();
    pix.fill_path(&cover, &p, FillRule::Winding, Transform::identity(), None);
    line(pix, &cover, INK, 7.);
    line(pix, &cover, BRASS, 2.);
    line(pix, &board(0.05, 0.12), BRASS, 2.);
    let center = at(0.52, 0.51);
    let ring =
        PathBuilder::from_oval(Rect::from_xywh(center.0 - 23., center.1 - 14., 46., 28.).unwrap())
            .unwrap();
    line(pix, &ring, BRASS, 3.);
    shine(pix, center.0, center.1, 17.);
    if frame == 4 {
        shine(pix, 730., 626., 21.);
        shine(pix, 741., 593., 9.);
    }
}

pub fn draw(source: &Pixmap, tag: &str, f: u8) -> Pixmap {
    let mut p = source.clone();
    let down = match tag {
        "read" | "work" => 1.,
        "look" if f == 0 => 0.54,
        "saved" if f >= 6 => 1.,
        "saved" if (3..=4).contains(&f) => 0.72,
        _ => 0.,
    };
    if down > 0. {
        eye(&mut p, true, down);
        eye(&mut p, false, down);
    }
    if tag == "turn" {
        let i = f as usize;
        gestures::pen(&mut p, [0.56, 0.95, 1., 0.91, 0.53, 0.29][i]);
        leaf(&mut p, f);
        let (dx, dy, bow) = [
            (0., 0., 0.),
            (4., -2., 0.),
            (26., -6., 3.),
            (51., -23., 16.),
            (20., -8., 30.),
            (29., -5., 9.),
        ][i];
        gestures::ribbon(&mut p, dx, dy, bow);
        if f == 5 {
            shine(&mut p, 838., 656., 13.);
        }
    }
    if tag == "saved" {
        let i = f as usize;
        gestures::pen(&mut p, [0.71, 1., 1., 0.95, 0.91, 1., 0.43, 0.][i]);
        let (dx, dy, bow) = [
            (22., -4., 9.),
            (-21., -9., -2.),
            (-40., -19., -16.),
            (-12., -2., -11.),
            (-4., -1., -5.),
            (13., -2., 2.),
            (6., -1., 4.),
            (0., 0., 0.),
        ][i];
        gestures::ribbon(&mut p, dx, dy, bow);
        cover(&mut p, f);
    }
    if tag == "work" {
        gestures::writing(&mut p);
    }
    if tag == "attention" {
        gestures::pen(&mut p, 0.85);
        let mouth = arc((682., 320.), (699., 312.), (713., 309.));
        line(&mut p, &mouth, 0xf6dcd4, 15.);
        line(
            &mut p,
            &arc((686., 317.), (696., 309.), (709., 312.)),
            0x833f41,
            3.,
        );
        let brow = arc((587., 196.), (607., 180.), (629., 184.));
        line(&mut p, &brow, 0x784939, 4.);
    }
    // Downsample only after compositing in premultiplied space.
    let mut out = Pixmap::new(SIZE, SIZE).unwrap();
    let scale = (SIZE as f32 - 10.) / source.width() as f32;
    out.draw_pixmap(
        0,
        0,
        p.as_ref(),
        &PixmapPaint {
            quality: FilterQuality::Bicubic,
            ..Default::default()
        },
        Transform::from_row(scale, 0., 0., scale, 5., 3.),
        None,
    );
    // Negative bicubic lobes can overshoot near a high-contrast edge.
    // UpdateLayeredWindow requires every premultiplied channel to be <= A.
    for [r, g, b, a] in out.data_mut().as_chunks_mut::<4>().0 {
        *r = (*r).min(*a);
        *g = (*g).min(*a);
        *b = (*b).min(*a);
    }
    let raw = out.data().to_vec();
    let row = SIZE as usize;
    for y in 0..row {
        for x in 0..row {
            let off = (y * row + x) * 4;
            let a = raw[off + 3] as u32;
            if a >= 248 {
                // Normalize nearly opaque interiors. Tiny coverage differences
                // at eye or brow strokes must not alter the drag alpha mask.
                for k in 0..3 {
                    out.data_mut()[off + k] = ((u32::from(raw[off + k]) * 255 + a / 2) / a) as u8;
                }
                out.data_mut()[off + 3] = 255;
                continue;
            }
            // Skip stray near-transparent pixels. The outline remains part of
            // the visible silhouette and transparent corners stay click-through.
            if x < 2 || y < 2 || x + 2 >= row || y + 2 >= row {
                out.data_mut()[off..off + 4].fill(0);
                continue;
            }
            let mut edge = 0u32;
            for j in (y - 2)..=(y + 2) {
                for i in (x - 2)..=(x + 2) {
                    if x.abs_diff(i) + y.abs_diff(j) <= 3 {
                        edge = edge.max(raw[(j * row + i) * 4 + 3] as u32);
                    }
                }
            }
            if edge < 56 {
                out.data_mut()[off..off + 4].fill(0);
            } else {
                let rim = (255 - a) * edge * 216 / (255 * 255);
                for (k, tone) in [255, 245, 221, 255].into_iter().enumerate() {
                    out.data_mut()[off + k] =
                        (raw[off + k] as u32 + rim * tone / 255).min(255) as u8;
                }
            }
        }
    }
    out
}

pub fn icon(size: u32) -> Pixmap {
    let mut p = Pixmap::new(256, 256).unwrap();
    shape(
        &mut p,
        &polygon(&[
            (15., 59.),
            (128., 84.),
            (241., 59.),
            (241., 194.),
            (128., 224.),
            (15., 194.),
        ]),
        INDIGO,
    );
    for side in [-1., 1.] {
        let mut page = PathBuilder::new();
        page.move_to(128., 85.);
        page.quad_to(128. + side * 50., 39., 128. + side * 103., 44.);
        page.line_to(128. + side * 103., 176.);
        page.quad_to(128. + side * 57., 165., 128., 206.);
        page.close();
        let page = page.finish().unwrap();
        shape(&mut p, &page, if side > 0. { PAPER } else { 0xf0d49e });
        line(&mut p, &page, INDIGO, 9.);
    }
    shine(&mut p, 76., 114., 41.);
    shape(
        &mut p,
        &polygon(&[
            (177., 60.),
            (207., 53.),
            (207., 155.),
            (192., 140.),
            (177., 165.),
        ]),
        0xb43a31,
    );
    let mut result = Pixmap::new(size, size).unwrap();
    let scale = size as f32 / 256.;
    result.draw_pixmap(
        0,
        0,
        p.as_ref(),
        &PixmapPaint {
            quality: FilterQuality::Bicubic,
            ..Default::default()
        },
        Transform::from_scale(scale, scale),
        None,
    );
    result
}
