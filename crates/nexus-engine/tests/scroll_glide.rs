use nexus_engine::Scroll;

fn page() -> Scroll {
    let mut s = Scroll::new();
    s.set_extent(2000.0, 500.0);
    s
}

#[test]
fn a_wheel_step_does_not_jump() {
    let mut s = page();
    assert!(s.glide_by(100.0));
    assert_eq!(s.y(), 0.0);
    assert!(s.gliding());
    assert!(s.tick(1.0 / 60.0));
    assert!(s.y() > 0.0 && s.y() < 100.0);
}

#[test]
fn a_glide_ends_exactly_on_its_target() {
    let mut s = page();
    s.glide_by(100.0);
    s.glide_by(100.0);
    for _ in 0..120 {
        s.tick(1.0 / 60.0);
    }
    assert_eq!(s.y(), 200.0);
    assert!(!s.gliding());
    assert!(!s.tick(0.016));
}

#[test]
fn the_target_stays_in_range() {
    let mut s = page();
    assert!(!s.glide_by(-50.0));
    s.glide_by(1e6);
    for _ in 0..300 {
        s.tick(0.016);
    }
    assert_eq!(s.y(), 1500.0);
}

#[test]
fn a_jump_cancels_the_glide() {
    let mut s = page();
    s.glide_by(300.0);
    s.to(40.0);
    assert!(!s.gliding());
    assert_eq!(s.y(), 40.0);
}

#[test]
fn a_long_frame_does_not_overshoot() {
    let mut s = page();
    s.glide_by(100.0);
    s.tick(10.0);
    assert_eq!(s.y(), 100.0);
}

/// Edge, a page of 707 px, every 6 ms: 6 17 32 52 77 107 142 182 225 272 320 369 418 465 510 551 587 619 647 669 686 697
/// 705 707: it starts slowly, is fastest half way and ends slowly.
#[test]
fn a_glide_starts_and_ends_slowly() {
    let mut s = page();
    s.glide_by(100.0);
    let mut at = vec![0.0];
    while s.gliding() {
        s.tick(1.0 / 165.0);
        at.push(s.y());
    }
    let steps: Vec<f32> = at.windows(2).map(|w| w[1] - w[0]).collect();
    let fastest = steps.iter().copied().fold(0.0, f32::max);
    let when = steps.iter().position(|&v| v == fastest).unwrap() as f32 / steps.len() as f32;
    assert!(steps[0] < fastest / 5.0 && steps[steps.len() - 1] < fastest / 5.0, "{steps:?}");
    assert!((0.35..0.65).contains(&when), "{steps:?}");
    assert!((25..=36).contains(&steps.len()), "about a fifth of a second: {}", steps.len());
}

/// The next notch of the wheel while the page still moves: no picture jumps, none stands still, and it never goes back.
#[test]
fn another_notch_keeps_the_speed() {
    let mut s = page();
    let (mut last, mut before) = (0.0, 0.0);
    for i in 0..80 {
        if i % 12 == 0 && i < 60 {
            s.glide_by(100.0);
        }
        s.tick(1.0 / 165.0);
        let step = s.y() - last;
        assert!(step >= 0.0 && s.y() <= 500.0, "step {i}: {step} at {}", s.y());
        assert!((step - before as f32).abs() < 1.6, "step {i}: {before} then {step}");
        (last, before) = (s.y(), step);
    }
    assert_eq!(s.y(), 500.0);
}

/// The other way while it still moves: it slows down, turns, and ends where it should.
#[test]
fn turning_round_does_not_run_past_the_end() {
    let mut s = page();
    s.to(300.0);
    s.glide_by(200.0);
    for _ in 0..12 {
        s.tick(1.0 / 165.0);
    }
    let turned_at = s.y();
    s.glide_by(-200.0);
    let mut most = turned_at;
    for _ in 0..80 {
        s.tick(1.0 / 165.0);
        most = most.max(s.y());
        assert!(s.y() >= 300.0);
    }
    assert!(most < 500.0);
    assert_eq!(s.y(), 300.0);
}

/// The page got shorter while it moves.
#[test]
fn a_page_that_shrinks_moves_the_end() {
    let mut s = page();
    s.glide_by(1000.0);
    s.tick(0.03);
    s.set_extent(900.0, 500.0);
    for _ in 0..80 {
        s.tick(1.0 / 165.0);
        assert!(s.y() <= 400.0);
    }
    assert_eq!(s.y(), 400.0);
    assert!(!s.gliding());
}
