use super::*;

#[test]
fn u15_matching_complete_messages_only() {
    let ticket = Ticket {
        job: 2,
        revision: 3,
    };
    let stamp = Stamp::new(ticket, 1);
    let command = Command {
        stamp,
        task: Task::Inspect(Format::Pdf),
    };
    let expected = Outcome::Inspected(Document::Pdf {
        pages: 9,
        tagged: false,
    });
    let reply = Reply {
        stamp,
        outcome: expected,
    };
    let mut bytes = vec![];
    encode(&mut bytes, &reply).unwrap();
    assert_eq!(
        command.accept(decode(bytes.as_slice()).unwrap()),
        Ok(expected)
    );
    for i in 0..bytes.len() {
        assert_eq!(decode::<Reply>(&bytes[..i]), Err(Code::Protocol));
    }
    let mut doubled = bytes.clone();
    doubled.extend_from_slice(&bytes);
    assert_eq!(decode::<Reply>(&doubled[..]), Err(Code::Protocol));
    assert_eq!(decode::<Reply>(&[255; 4][..]), Err(Code::Protocol));
    for stamp in [
        Stamp {
            version: VERSION + 1,
            ..stamp
        },
        Stamp {
            version: 1,
            ..stamp
        },
        Stamp { job: 1, ..stamp },
        Stamp {
            revision: 1,
            ..stamp
        },
        Stamp { seq: 2, ..stamp },
    ] {
        assert_eq!(
            command.accept(Reply {
                stamp,
                outcome: expected
            }),
            Err(Code::Protocol)
        );
    }
    for outcome in [
        Outcome::Created,
        Outcome::Failed(Code::NameTaken),
        Outcome::Verified,
        Outcome::Preview,
    ] {
        assert_eq!(
            command.accept(Reply { stamp, outcome }),
            Err(Code::Protocol)
        );
    }
}

#[test]
fn crop_bounds() {
    let doc = Document::Jpeg {
        width: 4000,
        height: 2000,
        orientation: 6,
    };
    for max_edge in [0, mirelle_core::CROP + 1, u32::MAX] {
        assert_eq!(Crop::fit(doc, max_edge), Err(Code::Limit));
    }
    let crop = Crop::fit(doc, 800).unwrap();
    assert_eq!(crop.length(doc), Ok(400 * 800 * 8));
    for bad in [
        Crop { x: 1, ..crop },
        Crop {
            width: u32::MAX,
            ..crop
        },
        Crop {
            out_width: 0,
            ..crop
        },
        Crop {
            out_height: 1025,
            ..crop
        },
    ] {
        assert_eq!(bad.length(doc), Err(Code::Protocol));
    }
}

#[test]
fn u15_reject_invalid_envelopes_and_write_nothing_on_oversize() {
    let stamp = Stamp::new(
        Ticket {
            job: 7,
            revision: 0,
        },
        3,
    );
    for bad in [
        Stamp {
            version: VERSION + 1,
            ..stamp
        },
        Stamp { job: 0, ..stamp },
        Stamp { seq: 0, ..stamp },
    ] {
        let request = Command {
            stamp: bad,
            task: Task::Inspect(Format::Pdf),
        };
        assert_eq!(request.verify(), Err(Code::Protocol));
    }
    let mut payload = "z".repeat(CONTROL_MAX - 2);
    let mut output = vec![];
    encode(&mut output, &payload).unwrap();
    assert_eq!(output.len(), 4 + CONTROL_MAX);
    assert_eq!(decode::<String>(&output[..]).unwrap(), payload);
    payload.push('z');
    output.clear();
    assert_eq!(encode(&mut output, &payload), Err(Code::Limit));
    assert!(output.is_empty());
}

#[test]
fn u15_failed_control_io_never_decodes_as_a_complete_reply() {
    struct FailedRead;
    impl Read for FailedRead {
        fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
            Err(std::io::Error::other("synthetic read failure"))
        }
    }
    let mut output = Vec::new();
    let unsupported = std::collections::BTreeMap::from([((1, 2), 3)]);
    assert_eq!(encode(&mut output, &unsupported), Err(Code::Protocol));
    assert!(output.is_empty());
    let value = Reply {
        stamp: Stamp::new(
            Ticket {
                job: 1,
                revision: 1,
            },
            1,
        ),
        outcome: Outcome::Preview,
    };
    encode(&mut output, &value).unwrap();
    for n in [0, 3, 4, output.len() - 1] {
        let mut partial = vec![0; n];
        assert_eq!(encode(partial.as_mut_slice(), &value), Err(Code::Access));
        assert_eq!(decode::<Reply>(&partial[..]), Err(Code::Protocol));
        assert_eq!(
            decode::<Reply>(partial.as_slice().chain(FailedRead)),
            Err(Code::Protocol)
        );
    }
    assert_eq!(
        decode::<Reply>(output.as_slice().chain(FailedRead)),
        Err(Code::Protocol)
    );
    assert_eq!(decode::<Reply>(&output[..]), Ok(value));
}

#[test]
fn u15_reply_must_match_a_valid_request_and_valid_dimensions() {
    let stamp = Stamp::new(
        Ticket {
            job: 7,
            revision: 3,
        },
        1,
    );
    let pdf = Document::Pdf {
        pages: 1,
        tagged: false,
    };
    let bad = Document::Png {
        width: 1,
        height: 0,
    };
    let image = Document::Png {
        width: 2,
        height: 3,
    };
    let crop = Crop::fit(image, 2).unwrap();
    assert_eq!(Crop::fit(pdf, 2), Err(Code::Choice));
    assert_eq!(Crop::fit(bad, 2), Err(Code::ImageLimit));
    assert_eq!(crop.length(pdf), Err(Code::Protocol));
    assert_eq!(crop.length(bad), Err(Code::ImageLimit));
    let reply = |outcome| Reply { stamp, outcome };
    let preview = |source| Command {
        stamp,
        task: Task::Preview { source, crop },
    };
    assert_eq!(
        preview(bad).accept(reply(Outcome::Preview)),
        Err(Code::ImageLimit)
    );
    assert_eq!(
        preview(image).accept(reply(Outcome::Preview)),
        Ok(Outcome::Preview)
    );
    let inspect = Command {
        stamp,
        task: Task::Inspect(Format::Png),
    };
    assert_eq!(
        inspect.accept(reply(Outcome::Inspected(bad))),
        Err(Code::ImageLimit)
    );
    assert_eq!(
        inspect.accept(reply(Outcome::Inspected(pdf))),
        Err(Code::Protocol)
    );
    assert_eq!(
        inspect.accept(reply(Outcome::Failed(Code::Codec))),
        Err(Code::Codec)
    );
    let verify = Command {
        stamp,
        task: Task::Validate {
            recipe: Recipe::Assemble(vec![]),
            sources: vec![pdf],
        },
    };
    assert!(verify.accept(reply(Outcome::Verified)).is_err());
}

#[test]
fn longest_plan_fits() {
    let spans = mirelle_core::pages::extract(&vec!["9"; 1000].join(","), 10_000)
        .unwrap()
        .spans;
    let task = Task::Create {
        recipe: Recipe::Assemble(spans),
        sources: vec![Document::Pdf {
            pages: 10_000,
            tagged: false,
        }],
    };
    let request = Command {
        stamp: Stamp::new(
            Ticket {
                job: 1,
                revision: 0,
            },
            1,
        ),
        task,
    };
    request.verify().unwrap();
    let mut bytes = Vec::new();
    encode(&mut bytes, &request).unwrap();
    assert_eq!(decode::<Command>(&bytes[..]), Ok(request));
}

#[test]
fn u15_preview_layout_checks_both_detail_sides_and_refuses_the_older_contract() {
    let stamp = Stamp::new(
        Ticket {
            job: 2,
            revision: 3,
        },
        1,
    );
    let old = Stamp {
        version: 1,
        ..stamp
    };
    for orientation in 1..=8 {
        let source = Document::Jpeg {
            width: 4000,
            height: 3000,
            orientation,
        };
        let (w, h) = source.dimensions().unwrap();
        let crop = Crop::fit(source, 256).unwrap();
        let task = Task::Preview { source, crop };
        assert_eq!(
            Command {
                stamp: old,
                task: task.clone()
            }
            .verify(),
            Err(Code::Protocol)
        );
        let command = Command { stamp, task };
        assert_eq!(command.verify(), Ok(()));
        assert_eq!(
            command.accept(Reply {
                stamp: old,
                outcome: Outcome::Preview
            }),
            Err(Code::Protocol)
        );
        let center = crop.fit_detail(source).unwrap().unwrap();
        assert_eq!((center.width, center.height), (704, 704));
        assert_eq!((center.x, center.y), ((w - 704) / 2, (h - 704) / 2));
        assert_eq!(crop.response_bytes(source), Ok((192 * 256 + 704 * 704) * 8));
        assert_eq!(center.fit_detail(source), Ok(None));
        assert_eq!(center.response_bytes(source), center.length(source));
        let offset = Crop {
            x: 2,
            width: w - 2,
            ..crop
        };
        assert_eq!(offset.fit_detail(source), Ok(None));
        assert_eq!(
            Crop { x: 1, ..crop }.response_bytes(source),
            Err(Code::Protocol)
        );
    }
}

#[test]
fn b13_details_stay_inside_thin_images_and_respect_the_size_boundaries() {
    for (w, h, eligible) in [
        (1000, 999, false),
        (1000, 1000, true),
        (65, 16384, true),
        (16384, 65, true),
    ] {
        let doc = Document::Jpeg {
            width: w,
            height: h,
            orientation: 1,
        };
        for edge in [1, 77, 128, 136, 229, 235, 256, 512, 513, 1024] {
            let view = Crop::fit(doc, edge).unwrap();
            let area = view.fit_detail(doc).unwrap();
            assert_eq!(area.is_some(), eligible && edge <= 512);
            let total = view.response_bytes(doc).unwrap();
            assert!(total <= 8 << 20);
            if let Some(region) = area {
                assert_eq!(region.width, (edge * 3).clamp(384, 704).min(w));
                assert_eq!(region.height, (edge * 3).clamp(384, 704).min(h));
                assert_eq!(
                    total,
                    view.length(doc).unwrap() + region.length(doc).unwrap()
                );
            } else {
                assert_eq!(total, view.length(doc).unwrap());
            }
        }
    }
    let png = Document::Png {
        width: 4000,
        height: 3000,
    };
    let crop = Crop::fit(png, 256).unwrap();
    assert_eq!(crop.fit_detail(png), Ok(None));
    assert_eq!(crop.response_bytes(png), crop.length(png));
}

#[test]
fn u15_validate_fit_requires_one_complete_jpeg_and_a_verified_reply() {
    let stamp = Stamp::new(
        Ticket {
            job: 6,
            revision: 3,
        },
        2,
    );
    let doc = Document::Jpeg {
        width: 4000,
        height: 3000,
        orientation: 6,
    };
    let view = Crop::fit(doc, 256).unwrap();
    let jpeg = Recipe::Jpeg {
        slot: 0,
        quality: 85,
    };
    let command = |recipe, source, crop| Command {
        stamp,
        task: Task::ValidateFit {
            recipe,
            source,
            crop,
        },
    };
    let valid = command(jpeg.clone(), doc, view);
    let success = Reply {
        stamp,
        outcome: Outcome::Verified,
    };
    assert_eq!(valid.accept(success.clone()), Ok(Outcome::Verified));
    assert_eq!(view.response_bytes(doc), Ok((192 * 256 + 704 * 704) * 8));
    let mut encoded = Vec::new();
    encode(&mut encoded, &valid).unwrap();
    assert_eq!(decode::<Command>(&encoded[..]), Ok(valid.clone()));
    for outcome in [Outcome::Preview, Outcome::Created, Outcome::Inspected(doc)] {
        assert_eq!(valid.accept(Reply { stamp, outcome }), Err(Code::Protocol));
    }
    assert_eq!(
        valid.accept(Reply {
            stamp: Stamp { seq: 1, ..stamp },
            ..success.clone()
        }),
        Err(Code::Protocol)
    );
    for recipe in [
        Recipe::Jpeg {
            slot: 1,
            quality: 85,
        },
        Recipe::Jpeg {
            slot: 0,
            quality: 0,
        },
        Recipe::Jpeg {
            slot: 0,
            quality: 101,
        },
        Recipe::Optimize { slot: 0 },
        Recipe::Compress {
            slot: 0,
            lossy: false,
        },
    ] {
        assert!(command(recipe, doc, view).accept(success.clone()).is_err());
    }
    for crop in [
        Crop {
            x: 1,
            width: view.width - 1,
            ..view
        },
        Crop {
            height: view.height - 1,
            ..view
        },
        view.fit_detail(doc).unwrap().unwrap(),
        Crop::fit(doc, 513).unwrap(),
        Crop {
            out_height: 0,
            ..view
        },
        Crop {
            width: u32::MAX,
            ..view
        },
    ] {
        assert!(
            command(jpeg.clone(), doc, crop)
                .accept(success.clone())
                .is_err()
        );
    }
    for bad in [
        Document::Jpeg {
            width: 999,
            height: 1000,
            orientation: 6,
        },
        Document::Png {
            width: 3000,
            height: 4000,
        },
    ] {
        let crop = Crop::fit(bad, 256).unwrap();
        assert!(command(jpeg.clone(), bad, crop).verify().is_err());
    }
}

#[test]
fn b13_private_rows_are_full_fit_only_and_bounded() {
    let source = Document::Jpeg {
        width: 4000,
        height: 3000,
        orientation: 6,
    };
    let crop = Crop::fit(source, 256).unwrap();
    assert_eq!(
        crop.indexed_bytes(source).unwrap(),
        72_000_000 + crop.response_bytes(source).unwrap() as u64
    );
    let stamp = Stamp::new(
        Ticket {
            job: 1,
            revision: 2,
        },
        1,
    );
    let command = Command {
        stamp,
        task: Task::IndexedFit {
            validate: None,
            source,
            crop,
        },
    };
    command.verify().unwrap();
    assert!(
        command
            .accept(Reply {
                stamp,
                outcome: Outcome::Verified
            })
            .is_err()
    );
    assert!(Band::new(source, crop).is_err());
    let actual = Crop {
        x: 5,
        y: 0,
        width: 384,
        height: 384,
        out_width: 384,
        out_height: 384,
    };
    assert!(actual.indexed_bytes(source).is_err());
    let band = Band::new(source, actual).unwrap();
    assert_eq!(band.y, 2592);
    assert_eq!(band.rows, 408);
    for doc in [
        Document::Png {
            width: 4000,
            height: 3000,
        },
        Document::Jpeg {
            width: 4001,
            height: 4001,
            orientation: 1,
        },
        Document::Jpeg {
            width: 1024,
            height: 1024,
            orientation: 1,
        },
    ] {
        assert!(raster_bytes(doc).is_err());
    }
}
