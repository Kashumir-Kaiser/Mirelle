#![no_main]
use libfuzzer_sys::fuzz_target;
use mirelle_core::{Format, state::Ticket};
use mirelle_wire::{CONTROL_MAX, Command, Reply, Stamp, Task, decode, encode};

fn check(data: &[u8]) {
    if let Ok(command) = decode::<Command>(data) {
        assert!(data.len() <= CONTROL_MAX + 4);
        if command.verify().is_ok() {
            if let Task::Preview { source, crop } | Task::ValidateFit { source, crop, .. } =
                &command.task
            {
                if let Task::ValidateFit { recipe, .. } = &command.task {
                    assert!(matches!(
                        recipe,
                        mirelle_core::Recipe::Jpeg {
                            slot: 0,
                            quality: 1..=100
                        }
                    ));
                    assert!(crop.fit_detail(*source).unwrap().is_some());
                }
                let visible = crop.length(*source).unwrap();
                let total = crop.response_bytes(*source).unwrap();
                assert!((visible..=8 << 20).contains(&total));
                if let Some(detail) = crop.fit_detail(*source).unwrap() {
                    assert_eq!(detail.out_width, detail.width);
                    assert_eq!(detail.out_height, detail.height);
                    assert!(detail.width <= 704 && detail.height <= 704);
                    assert_eq!(total, visible + detail.length(*source).unwrap());
                    assert_eq!(detail.fit_detail(*source), Ok(None));
                } else {
                    assert_eq!(total, visible);
                }
            }
            let mut canonical = vec![];
            encode(&mut canonical, &command).unwrap();
            assert_eq!(decode::<Command>(&canonical[..]), Ok(command));
        }
    }
    if let Ok(reply) = decode::<Reply>(data) {
        assert!(data.len() <= CONTROL_MAX + 4);
        let mut canonical = vec![];
        encode(&mut canonical, &reply).unwrap();
        assert_eq!(decode::<Reply>(&canonical[..]), Ok(reply.clone()));
        let fixed = Command {
            stamp: Stamp::new(
                Ticket {
                    job: 1,
                    revision: 2,
                },
                1,
            ),
            task: Task::Inspect(Format::Pdf),
        };
        if fixed.accept(reply.clone()).is_ok() {
            assert_eq!(fixed.stamp, reply.stamp);
        }
    }
}
fuzz_target!(|bytes: &[u8]| {
    check(bytes);
    // Keep payload mutations interesting even when they change the length.
    let mut framed = Vec::from((bytes.len() as u32).to_le_bytes());
    framed.extend_from_slice(bytes);
    check(&framed);
});
