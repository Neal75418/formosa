//! 轉向箭頭：畫哪幾個方向、畫在哪裡、形狀（小測試地圖與真實資料）

use std::collections::HashMap;

use bevy::prelude::*;

use super::arrows::{ArrowKind, LaneArrow, ARROW_LENGTH};
use super::lanes::{LaneNetwork, Turn};
use super::tests::test_layout;
use super::*;

const fn kind(straight: bool, right: bool, left: bool) -> ArrowKind {
    ArrowKind {
        straight,
        right,
        left,
    }
}

/// 箭尖離 at 不到 1 cm 的那個箭頭
fn arrow_at(network: &LaneNetwork, at: Vec2) -> LaneArrow {
    network
        .arrows()
        .into_iter()
        .find(|a| a.tip.distance(at) < 0.01)
        .unwrap_or_else(|| panic!("{at} 沒有箭頭"))
}

#[test]
fn arrows_show_the_ways_out_of_each_lane() {
    let network = LaneNetwork::new(&test_layout());
    // 東路往南開到南街（停止線 z 39.6，箭尖在上游 5 m）：外側直行＋右轉、內側直行＋左轉。
    // 內側沒換到車道時跟著右轉的，不畫
    let outer = arrow_at(&network, Vec2::new(45.5, 34.6));
    let inner = arrow_at(&network, Vec2::new(48.5, 34.6));
    assert_eq!(
        (outer.heading, outer.kind),
        (Side::South, kind(true, true, false))
    );
    assert_eq!(
        (inner.heading, inner.kind),
        (Side::South, kind(true, false, true))
    );
    // 西路每個方向只有一線：三個方向都有
    let only = arrow_at(&network, Vec2::new(-52.0, 34.6));
    assert_eq!(only.kind, kind(true, true, true));
    // 開到地圖邊界的車道段沒有箭頭，只有接到路口的才有
    let to_junction = network
        .strips
        .iter()
        .filter(|s| s.junction.is_some())
        .count();
    assert_eq!(network.arrows().len(), to_junction);
}

#[test]
fn ximending_arrows_match_the_lane_network() {
    let network = LaneNetwork::new(&ximending_layout());
    let mut kinds: HashMap<ArrowKind, usize> = HashMap::new();
    for arrow in network.arrows() {
        *kinds.entry(arrow.kind).or_default() += 1;
    }
    let expected = HashMap::from([
        (kind(true, false, false), 62),
        (kind(true, true, false), 16),
        (kind(true, false, true), 17),
        (kind(true, true, true), 2),
        (kind(false, true, false), 6),
        (kind(false, false, true), 2),
    ]);
    assert_eq!(kinds, expected);
    // 接到路口的車道段都有箭頭
    let to_junction = network.strips.iter().filter(|s| s.junction.is_some());
    assert_eq!(to_junction.count(), expected.values().sum::<usize>());
    // 每一條畫箭頭的直行、左右轉都有箭頭指著
    for link in network.links.iter().filter(|l| l.marked) {
        let strip = &network.strips[link.from];
        if strip.junction.is_none() || link.turn == Turn::Back {
            continue;
        }
        let end = strip.path.at(strip.path.length()).pos;
        let arrow = arrow_at(&network, end - strip.heading.outward() * 5.0);
        let shown = match link.turn {
            Turn::Straight => arrow.kind.straight,
            Turn::Right => arrow.kind.right,
            _ => arrow.kind.left,
        };
        assert!(shown, "{arrow:?} {link:?}");
    }
}

/// 箭頭所在那條車道段的橫向範圍
fn across_of(network: &LaneNetwork, arrow: &LaneArrow) -> (f32, f32) {
    network
        .strips
        .iter()
        .find(|s| {
            let (along, lateral) = s.path.project(arrow.tip);
            s.heading == arrow.heading
                && lateral.abs() < 0.01
                && (0.0..=s.path.length()).contains(&along)
        })
        .expect("箭頭在車道段上")
        .across
}

#[test]
fn arrows_stay_inside_their_own_lane_clear_of_other_markings() {
    let layout = ximending_layout();
    let network = LaneNetwork::new(&layout);
    let sites = layout.signal_sites();
    let zebras: Vec<Rect> = sites
        .iter()
        .flat_map(|s| &s.zebras)
        .flat_map(Zebra::stripes)
        .collect();
    let markings = layout.lane_markings();
    let arrows = network.arrows();
    assert!(arrows.len() > 50 && zebras.len() > 100);
    for arrow in &arrows {
        let points: Vec<Vec2> = arrow
            .kind
            .triangles()
            .iter()
            .flatten()
            .map(|&p| arrow.place(p))
            .collect();
        let bounds = points[1..]
            .iter()
            .fold(Rect::from_corners(points[0], points[0]), |r, &p| {
                r.union_point(p)
            });
        // 橫的範圍在自己這一線車道裡，兩邊至少各留 30 cm
        let (lo, hi) = across_of(&network, arrow);
        let (from, to) = match arrow.heading {
            Side::North | Side::South => (bounds.min.x, bounds.max.x),
            Side::East | Side::West => (bounds.min.y, bounds.max.y),
        };
        assert!(from > lo + 0.3 && to < hi - 0.3, "{arrow:?} 超出車道");
        for other in zebras.iter().chain(markings.iter().map(|m| &m.rect)) {
            assert!(
                bounds.intersect(*other).is_empty(),
                "{arrow:?} 壓到標線 {other:?}"
            );
        }
    }
}

#[test]
fn arrow_shapes_point_forward_and_to_the_turning_side() {
    let extent = |k: ArrowKind| {
        let points: Vec<Vec2> = k.triangles().into_iter().flatten().collect();
        let fold = |f: fn(f32, f32) -> f32, axis: fn(&Vec2) -> f32| {
            points.iter().map(axis).reduce(f).expect("有頂點")
        };
        (
            Vec2::new(fold(f32::min, |p| p.x), fold(f32::min, |p| p.y)),
            Vec2::new(fold(f32::max, |p| p.x), fold(f32::max, |p| p.y)),
        )
    };
    for (s, r, l) in [
        (true, false, false),
        (false, true, false),
        (false, false, true),
        (true, true, false),
        (true, false, true),
        (true, true, true),
        (false, true, true),
    ] {
        let (min, max) = extent(kind(s, r, l));
        // 只往要轉的那一邊伸出去
        assert!(
            (max.x > 1.0) == r && (min.x < -1.0) == l,
            "{s} {r} {l}: {min} {max}"
        );
        // 尾端在 0、最前面在 5 m
        assert!(
            min.y.abs() < 1e-4 && (max.y - ARROW_LENGTH).abs() < 1e-4,
            "{s} {r} {l}: {min} {max}"
        );
        // 從上往下看是逆時針，正面才朝上
        for [a, b, c] in kind(s, r, l).triangles() {
            assert!((b - a).perp_dot(c - a) > 1e-4, "{s} {r} {l}: {a} {b} {c}");
        }
    }
    // 只有直行的左右對稱；直行＋右轉往右伸得比往左遠；左轉是右轉的鏡像
    let (min, max) = extent(kind(true, false, false));
    assert!((min.x + max.x).abs() < 1e-4);
    let (min, max) = extent(kind(true, true, false));
    assert!(max.x > -min.x + 0.5);
    let (right, left) = (
        extent(kind(false, true, false)),
        extent(kind(false, false, true)),
    );
    assert!((right.0.x + left.1.x).abs() < 1e-4 && (right.1.x + left.0.x).abs() < 1e-4);
}
