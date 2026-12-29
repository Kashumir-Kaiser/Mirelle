//! Ink, pen and ribbon paths are registered to the folio in the source drawing.
//! All coordinates are local to that drawing. Nothing moves the book stack.
use super::*;

/// The nib rotates around the grip while the index finger stays in front of it.
pub(super) fn pen(p: &mut Pixmap, lift: f32) {
    if lift == 0. {
        return;
    }
    // Folds under the moving shaft.
    let fabric = polygon(&[
        (551., 589.),
        (561., 578.),
        (582., 588.),
        (576., 610.),
        (558., 598.),
    ]);
    shape(p, &fabric, 0x25314b);
    line(
        p,
        &arc((568., 621.), (580., 598.), (590., 570.)),
        0x9c713e,
        3.,
    );
    let cuff = polygon(&[
        (584., 588.),
        (625., 610.),
        (624., 620.),
        (604., 625.),
        (576., 609.),
    ]);
    shape(p, &cuff, 0xe1c1b3);
    line(
        p,
        &arc((596., 593.), (594., 608.), (600., 620.)),
        0xa7766a,
        3.,
    );
    let shadow = polygon(&[
        (663., 645.),
        (678., 646.),
        (699., 666.),
        (679., 669.),
        (663., 659.),
    ]);
    shape(p, &shadow, 0x986e64);
    let angle = 0.553 - lift * 0.53;
    let (vx, vy) = (angle.cos(), angle.sin());
    let point = |along: f32, cross: f32| {
        (
            635. + vx * along - vy * cross,
            634. + vy * along + vx * cross,
        )
    };
    // Rounded barrel, two bright inlays and a flared steel nib.
    let shaft = polygon(&[
        point(-82., -6.),
        point(-78., -9.),
        point(53., -7.),
        point(55., 6.),
        point(-79., 8.),
        point(-82., 5.),
    ]);
    shape(p, &shaft, 0x945928);
    line(p, &shaft, 0x281523, 4.);
    line(
        p,
        &arc(point(-77., -4.), point(-14., -5.), point(49., -3.)),
        GOLD,
        5.,
    );
    for t in [-72., -68., 37., 47.] {
        line(
            p,
            &arc(point(t, -7.), point(t + 1., 0.), point(t, 7.)),
            BRASS,
            3.,
        );
    }
    let nib = polygon(&[
        point(51., -6.),
        point(63., -6.),
        point(78., 0.),
        point(63., 6.),
        point(51., 6.),
    ]);
    shape(p, &nib, 0xffdeb0);
    line(p, &nib, 0x482233, 3.);
    line(
        p,
        &arc(point(60., 0.), point(69., 0.), point(78., 0.)),
        INK,
        1.8,
    );
    // The visible curve of the fingertip occludes a portion of the barrel.
    let mut finger = PathBuilder::new();
    finger.move_to(601., 625.);
    finger.quad_to(610., 620., 638., 616.);
    finger.quad_to(646., 614., 670., 637.);
    finger.quad_to(679., 647., 671., 651.);
    finger.quad_to(667., 654., 646., 636.);
    finger.quad_to(626., 641., 606., 636.);
    finger.close();
    let f = finger.finish().unwrap();
    shape(p, &f, 0xf9d9c8);
    line(p, &f, 0x583237, 3.2);
    line(
        p,
        &arc((604., 630.), (606., 639.), (619., 640.)),
        0xf9d9c8,
        7.,
    );
    line(
        p,
        &arc((624., 620.), (641., 614.), (651., 624.)),
        0xffffec,
        3.,
    );
}

/// A cloth strip with a fixed top seam. Its lower two control points travel
/// with a small delay, so it trails the turning page and settles once.
pub(super) fn ribbon(p: &mut Pixmap, dx: f32, dy: f32, bow: f32) {
    if dx == 0. && dy == 0. && bow == 0. {
        return;
    }
    // Continue the two adjacent skirt folds behind the free end.
    let left = polygon(&[(767., 714.), (783., 715.), (783., 820.), (772., 822.)]);
    shape(p, &left, 0x373351);
    let fold = polygon(&[(779., 711.), (788., 708.), (807., 818.), (778., 825.)]);
    shape(p, &fold, 0x2b2845);
    line(
        p,
        &arc((779., 719.), (777., 764.), (781., 814.)),
        0x29253e,
        5.,
    );
    let end = (787. + dx, 808. + dy);
    let mut fabric = PathBuilder::new();
    fabric.move_to(763., 692.);
    fabric.quad_to(775., 689., 785., 691.);
    fabric.cubic_to(798., 715., 793. + bow, 775. + dy, end.0 + 12., end.1 - 6.);
    fabric.line_to(end.0, end.1 - 11.);
    fabric.line_to(end.0 - 10., end.1 + 5.);
    fabric.cubic_to(766. + bow, 766. + dy, 779., 712., 763., 692.);
    let fabric = fabric.finish().unwrap();
    let mut paint = paint(0xb13533);
    paint.shader = LinearGradient::new(
        Point::from_xy(773., 693.),
        Point::from_xy(end.0, end.1),
        vec![
            GradientStop::new(0., Color::from_rgba8(118, 22, 36, 255)),
            GradientStop::new(0.46, Color::from_rgba8(208, 62, 53, 255)),
            GradientStop::new(1., Color::from_rgba8(155, 33, 45, 255)),
        ],
        SpreadMode::Pad,
        Transform::identity(),
    )
    .unwrap();
    p.fill_path(
        &fabric,
        &paint,
        FillRule::Winding,
        Transform::identity(),
        None,
    );
    line(p, &fabric, 0x361a2b, 3.7);
    let mut thread = PathBuilder::new();
    thread.move_to(782., 696.);
    thread.cubic_to(791., 724., 788. + bow, 768. + dy, end.0 + 6., end.1 - 15.);
    line(p, &thread.finish().unwrap(), 0xf78b65, 2.4);
}

pub(super) fn writing(p: &mut Pixmap) {
    for i in 0..3 {
        let d = i as f32 * 6.;
        line(
            p,
            &arc((647., 694. + d), (680., 670. + d), (722., 674. + d)),
            0x957752,
            2.4,
        );
    }
    line(
        p,
        &arc((683., 675.), (703., 668.), (723., 669.)),
        INDIGO,
        3.,
    );
    shine(p, 696., 668., 17.);
}
