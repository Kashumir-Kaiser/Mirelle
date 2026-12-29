use super::*;
#[test]
fn orientation_and_bad_directories() {
    let mut bytes = b"II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0".to_vec();
    assert_eq!(exif(&bytes), Ok(6));
    for n in 0..bytes.len() {
        assert!(exif(&bytes[..n]).is_err());
    }
    bytes[18] = 9;
    assert_eq!(exif(&bytes), Err(Code::Metadata));
    bytes[18] = 1;
    bytes[22] = 8;
    assert_eq!(exif(&bytes), Err(Code::Metadata));
}

#[test]
fn i08_interoperability_and_gps_links_must_stay_in_the_same_exif_record() {
    // Big-endian IFD0 with orientation and an Exif subdirectory.
    let mut bytes = b"MM\0*\0\0\0\x08\0\x02\x01\x12\0\x03\0\0\0\x01\0\x08\0\0".to_vec();
    bytes.extend_from_slice(b"\x87\x69\0\x04\0\0\0\x01\0\0\0\x26\0\0\0\0");
    // ASCII text stored immediately after this subdirectory.
    bytes.extend_from_slice(b"\0\x01\x90\x03\0\x02\0\0\0\x06\0\0\0\x38\0\0\0\0Hello\0");
    for link in [0x8769u16, 0x8825, 0xa005] {
        bytes[22..24].copy_from_slice(&link.to_be_bytes());
        assert_eq!(exif(&bytes), Ok(8));
    }
    for (i, n) in [
        (3, 0),
        (13, 2),
        (17, 0),
        (25, 3),
        (33, 8),
        (33, 255),
        (43, 16),
        (47, 7),
        (51, 57),
    ] {
        let mut bad = bytes.clone();
        bad[i] = n;
        assert_eq!(exif(&bad), Err(Code::Metadata), "field {i}");
    }
    let mut duplicate = bytes.clone();
    duplicate[22..24].copy_from_slice(&[1, 0x12]);
    assert_eq!(exif(&duplicate), Err(Code::Metadata));
    for tag in [0x0112u16, 0x0201, 0x0202, 0x014a, 0x0111, 0x0117] {
        let mut bad = bytes.clone();
        bad[40..42].copy_from_slice(&tag.to_be_bytes());
        assert_eq!(exif(&bad), Err(Code::Metadata));
    }
}

#[test]
fn i08_profile_table_offsets_and_length_are_checked_before_reuse() {
    // One in-bounds entry, eight payload bytes. This tests the structural
    // envelope only. It does not qualify color accuracy on a display.
    let mut record = [0u8; 152];
    record[0..4].copy_from_slice(&152u32.to_be_bytes());
    record[16..20].copy_from_slice(b"RGB ");
    record[36..40].copy_from_slice(b"acsp");
    record[131] = 1;
    record[132..136].copy_from_slice(b"desc");
    record[139] = 144;
    record[143] = 8;
    assert_eq!(profile(&record), Ok(()));
    for (i, n) in [
        (3, 151),
        (17, 0),
        (36, 0),
        (131, 2),
        (139, 143),
        (139, 153),
        (143, 9),
        (140, 255),
    ] {
        let mut changed = record;
        changed[i] = n;
        assert_eq!(profile(&changed), Err(Code::Metadata));
    }
    assert_eq!(profile(&record[..131]), Err(Code::Metadata));
}
