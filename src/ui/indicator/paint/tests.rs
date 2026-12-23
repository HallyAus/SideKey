use super::*;

#[test]
fn all_nine_positions_use_the_work_area_and_leave_room_for_motion() {
    let work = RECT {
        left: -1250,
        top: -400,
        right: -50,
        bottom: 300,
    };
    let rows = Content::Locks(&[(0, true), (1, false), (2, true)]);
    for position in 0..9 {
        let style = Appearance {
            position,
            size: 150,
            opacity: 75,
            ..Default::default()
        };
        let surface = unsafe { Surface::new(96, work, &rows, style).unwrap() };
        let p = surface.point;
        assert_eq!(surface.alpha, 191);
        assert_eq!(surface.card.size.cx, 354);
        assert_eq!(surface.card.size.cy, 249);
        assert_eq!(p.x, [-1214, -827, -440][position as usize % 3]);
        assert_eq!(p.y, [-364, -175, 15][position as usize / 3]);
        assert!(p.y + surface.offset >= work.top);
        assert!(p.y + surface.offset + surface.card.size.cy <= work.bottom);
    }
}

#[test]
fn a_zoomed_card_shrinks_to_keep_three_locks_on_a_small_screen() {
    let work = RECT {
        left: 0,
        top: 0,
        right: 300,
        bottom: 180,
    };
    let rows = Content::Locks(&[(0, false), (1, true), (2, false)]);
    let style = Appearance {
        size: 150,
        ..Default::default()
    };
    let surface = unsafe { Surface::new(192, work, &rows, style).unwrap() };
    assert!(surface.point.x + surface.card.size.cx <= work.right);
    assert!(surface.point.y + surface.card.size.cy + surface.offset <= work.bottom);
    assert!(surface.card.dpi >= 96);
}

#[test]
fn keeps_popup_inside_a_secondary_display_and_clear_of_the_taskbar() {
    let monitor = RECT {
        left: -1920,
        right: 0,
        top: -120,
        bottom: 912,
    };
    let pt = location(monitor, SIZE { cx: 354, cy: 111 }, 54, 7).unwrap();
    assert_eq!((pt.x, pt.y), (-1137, 747));
    let cramped = RECT {
        left: 0,
        right: 258,
        top: 0,
        bottom: 80,
    };
    assert_eq!(
        location(cramped, SIZE { cx: 236, cy: 74 }, 36, 7)
            .unwrap()
            .y,
        0
    );
    assert!(location(cramped, SIZE { cx: 236, cy: 90 }, 36, 7).is_none());
}

#[test]
fn cards_have_transparent_edges_and_an_opaque_text_surface_at_desktop_scales() {
    unsafe {
        for dpi in [96, 120, 144, 192] {
            let card = Card::render(&Content::Locks(&[(0, true)]), dpi, 1920).unwrap();
            let width = card.size.cx as usize;
            assert_eq!(card.size.cx, card.px(236));
            assert_eq!(*card.pixels, 0);
            let sample = |x, y| {
                *card
                    .pixels
                    .add(card.px(y) as usize * width + card.px(x) as usize)
            };
            assert_eq!(sample(120, 37) >> 24, 255);
            assert_eq!(sample(174, 37), 0xff000000 | MINT);
            assert_eq!(sample(27, 29), 0xff173c39);
            let message = Card::render(
                &Content::Status(&"Profile   •   Long profile name".repeat(5)),
                dpi,
                card.size.cx,
            )
            .unwrap();
            assert_eq!(message.size.cx, card.size.cx);
        }
    }
}

// Composite actual layered-window pixels over a neutral test background.
// No visible window, keyboard input or notification is needed.
#[test]
fn render_indicator_examples() {
    const WIDTH: usize = 840;
    const HEIGHT: usize = 586;
    let mut image = vec![0xffe8edf3u32; WIDTH * HEIGHT];
    let mut render = |content: Content<'_>, x: usize, y: usize| unsafe {
        let card = Card::render(&content, 144, WIDTH as i32).unwrap();
        let w = card.size.cx as usize;
        let h = card.size.cy as usize;
        for (i, src) in std::slice::from_raw_parts(card.pixels, w * h)
            .iter()
            .enumerate()
        {
            let index = (y + i / w) * WIDTH + (x + i % w);
            let remaining = 255 - (src >> 24);
            let background = mix(0, image[index], remaining as f32 / 255.);
            image[index] = 0xff000000 | ((src & 0xffffff) + background);
        }
    };
    render(Content::Locks(&[(0, true)]), 46, 35);
    render(Content::Locks(&[(0, false)]), 440, 35);
    render(Content::Locks(&[(1, true)]), 46, 178);
    render(Content::Locks(&[(2, false)]), 46, 320);
    render(
        Content::Locks(&[(0, true), (1, false), (2, true)]),
        440,
        178,
    );
    render(Content::Status("Profile   •   SideKey"), 46, 458);
    render(Content::Status("Mouse   •   1200 DPI"), 440, 458);
    let mut out = b"BM".to_vec();
    let len = (WIDTH * HEIGHT * 4) as u32;
    for v in [
        len + 54,
        0,
        54,
        40,
        WIDTH as u32,
        (-(HEIGHT as i32)) as u32,
        0x00200001,
        0,
        len,
        0,
        0,
        0,
        0,
    ] {
        out.extend(v.to_le_bytes())
    }
    for pixel in image {
        out.extend(pixel.to_le_bytes())
    }
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/verification");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("indicator-preview.bmp"), out).unwrap();
}
