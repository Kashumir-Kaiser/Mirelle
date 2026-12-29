use super::*;
use std::io::Cursor;

fn photo() -> Document {
    Document::Jpeg {
        width: 4000,
        height: 3000,
        orientation: 6,
    }
}

fn view(x: u32, y: u32, width: u32, height: u32) -> Crop {
    Crop {
        x,
        y,
        width,
        height,
        out_width: width,
        out_height: height,
    }
}

fn pair(area: Crop) -> Vec<u8> {
    let mut data = vec![];
    for side in [0_u8, 255] {
        for y in area.y..area.y + area.height {
            for x in area.x..area.x + area.width {
                data.extend_from_slice(&[side, x as u8, y as u8, 255]);
            }
        }
    }
    data
}

#[test]
fn b13_reads_both_views_in_order_and_rejects_short_or_extra_bytes() {
    let doc = photo();
    let crop = Crop::fit(doc, 256).unwrap();
    let area = crop.fit_detail(doc).unwrap().unwrap();
    let n = crop.length(doc).unwrap() / 2;
    let m = area.length(doc).unwrap() / 2;
    let mut data = Vec::new();
    for side in [1, 2] {
        data.extend(vec![side; n]);
        data.extend(vec![side + 2; m]);
    }
    assert_eq!(data.len(), crop.response_bytes(doc).unwrap());
    let (visible, extra) = read_pair(&data[..], doc, crop).unwrap();
    let detail = extra.unwrap();
    assert_eq!(visible.crop, crop);
    assert_eq!(detail.crop, area);
    assert_eq!(visible.pixels, [vec![1; n], vec![2; n]].concat());
    assert_eq!(detail.pixels, [vec![3; m], vec![4; m]].concat());
    for len in [0, n, n + m, n + m + n, data.len() - 1] {
        assert!(matches!(
            read_pair(Cursor::new(&data[..len]), doc, crop),
            Err(Code::Invalid)
        ));
    }
    data.push(0);
    assert!(matches!(
        read_pair(Cursor::new(data), doc, crop),
        Err(Code::Invalid)
    ));
}

#[test]
fn b13_details_preserve_both_sides_at_edges_for_all_orientations() {
    for orientation in 1..=8 {
        let doc = Document::Jpeg {
            width: 4001,
            height: 3001,
            orientation,
        };
        let (w, h) = doc.dimensions().unwrap();
        let fit = Crop::fit(doc, 256).unwrap();
        let a = fit.fit_detail(doc).unwrap().unwrap();
        let region = view((w - 257) / 2, (h - 173) / 2, 257, 173);
        let d = Detail {
            row: 7,
            first: None,
            rows: None,
            pair: Preview {
                crop: a,
                pixels: pair(a),
            },
        };
        for req in [
            region,
            view(a.x, a.y, 1, 1),
            view(a.x + a.width - 2, a.y + a.height - 3, 2, 3),
        ] {
            assert_eq!(d.extract(7, doc, req).unwrap().pixels, pair(req));
            assert!(!d.matches(8, req));
        }
        for miss in [
            view(a.x - 1, a.y, 12, 12),
            view(a.x, a.y - 1, 1, 1),
            view(a.x + a.width - 1, a.y, 2, 1),
            view(a.x, a.y + a.height - 1, 1, 2),
            Crop {
                out_height: 1,
                ..region
            },
            Crop {
                out_width: 1,
                ..region
            },
        ] {
            assert!(matches!(d.extract(7, doc, miss), Err(Code::Invalid)));
        }
    }
}

#[test]
fn b13_pans_use_one_area_and_fit_switches_stay_within_eight_mib() {
    let doc = photo();
    for (x, y) in [
        (0, 0),
        (2744, 3744),
        (5, 3721),
        (2719, 19),
        (1372, 1872),
        (1301, 1999),
    ] {
        let crop = view(x, y, 256, 256);
        let tile = with_margin(doc, crop).unwrap();
        assert_eq!((tile.width, tile.height), (384, 384));
        let d = Detail {
            row: 1,
            first: None,
            rows: None,
            pair: Preview {
                crop: tile,
                pixels: pair(tile),
            },
        };
        for dx in [-64i32, 0, 64] {
            for dy in [-64i32, 0, 64] {
                let v = view(
                    x.saturating_add_signed(dx).min(2744),
                    y.saturating_add_signed(dy).min(3744),
                    256,
                    256,
                );
                let sliced = d.extract(1, doc, v).unwrap();
                assert_eq!(sliced.pixels, pair(v));
                assert!(sliced.pixels.len() + d.pair.pixels.len() <= 8 << 20);
            }
        }
    }
    for size in [1, 2, 100, 128, 230, 256, 400, 512, 513, 768, 1024] {
        let fit = Crop::fit(doc, size).unwrap();
        let shown = view(0, 0, size, size);
        let extra = with_margin(doc, shown).unwrap();
        assert!(fit.response_bytes(doc).unwrap() <= 8 << 20);
        assert!(extra.response_bytes(doc).unwrap() <= 8 << 20);
        if extra != shown {
            assert!(extra.response_bytes(doc).unwrap() + shown.length(doc).unwrap() <= 8 << 20);
        }
    }
    for doc in [
        Document::Png {
            width: 2000,
            height: 2000,
        },
        Document::Jpeg {
            width: 256,
            height: 1024,
            orientation: 1,
        },
    ] {
        let crop = Crop::fit(doc, 128).unwrap();
        assert!(crop.fit_detail(doc).unwrap().is_none());
        let direct = view(0, 0, 128, 128);
        assert_eq!(with_margin(doc, direct), Ok(direct));
        let raw = pair(direct);
        let (p, other) = read_pair(&raw[..], doc, direct).unwrap();
        assert_eq!(p.pixels, raw);
        assert!(other.is_none());
    }
}

#[test]
fn b13_malformed_geometry_or_missing_pixels_cannot_return_data() {
    let c = view(3, 3, 8, 8);
    let d = Detail {
        row: 1,
        first: None,
        rows: None,
        pair: Preview {
            crop: c,
            pixels: vec![0; 511],
        },
    };
    let doc = photo();
    assert!(matches!(d.extract(1, doc, c), Err(Code::Invalid)));
    for bad in [
        view(u32::MAX, 2, 2, 2),
        view(2, u32::MAX, 2, 2),
        view(2, 2, 0, 9),
    ] {
        assert!(d.extract(1, doc, bad).is_err());
        assert!(with_margin(doc, bad).is_err());
        assert!(bad.response_bytes(doc).is_err());
    }
}
