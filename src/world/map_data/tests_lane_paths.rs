//! 車開的路徑：直線與圓弧接起來的幾何，沿路距離與橫向偏差

use std::f32::consts::{FRAC_PI_2, PI};

use bevy::prelude::*;

use super::lane_paths::LanePath;
use super::placement::Side;

fn close(a: Vec2, b: Vec2) -> bool {
    a.distance(b) < 1e-3
}

/// 右手邊：往北（-Z）開時是東（+X）
fn right_of(heading: Vec2) -> Vec2 {
    Vec2::new(-heading.y, heading.x)
}

/// 從 heading 開到路口、轉到 out 的路徑：兩條車道的中心線交在原點，進、出各留 10 m
fn quarter_turn(heading: Side, out: Side, radius: f32) -> LanePath {
    let (h, o) = (heading.outward(), out.outward());
    LanePath::turn(h * -10.0, h, o * 10.0, o, radius)
}

#[test]
fn straight_path_measures_along_and_to_the_right() {
    for side in Side::ALL {
        let h = side.outward();
        let from = Vec2::new(3.0, -7.0);
        let path = LanePath::line(from, from + h * 20.0);
        assert!((path.length() - 20.0).abs() < 1e-4);
        let at = path.at(5.0);
        assert!(close(at.pos, from + h * 5.0));
        assert!(close(at.heading, h));
        assert_eq!(at.curvature, 0.0);
        // 右手邊是正的、左手邊是負的
        let (s, lateral) = path.project(from + h * 8.0 + right_of(h) * 1.5);
        assert!(
            (s - 8.0).abs() < 1e-3 && (lateral - 1.5).abs() < 1e-3,
            "{side:?} {s} {lateral}"
        );
        let (_, lateral) = path.project(from + h * 8.0 - right_of(h) * 1.5);
        assert!((lateral + 1.5).abs() < 1e-3, "{side:?} {lateral}");
        // 還沒開到起點是負的、開過終點比全長大
        assert!((path.project(from - h * 2.0).0 + 2.0).abs() < 1e-3);
        assert!((path.project(from + h * 23.0).0 - 23.0).abs() < 1e-3);
    }
}

#[test]
fn quarter_turns_join_both_lanes_along_a_circle() {
    // 四個方向各右轉、左轉一次
    for heading in Side::ALL {
        let h = heading.outward();
        for (out_dir, sign) in [(right_of(h), 1.0), (-right_of(h), -1.0)] {
            let out = Side::ALL
                .into_iter()
                .find(|s| close(s.outward(), out_dir))
                .unwrap();
            let path = quarter_turn(heading, out, 6.0);
            // 直線 4 m、四分之一圓、直線 4 m
            let arc = 6.0 * FRAC_PI_2;
            assert!(
                (path.length() - (8.0 + arc)).abs() < 1e-3,
                "{}",
                path.length()
            );
            assert!(close(path.at(0.0).pos, h * -10.0));
            assert!(close(path.at(path.length()).pos, out_dir * 10.0));
            assert!(close(path.at(path.length()).heading, out_dir));
            // 弧的中點：離轉角那一側的圓心 6 m，朝向在兩個方向的正中間，曲率右轉是正的
            let mid = path.at(4.0 + arc / 2.0);
            let center = h * -6.0 + out_dir * 6.0;
            assert!((mid.pos.distance(center) - 6.0).abs() < 1e-3);
            assert!(close(mid.heading, (h + out_dir).normalize()));
            assert!(
                (mid.curvature - sign / 6.0).abs() < 1e-4,
                "{}",
                mid.curvature
            );
            // 弧上往圓心 1 m：右轉是右手邊、左轉是左手邊
            let inner = mid.pos + (center - mid.pos).normalize();
            let (s, lateral) = path.project(inner);
            assert!((s - (4.0 + arc / 2.0)).abs() < 1e-2, "{s}");
            assert!((lateral - sign).abs() < 1e-3, "{lateral}");
        }
    }
}

#[test]
fn position_heading_and_projection_agree_everywhere_on_a_path() {
    // 沿路每 0.25 m：位置連續、投影回去是同一個距離、偏右 0.4 m 投影也是 0.4 m
    let paths = [
        quarter_turn(Side::North, Side::East, 5.1),
        quarter_turn(Side::West, Side::South, 10.0),
        LanePath::u_turn(
            Vec2::new(5.5, 0.0),
            Vec2::NEG_Y,
            Vec2::new(-5.5, 0.0),
            7.4,
            4.0,
        ),
        LanePath::shift(Vec2::ZERO, Vec2::X, Vec2::new(20.0, -0.8)),
    ];
    for (k, path) in paths.iter().enumerate() {
        let mut last = path.at(0.0);
        let mut s = 0.0;
        while s <= path.length() {
            let here = path.at(s);
            assert!(here.pos.distance(last.pos) < 0.26, "#{k} 在 {s} 斷開");
            assert!(here.heading.dot(last.heading) > 0.995, "#{k} 在 {s} 折角");
            assert!((here.heading.length() - 1.0).abs() < 1e-4);
            let (back, lateral) = path.project(here.pos);
            assert!(
                (back - s).abs() < 0.01 && lateral.abs() < 1e-3,
                "#{k} {s} → {back}, {lateral}"
            );
            let (back, lateral) = path.project(here.pos + right_of(here.heading) * 0.4);
            assert!(
                (back - s).abs() < 0.05 && (lateral - 0.4).abs() < 1e-2,
                "#{k} 偏右：{s} → {back}, {lateral}"
            );
            last = here;
            s += 0.25;
        }
    }
}

#[test]
fn u_turn_goes_straight_first_and_comes_back_on_the_other_lane() {
    // 往北的車道 x = 5.5，迴轉到往南的車道 x = −5.5；先直行 7.4 m 再左轉半圈
    let path = LanePath::u_turn(
        Vec2::new(5.5, 0.0),
        Vec2::NEG_Y,
        Vec2::new(-5.5, 0.0),
        7.4,
        9.0,
    );
    assert!((path.length() - (14.8 + 5.5 * PI)).abs() < 1e-3);
    let top = path.at(7.4 + 5.5 * FRAC_PI_2);
    assert!(close(top.pos, Vec2::new(0.0, -12.9)), "{}", top.pos);
    assert!(close(top.heading, Vec2::NEG_X));
    assert!((top.curvature + 1.0 / 5.5).abs() < 1e-4);
    let end = path.at(path.length());
    assert!(close(end.pos, Vec2::new(-5.5, 0.0)) && close(end.heading, Vec2::Y));
}

#[test]
fn u_turn_with_a_smaller_radius_crosses_straight_in_between() {
    // 間距 17.5 m、半徑 8 m：兩個四分之一圓中間直直開 1.5 m，最遠只到 7.4 + 8
    let path = LanePath::u_turn(Vec2::ZERO, Vec2::NEG_Y, Vec2::new(-17.5, 0.0), 7.4, 8.0);
    assert!((path.length() - (14.8 + 8.0 * PI + 1.5)).abs() < 1e-3);
    let middle = path.at(path.length() / 2.0);
    assert!(close(middle.pos, Vec2::new(-8.75, -15.4)), "{}", middle.pos);
    assert_eq!(middle.curvature, 0.0);
    let end = path.at(path.length());
    assert!(close(end.pos, Vec2::new(-17.5, 0.0)) && close(end.heading, Vec2::Y));
}

#[test]
fn shift_moves_sideways_without_turning_the_car() {
    // 往東 20 m、往南（右手邊）移 0.8 m：頭尾都朝東；沒有橫移時就是直線
    let path = LanePath::shift(Vec2::ZERO, Vec2::X, Vec2::new(20.0, 0.8));
    assert!(close(path.at(0.0).heading, Vec2::X));
    let end = path.at(path.length());
    assert!(close(end.pos, Vec2::new(20.0, 0.8)) && close(end.heading, Vec2::X));
    assert!(path.at(1.0).curvature > 0.0 && path.at(path.length() - 1.0).curvature < 0.0);
    let straight = LanePath::shift(Vec2::ZERO, Vec2::X, Vec2::new(20.0, 0.0));
    assert!((straight.length() - 20.0).abs() < 1e-4);
    assert_eq!(straight.at(10.0).curvature, 0.0);
}

#[test]
fn curves_lists_every_arc_with_its_reach_and_radius() {
    let path = quarter_turn(Side::North, Side::East, 6.0);
    let curves: Vec<_> = path.curves().collect();
    assert_eq!(curves.len(), 1);
    let (from, to, radius) = curves[0];
    assert!((from - 4.0).abs() < 1e-3 && (to - (4.0 + 6.0 * FRAC_PI_2)).abs() < 1e-3);
    assert!((radius - 6.0).abs() < 1e-4);
    assert_eq!(LanePath::line(Vec2::ZERO, Vec2::X).curves().count(), 0);
}
