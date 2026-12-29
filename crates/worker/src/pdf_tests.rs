use super::*;
use mirelle_core::pages::Span;
use serde_json::json;
#[test]
fn u13_arguments_are_generated_from_numbers_only() {
    let r = Recipe::Assemble(vec![
        Span {
            slot: 1,
            first: 1,
            last: 6,
        },
        Span {
            slot: 0,
            first: 8,
            last: 8,
        },
    ]);
    let args = arguments(&r).unwrap();
    assert_eq!(
        args,
        [
            "--empty",
            "--pages",
            &alias(1),
            "1-6",
            &alias(0),
            "8",
            "--",
            candidate(Format::Pdf, true).to_str().unwrap()
        ]
    );
    let args = arguments(&Recipe::Compress {
        slot: 99,
        lossy: false,
    })
    .unwrap();
    assert!(
        !args
            .iter()
            .any(|s| s.starts_with('@') || s.contains("jpeg"))
    );
}
#[test]
fn u16_exit_codes() {
    assert!(ok(0).is_ok());
    for status in [-1, 1, 2, 3, 4, 127] {
        assert!(ok(status).is_err());
    }
    assert_eq!(ok(3), Err(Code::PdfWarning));
    assert!(encryption(2).is_ok());
    assert_eq!(encryption(0), Err(Code::Protected));
    assert!(encryption(3).is_err());
}
#[test]
fn policy_checks_nested_dictionaries_and_cycles() {
    let mut tagged = false;
    for bad in [
        json!({"/Annots":["9 0 R"]}),
        json!({"nested":[{"/S":"/JavaScript"}]}),
        json!({"/FT":"/Sig"}),
        json!({"/ByteRange":[]}),
    ] {
        assert!(policy(&bad, &mut tagged).is_err());
    }
    assert!(
        policy(
            &json!({"/Title":"u:signature","/StructTreeRoot":"2 0 R"}),
            &mut tagged
        )
        .is_ok()
    );
    assert!(tagged);
    for (key, value, code) in [
        ("/FT", "/Sig", Code::Protected),
        ("/Type", "/DocTimeStamp", Code::Protected),
        ("/S", "/Launch", Code::Complex),
    ] {
        let data = json!({"obj:1 0 R":{"value":"2 0 R"},"obj:2 0 R":{"value":value},"dictionary":{(key):"1 0 R"}});
        assert_eq!(policy(&data, &mut false), Err(code));
    }
    let mut marked = false;
    policy(
        &json!({"/Marked":"1 0 R","obj:1 0 R":{"value":true}}),
        &mut marked,
    )
    .unwrap();
    assert!(marked);
    let obj = json!({"obj:1 0 R":{"value":"1 0 R"}});
    assert!(resolve(&obj, &json!("1 0 R")).is_err());
}
