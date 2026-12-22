use super::*;
use crate::capture::Bounds;

fn create(w: i32, h: i32) -> Editor {
    let mut f = Frame::allocate(Bounds {
        x: -10,
        y: 0,
        width: w,
        height: h,
    })
    .unwrap();
    for (i, p) in f.pixels_mut().as_chunks_mut::<4>().0.iter_mut().enumerate() {
        p.copy_from_slice(&[(i % w as usize) as u8, (i / w as usize) as u8, 0, 0]);
    }
    Editor::new(f).unwrap()
}
const CLIP: Area = Area {
    l: 12,
    t: 8,
    r: 210,
    b: 137,
};

fn apply(e: &mut Editor, t: Tool) {
    e.style.tool = t;
    e.begin(CLIP, 25, 31).unwrap();
    if t == Tool::Text {
        for c in "España 🔍".encode_utf16() {
            e.character(c);
        }
        e.character(8);
        assert_eq!(
            String::from_utf16_lossy(&e.draft.as_ref().unwrap().text),
            "España "
        );
    } else {
        e.extend(54, 123);
        e.extend(199, 102);
    }
    e.finish().unwrap();
}

#[test]
fn annotations_restore_exact_pixels() {
    let mut editor = create(217, 149);
    let mut frames = vec![editor.frame.pixels().to_vec()];
    for t in [
        Tool::Pen,
        Tool::Box,
        Tool::Arrow,
        Tool::Text,
        Tool::Highlight,
        Tool::Mosaic,
    ] {
        apply(&mut editor, t);
        let current = editor.frame.pixels();
        assert!(
            current != frames.last().unwrap(),
            "{t:?} no cambió la imagen"
        );
        frames.push(current.to_vec());
    }
    for expected in frames.iter().rev().skip(1) {
        editor.undo().unwrap();
        assert!(editor.frame.pixels() == expected);
    }
    assert!(!editor.can_undo());
    for expected in frames.iter().skip(1) {
        editor.redo().unwrap();
        assert!(editor.frame.pixels() == expected);
    }
    editor.undo().unwrap();
    apply(&mut editor, Tool::Pen);
    assert!(!editor.can_redo());
}

#[test]
fn effects_clipped_and_averaged() {
    let mut e = create(217, 149);
    let orig = e.frame.pixels().to_vec();
    e.style.tool = Tool::Mosaic;
    e.begin(CLIP, 209, 136);
    e.extend(-1, -30);
    e.finish().unwrap();
    for (i, p) in e.frame.pixels().as_chunks::<4>().0.iter().enumerate() {
        let (x, y) = ((i % 217) as i32, (i / 217) as i32);
        if !CLIP.contains(x, y) {
            assert_eq!(p, &orig[i * 4..i * 4 + 4])
        } else if x < 26 && y < 22 {
            assert_eq!(p, &[18, 14, 0, 0])
        }
    }
    let after = e.frame.pixels().to_vec();
    e.style.tool = Tool::Highlight;
    e.begin(CLIP, 12, 8);
    e.extend(18, 14);
    e.finish().unwrap();
    let i = (8 * 217 + 12) * 4;
    assert_eq!(&e.frame.pixels()[i..i + 4], &[38, 35, 95, 0]);
    e.undo().unwrap();
    assert!(e.frame.pixels() == after);
}
#[test]
fn cancel_and_reuse_original() {
    let mut e = create(217, 149);
    e.style.tool = Tool::Pen;
    let orig = e.frame.pixels().to_vec();
    e.begin(CLIP, 12, 8);
    e.extend(200, 120);
    e.cancel();
    assert!(e.frame.pixels() == orig);
    for _ in 0..10 {
        e.begin(CLIP, 12, 8);
        e.finish().unwrap();
    }
    assert_eq!(e.original.tiles.len(), 1);
    for _ in 0..10 {
        e.undo().unwrap();
    }
    assert!(e.original.tiles.is_empty());
    assert!(e.frame.pixels() == orig);
}

#[test]
#[ignore = "Medición en release, ejecutar de forma aislada"]
fn benchmark_editor() {
    use std::time::Instant;
    use windows_sys::Win32::System::Threading::*;
    let count = || unsafe { GetGuiResources(GetCurrentProcess(), GR_GDIOBJECTS) };
    let before = count();
    let mut e = create(1920, 1080);
    let mut samples = Vec::new();
    for i in 0..120 {
        let start = Instant::now();
        apply(
            &mut e,
            [
                Tool::Pen,
                Tool::Box,
                Tool::Arrow,
                Tool::Text,
                Tool::Highlight,
                Tool::Mosaic,
            ][i % 6],
        );
        samples.push(start.elapsed());
    }
    let bytes: usize = e.original.tiles.values().map(Vec::len).sum();
    let start = Instant::now();
    e.undo().unwrap();
    let undo = start.elapsed();
    samples.sort_unstable();
    println!(
        "120 acciones superpuestas en 1080p. Bloques originales {bytes} bytes. p50 {:?}, p95 {:?}, último deshacer {:?}",
        samples[59], samples[113], undo
    );
    drop(e);
    println!("GDI {before} -> {}", count());
    assert_eq!(before, count());
}

#[test]
fn sparse_4k_shapes() {
    let mut e = create(3840, 2160);
    let original = e.frame.pixels().to_vec();
    let full = Area {
        l: 0,
        t: 0,
        r: 3840,
        b: 2160,
    };
    for tool in [Tool::Box, Tool::Arrow, Tool::Pen] {
        e.style.tool = tool;
        e.style.weight = 8;
        e.begin(full, 3823, 2142);
        e.extend(12, 9);
        e.finish().unwrap();
        let saved: usize = e.original.tiles.values().map(Vec::len).sum();
        assert!(saved < original.len() / 3);
        println!("{tool:?}: {saved} bytes originales");
        e.undo().unwrap();
        assert!(e.frame.pixels() == original);
    }
}
