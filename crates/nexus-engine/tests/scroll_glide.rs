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
