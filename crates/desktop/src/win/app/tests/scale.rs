use super::*;
#[test]
#[ignore = "Scaled native controls on a disposable interactive desktop"]
fn ux13_ux14_scaled_layout_and_tab_order() {
    let _ole = dialogs::Apartment::new().unwrap();
    let handles = Windows::open().unwrap();
    let mut app = App::new(&handles, true).unwrap();
    app.draft.accept(
        vec![
            pdf(
                1,
                "Cover of the annual report at the bookshop in town.pdf",
                1,
            ),
            pdf(2, "تقرير.pdf", 6),
            pdf(3, "付録.pdf", 2),
        ],
        false,
    );
    app.show(Some(Id::Sources));
    pump(&mut app);
    click(&mut app, Id::Merge);
    app.select(Id::Sources, 1);
    for dpi in [96, 120, 144, 168, 192, 96] {
        app.paper.restyle(dpi, true).unwrap();
        app.refresh(Some(Id::Sources), true);
        pump(&mut app);
        assert_eq!(app.draft.active().selected, 1);
        assert_eq!(unsafe { GetFocus() }, control(&app, Id::Sources));
        capture(&app, &format!("11-scale-{dpi}"));
        app.paper.verify_controls();
        pump(&mut app);
        app.click(Id::Diagnostics);
        pump(&mut app);
        app.paper.verify_controls();
        pump(&mut app);
        click(&mut app, Id::Close);
        assert!(app.show_paper);
        assert_eq!(app.draft.active().selected, 1);
    }
    click(&mut app, Id::Discard);
    click(&mut app, Id::Main);
    app.click(Id::Quit);
    assert!(app.exit);
}
