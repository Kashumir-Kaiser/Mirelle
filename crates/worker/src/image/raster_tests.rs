use super::*;
#[test]
fn all_eight_orientations_are_applied_once() {
    let r = Raster {
        width: 3,
        height: 2,
        channels: 3,
        blue_first: false,
        key: None,
        bytes: (1..=6).flat_map(|v| [v, 0, 0]).collect(),
    };
    let expected = [
        [1, 2, 3, 4, 5, 6],
        [3, 2, 1, 6, 5, 4],
        [6, 5, 4, 3, 2, 1],
        [4, 5, 6, 1, 2, 3],
        [1, 4, 2, 5, 3, 6],
        [4, 1, 5, 2, 6, 3],
        [6, 3, 5, 2, 4, 1],
        [3, 6, 2, 5, 1, 4],
    ];
    for (i, order) in expected.into_iter().enumerate() {
        let doc = Document::Jpeg {
            width: 3,
            height: 2,
            orientation: (i + 1) as u8,
        };
        let mut v = vec![];
        r.sample(doc, Crop::fit(doc, 3).unwrap(), &mut v).unwrap();
        assert_eq!(
            v.as_chunks::<4>()
                .0
                .iter()
                .map(|p| p[2])
                .collect::<Vec<_>>(),
            order
        );
    }
}
