use super::*;

/// Whether every side of a mesh's triangles is shared by another the other way round: it is closed.
fn closed(tris: &[Tri]) -> bool {
    let key = |p: P3| p.map(|v| (v * 100.0).round() as i64);
    let mut sides = std::collections::HashMap::new();
    for t in tris {
        for (a, b) in [(0, 1), (1, 2), (2, 0)] {
            *sides.entry((key(t[a]), key(t[b]))).or_insert(0i32) += 1;
            *sides.entry((key(t[b]), key(t[a]))).or_insert(0i32) -= 1;
        }
    }
    sides.values().all(|n| *n == 0)
}

/// The volume a closed mesh facing out holds.
fn volume(tris: &[Tri]) -> f64 {
    tris.iter().map(|[a, b, c]| dot(*a, cross(*b, *c))).sum::<f64>() / 6.0
}

#[test]
fn a_profile_swept_along_a_path_is_closed_mitred_and_of_its_volume() {
    for name in PROFILES {
        let ring = profile(name, 60.0, 90.0).expect("it is one");
        let area = geom::area(&ring);
        assert!(area > 0.0, "{name} runs counter-clockwise");
        let straight = sweep(&[[0.0; 3], [1000.0, 0.0, 0.0]], false, &ring);
        assert!(closed(&straight) && (volume(&straight) - area * 1000.0).abs() < 1.0, "{name}: {}", volume(&straight));
        let bent = sweep(&[[0.0; 3], [1000.0, 0.0, 0.0], [1000.0, 1000.0, 200.0]], false, &ring);
        assert!(closed(&bent) && volume(&bent) > 0.0, "{name}");
    }
    // Round a square 1000 a side, counter-clockwise: 20 out all round.
    let square = [[0.0, 0.0, 0.0], [1000.0, 0.0, 0.0], [1000.0, 1000.0, 0.0], [0.0, 1000.0, 0.0]];
    let round = sweep(&square, true, &profile("rectangle", 20.0, 100.0).unwrap());
    assert!(closed(&round));
    assert!((volume(&round) - (1040.0 * 1040.0 - 1e6) * 100.0).abs() < 1.0, "{}", volume(&round));
}

#[test]
fn tubes_and_blocks_are_closed_and_face_out() {
    let t = tube(&[[0.0; 3], [0.0, 0.0, 100.0], [100.0, 0.0, 200.0]], &[10.0; 3], 24);
    assert!(closed(&t) && volume(&t) > 0.0);
    let b = block([0.0; 3], [10.0, 20.0, 30.0]);
    assert!(closed(&b) && (volume(&b) - 6000.0).abs() < 1e-6);
}

#[test]
fn a_smooth_line_goes_through_its_points_and_sets_off_as_told() {
    let pts = [[0.0, 0.0, 0.0], [1000.0, 0.0, 0.0], [1000.0, 1000.0, 500.0]];
    let line = curve(&pts, [Some([0.0, 1.0, 0.0]), None], 50.0);
    for p in pts {
        assert!(line.iter().any(|q| len(sub(p, *q)) < 1e-6), "{p:?}");
    }
    let first = unit(sub(line[1], line[0])).unwrap();
    assert!(first[1] > 0.9, "{first:?}");
}

#[test]
fn letters_are_closed_solids_in_every_font() {
    for font in [crate::text::SANS, "BIMCraft"] {
        for flat in [false, true] {
            let l = letters("Ab8", 300.0, 50.0, font, false, flat);
            assert!(!l.is_empty() && volume(&l) > 0.0, "{font} {flat}: {}", volume(&l));
            let [lo, hi] = crate::view3d::bounds(l.iter().flatten().copied()).unwrap();
            let (deep, high) = if flat { (2, 1) } else { (1, 2) };
            assert!((hi[deep] - lo[deep] - 50.0).abs() < 0.01 && hi[high] - lo[high] > 150.0, "{lo:?} {hi:?}");
        }
    }
}
