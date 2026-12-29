use super::*;

#[test]
fn ux15_all_text_and_focus_pairs() {
    for p in [LIGHT, DARK] {
        for c in [p.text, p.muted, p.accent, p.alert] {
            assert!(ratio(p.paper, c) >= 4.5);
        }
        assert!(ratio(p.inactive, p.muted) >= 4.5);
        assert!(ratio(p.border, p.paper) >= 3.);
        for bg in [p.action, p.action_down] {
            assert!(ratio(bg, p.paper) >= 3.);
            assert!(ratio(bg, p.action_text) >= 4.5);
        }
        for (bg, fg) in [
            (0xffffff, 0xffffff),
            (0x3399ff, 0xffffff),
            (0x003366, 0xffffff),
            (0xffff88, 0x111111),
        ] {
            let (b, t) = p.selection(bg, fg);
            assert!(ratio(t, b) >= 4.5 && ratio(b, p.paper) >= 3.);
        }
    }
    assert_eq!(LIGHT.selection(0x003366, 0xffffff), (0x003366, 0xffffff));
    assert_eq!(DARK.selection(0xffff88, 0x111111), (0xffff88, 0x111111));
}
