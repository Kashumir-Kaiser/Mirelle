use super::*;

#[test]
fn b13_rgb_stream_requires_exact_header_and_pixel_count() {
    const HEADER: &[u8] = b"P6\n1 1\n255\n";
    let stream = [HEADER, &[0, 10, 255]].concat();
    assert_eq!(read_rgb(&stream[..], HEADER, 3), Ok(vec![0, 10, 255]));
    for end in 0..stream.len() {
        assert_eq!(read_rgb(&stream[..end], HEADER, 3), Err(Code::Codec));
    }
    let mut too_long = stream.clone();
    too_long.extend([1, 2, 3]);
    let mut reader = &too_long[..];
    assert_eq!(read_rgb(&mut reader, HEADER, 3), Err(Code::Limit));
    assert_eq!(reader, [2, 3]);
    assert_eq!(
        read_rgb(&stream[..], b"P6\n2 1\n255\n", 3),
        Err(Code::Invalid)
    );
    assert_eq!(
        read_rgb(&stream[..], HEADER, usize::MAX),
        Err(Code::ImageLimit)
    );
}
