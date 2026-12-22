//! 車道網：車道段怎麼切、路口怎麼接、哪些走不通、停止線在哪（小測試地圖與真實資料）

use std::collections::HashSet;

use bevy::prelude::*;

use super::lanes::{LaneNetwork, LaneStrip, Turn};
use super::tests::{test_layout, test_osm, test_own};
use super::*;

fn test_network() -> LaneNetwork {
    LaneNetwork::new(&test_layout())
}

fn ximending() -> (MapLayout, LaneNetwork) {
    let layout = ximending_layout();
    let network = LaneNetwork::new(&layout);
    (layout, network)
}

/// 車道段的頭尾
fn ends(strip: &LaneStrip) -> (Vec2, Vec2) {
    (
        strip.path.at(0.0).pos,
        strip.path.at(strip.path.length()).pos,
    )
}

/// 起點在 from 附近（1 cm）、往 heading 的車道段
fn strip_from(network: &LaneNetwork, heading: Side, from: Vec2) -> usize {
    network
        .strips
        .iter()
        .position(|s| s.heading == heading && ends(s).0.distance(from) < 0.01)
        .unwrap_or_else(|| panic!("沒有從 {from} 往 {heading:?} 的車道段"))
}

/// 從第 from 條車道段做 turn、地上畫箭頭的連接線接到哪一條車道段
fn exits(network: &LaneNetwork, from: usize, turn: Turn) -> Vec<usize> {
    network
        .links
        .iter()
        .filter(|l| l.from == from && l.turn == turn && l.marked)
        .map(|l| l.to)
        .collect()
}

#[test]
fn strips_run_between_the_stop_lines_of_the_junctions() {
    let network = test_network();
    // 西路、北街、南街各 3 段 × 每向一線；東路 3 段 × 每向兩線
    assert_eq!(network.strips.len(), 3 * 2 * 3 + 3 * 4);
    // 西路往南那一線：北街車行道 −54～−46、南街 46～54，再往外 6.4 m
    let middle = &network.strips[strip_from(&network, Side::South, Vec2::new(-52.0, -39.6))];
    assert!(ends(middle).1.distance(Vec2::new(-52.0, 39.6)) < 0.01);
    assert!((middle.path.length() - 79.2).abs() < 0.01);
    // 往北那一線同一段，頭尾相反
    let back = &network.strips[strip_from(&network, Side::North, Vec2::new(-48.0, 39.6))];
    assert!(ends(back).1.distance(Vec2::new(-48.0, -39.6)) < 0.01);
}

#[test]
fn neighbours_are_the_lanes_beside_going_the_same_way() {
    let network = test_network();
    // 東路往南兩線：45.5（最外側）、48.5。往南的右手邊是西
    let outer = strip_from(&network, Side::South, Vec2::new(45.5, -39.6));
    let inner = strip_from(&network, Side::South, Vec2::new(48.5, -39.6));
    assert_eq!(network.strips[outer].left, Some(inner));
    assert_eq!(network.strips[outer].right, None);
    assert_eq!(network.strips[inner].right, Some(outer));
    // 左邊是對向車道，不算
    assert_eq!(network.strips[inner].left, None);
    // 往北的兩線：51.5（內側）、54.5，右手邊是東
    let outer = strip_from(&network, Side::North, Vec2::new(54.5, 39.6));
    let inner = strip_from(&network, Side::North, Vec2::new(51.5, 39.6));
    assert_eq!(network.strips[inner].right, Some(outer));
    assert_eq!(network.strips[outer].left, Some(inner));
}

#[test]
fn turns_leave_from_the_outer_or_inner_lane_into_the_first_lane_wide_enough() {
    let network = test_network();
    // 北街往東右轉進東路往南：第一線（45.5）半徑只有 2.3 m，轉進第二線（48.5）
    let north_street = strip_from(&network, Side::East, Vec2::new(-39.6, -48.0));
    assert_eq!(
        exits(&network, north_street, Turn::Right),
        [strip_from(&network, Side::South, Vec2::new(48.5, -39.6))]
    );
    // 左轉進東路往北：內側那一線（51.5）
    assert_eq!(
        exits(&network, north_street, Turn::Left),
        [strip_from(&network, Side::North, Vec2::new(51.5, -60.4))]
    );
    // 直行接到對面同一線
    assert_eq!(
        exits(&network, north_street, Turn::Straight),
        [strip_from(&network, Side::East, Vec2::new(62.4, -48.0))]
    );
    // 東路往南右轉只從外側、左轉只從內側；兩線都直行
    let outer = strip_from(&network, Side::South, Vec2::new(45.5, -39.6));
    let inner = strip_from(&network, Side::South, Vec2::new(48.5, -39.6));
    assert_eq!(exits(&network, outer, Turn::Right).len(), 1);
    assert_eq!(exits(&network, inner, Turn::Right).len(), 0);
    assert_eq!(exits(&network, outer, Turn::Left).len(), 0);
    assert_eq!(exits(&network, inner, Turn::Left).len(), 1);
    assert_eq!(exits(&network, outer, Turn::Straight).len(), 1);
    assert_eq!(exits(&network, inner, Turn::Straight).len(), 1);
    // 沒有分隔島的路不能迴轉
    assert!(network.links.iter().all(|l| l.turn != Turn::Back));
}

#[test]
fn turning_into_a_single_lane_takes_the_widest_radius_it_can() {
    // 西路往北右轉進北街往東只有一線：離轉角都是 2 m，車身留 1.45 m，半徑 3.33 m
    let network = test_network();
    let from = strip_from(&network, Side::North, Vec2::new(-48.0, 39.6));
    let link = network
        .links
        .iter()
        .find(|l| l.from == from && l.turn == Turn::Right)
        .expect("可以右轉");
    let (_, _, radius) = link.path.curves().next().expect("有圓弧");
    assert!((radius - 3.33).abs() < 0.01, "{radius}");
}

#[test]
fn one_way_streets_only_connect_the_way_they_run() {
    // 北街改成往西單行：西路往北只能左轉進北街，不能右轉
    let mut osm = test_osm();
    osm.roads[2].oneway = Some(OneWay::Decreasing);
    // 測試地圖的路線在這裡右轉
    let mut own = test_own();
    own.npc_routes.clear();
    let layout = MapLayout::from_files(&osm, &own).expect("改單行後仍通過檢查");
    let network = LaneNetwork::new(&layout);
    let from = strip_from(&network, Side::North, Vec2::new(-48.0, 39.6));
    assert_eq!(exits(&network, from, Turn::Right).len(), 0);
    assert_eq!(exits(&network, from, Turn::Left).len(), 1);
    assert!(network
        .strips
        .iter()
        .all(|s| s.heading != Side::East || ends(s).0.y > 0.0));
}

#[test]
fn lanes_toward_the_edge_of_the_map_are_closed() {
    let network = test_network();
    // 圍成一圈的四段走得通；往邊界的走不通，從邊界進來的走得通
    let open = |heading, from| network.strips[strip_from(&network, heading, from)].open;
    assert!(open(Side::South, Vec2::new(-52.0, -39.6)));
    assert!(open(Side::East, Vec2::new(-39.6, -48.0)));
    assert!(!open(Side::North, Vec2::new(-48.0, -60.4)));
    assert!(!open(Side::East, Vec2::new(62.4, -48.0)));
    assert!(open(Side::South, Vec2::new(-52.0, -100.0)));
}

#[test]
fn ximending_has_the_expected_turns() {
    let (_, network) = ximending();
    let count = |marked| {
        [Turn::Straight, Turn::Right, Turn::Left, Turn::Back].map(|turn| {
            let links = network.links.iter();
            links
                .filter(|l| l.turn == turn && l.marked == marked)
                .count()
        })
    };
    // 直行 97 條加成都路的路段接縫 1 條
    assert_eq!(count(true), [98, 24, 21, 4]);
    // 沒換到邊上那一線的車跟著轉的
    assert_eq!(count(false), [0, 11, 1, 4]);
    assert_eq!(network.strips.len(), 139);
    assert_eq!(network.strips.iter().filter(|s| s.open).count(), 95);
}

#[test]
fn going_straight_keeps_to_the_same_lane() {
    // 直行的連接線都接到正對面那一線，不橫移；例外是成都路的路段接縫（雙向一線接到單行三線），移 0.79 m
    let (_, network) = ximending();
    let mut sideways: Vec<f32> = network
        .links
        .iter()
        .filter(|l| l.turn == Turn::Straight)
        .map(|l| {
            let from = &network.strips[l.from].path;
            from.project(l.path.at(l.path.length()).pos).1.abs()
        })
        .collect();
    sideways.sort_by(f32::total_cmp);
    let seam = sideways.pop().expect("有直行的連接線");
    assert!((seam - 0.79).abs() < 0.01, "{seam}");
    assert!(sideways.iter().all(|&s| s < 0.01), "{sideways:?}");
}

#[test]
fn every_link_starts_and_ends_exactly_on_its_strips() {
    let (_, network) = ximending();
    assert!(network.links.len() > 100);
    for link in &network.links {
        let (from, to) = (&network.strips[link.from], &network.strips[link.to]);
        let (start, end) = (link.path.at(0.0), link.path.at(link.path.length()));
        assert!(start.pos.distance(ends(from).1) < 0.01, "{link:?}");
        assert!(end.pos.distance(ends(to).0) < 0.01, "{link:?}");
        assert!(
            start.heading.dot(from.heading.outward()) > 0.9999,
            "{link:?}"
        );
        assert!(end.heading.dot(to.heading.outward()) > 0.9999, "{link:?}");
    }
}

#[test]
fn turn_radii_are_at_least_four_and_a_half_metres_except_into_single_lanes() {
    let (_, network) = ximending();
    let mut tight = 0;
    for link in network.links.iter().filter(|l| l.turn != Turn::Straight) {
        let radius = link
            .path
            .curves()
            .map(|c| c.2)
            .fold(f32::INFINITY, f32::min);
        if radius < 4.5 {
            // 成都路東段每個方向只有一線
            tight += usize::from(link.marked);
            assert!(radius > 3.0, "{radius}");
            assert!(
                network.strips[link.to].left.is_none() && network.strips[link.to].right.is_none()
            );
        }
    }
    assert_eq!(tight, 2);
}

/// 車身中心在 p、往 heading，左右各 half 公尺的兩點都在車行道上
fn body_on_carriageway(surfaces: &[Surface], p: PathPoint, half: f32) -> bool {
    let side = right_of(p.heading) * half;
    [p.pos + side, p.pos - side].iter().all(|&q| {
        surfaces
            .iter()
            .any(|s| s.kind == SurfaceKind::Carriageway && s.rect.inflate(0.001).contains(q))
    })
}

#[test]
fn a_bus_stays_on_the_carriageway_along_every_lane_and_turn() {
    let (layout, network) = ximending();
    let surfaces = layout.road_surfaces();
    let paths = network
        .strips
        .iter()
        .map(|s| &s.path)
        .chain(network.links.iter().map(|l| &l.path));
    let mut checked = 0;
    for path in paths {
        let mut s = 0.0;
        while s <= path.length() {
            let here = path.at(s);
            // 公車寬 2.8 m
            assert!(
                body_on_carriageway(&surfaces, here, 1.4),
                "公車在 {} 壓出車行道",
                here.pos
            );
            checked += 1;
            s += 0.5;
        }
    }
    assert!(checked > 10_000, "只看了 {checked} 點");
}

#[test]
fn median_split_roads_do_not_mix_fast_and_slow_lanes() {
    // 中華路快慢車道之間隔著分隔島：慢車道兩線、快車道三線各自相鄰
    let (layout, network) = ximending();
    let zhonghua = layout.at("中華路");
    let mut sizes = HashSet::new();
    for strip in network
        .strips
        .iter()
        .filter(|s| layout.segments[s.segment].at == zhonghua && s.right.is_none())
        .filter(|s| layout.segments[s.segment].axis == RoadAxis::NorthSouth)
    {
        let mut size = 1;
        let mut next = strip.left;
        while let Some(i) = next {
            size += 1;
            next = network.strips[i].left;
        }
        sizes.insert(size);
    }
    assert_eq!(sizes, HashSet::from([2, 3]));
}

#[test]
fn every_stop_line_is_on_each_lane_it_governs() {
    let (layout, network) = ximending();
    let sites = layout.signal_sites();
    for (site, signal) in sites.iter().enumerate() {
        for (approach, a) in signal.approaches.iter().enumerate() {
            // 這個方向的車道數：停止線橫向範圍裡的車道中心
            let lanes = layout.sections[a.segment]
                .lanes()
                .into_iter()
                .filter(|lane| {
                    a.stop_spans
                        .iter()
                        .any(|&(lo, hi)| lo < lane.center() && lane.center() < hi)
                })
                .count();
            let stops: Vec<(&LaneStrip, f32)> = network
                .strips
                .iter()
                .flat_map(|s| s.stops.iter().map(move |stop| (s, stop)))
                .filter(|(_, stop)| (stop.site, stop.approach) == (site, approach))
                .map(|(s, stop)| (s, stop.at))
                .collect();
            assert!(
                lanes > 0 && stops.len() == lanes,
                "{site} {approach}：{} / {lanes}",
                stops.len()
            );
            for (strip, at) in stops {
                assert_eq!(strip.heading, a.heading);
                assert!((0.0..=strip.path.length() + 0.01).contains(&at));
                let there = strip.path.at(at).pos;
                assert!(
                    a.distance_to_stop(there).abs() < 0.01,
                    "{site} {approach} {there}"
                );
            }
        }
    }
}

#[test]
fn stop_lines_along_a_strip_are_in_driving_order_and_end_at_the_junction() {
    let (_, network) = ximending();
    let mut two = 0;
    for strip in &network.strips {
        assert!(strip.stops.windows(2).all(|w| w[0].at < w[1].at));
        two += usize::from(strip.stops.len() > 1);
        // 終點接到路口的，最後一條停止線就是終點
        if strip.junction.is_some() {
            let last = strip.stops.last().expect("路口都有停止線");
            assert!((last.at - strip.path.length()).abs() < 0.01);
        }
    }
    // 昆明街、西寧南路過武昌街徒步段，成都路過路段中間的斑馬線
    assert!(two >= 3 + 4 + 3, "{two}");
}

#[test]
fn every_open_lane_leads_on_by_itself() {
    // 不換車道也一直開得下去：走得通的車道段，自己就有一條接到走得通的車道段
    let (_, network) = ximending();
    assert!(network.strips.iter().any(|s| s.open));
    for (i, strip) in network.strips.iter().enumerate().filter(|(_, s)| s.open) {
        assert!(
            network
                .links
                .iter()
                .any(|link| link.from == i && network.strips[link.to].open),
            "{i} {:?}",
            ends(strip)
        );
    }
}

/// 第 strip 條車道段出發的轉彎連接線：（畫不畫箭頭, 轉哪邊, 接到第幾線〔由右往左數，從 0 起〕）
fn turns_from(network: &LaneNetwork, strip: usize) -> Vec<(bool, Turn, usize)> {
    network
        .links
        .iter()
        .filter(|l| l.from == strip && l.turn != Turn::Straight)
        .map(|l| {
            let lane =
                std::iter::successors(network.strips[l.to].right, |&j| network.strips[j].right)
                    .count();
            (l.marked, l.turn, lane)
        })
        .collect()
}

#[test]
fn every_lane_turns_side_by_side_where_only_turning_leads_on() {
    let network = test_network();
    // 東路往南開到南街：直行通到邊界，只有右轉走得通。內側那一線也能右轉，但不畫箭頭
    let inner = strip_from(&network, Side::South, Vec2::new(48.5, -39.6));
    assert!(turns_from(&network, inner).contains(&(false, Turn::Right, 0)));

    let (layout, network) = ximending();
    // 峨嵋街往東開到西寧南路：對面是徒步街，每一線都只能右轉，都畫箭頭
    let emei = layout.at("峨嵋街");
    let mut lanes: Vec<usize> = (0..network.strips.len())
        .filter(|&i| {
            let s = &network.strips[i];
            layout.segments[s.segment].at == emei
                && s.heading == Side::East
                && s.junction.is_some()
                && !network
                    .links
                    .iter()
                    .any(|l| l.from == i && l.turn == Turn::Straight)
        })
        .collect();
    // 由右（南，Z 大）往左
    lanes.sort_by(|&a, &b| {
        ends(&network.strips[b])
            .0
            .y
            .total_cmp(&ends(&network.strips[a]).0.y)
    });
    let turns: Vec<_> = lanes.iter().map(|&i| turns_from(&network, i)).collect();
    assert_eq!(turns.len(), 3, "{turns:?}");
    for pair in turns.windows(2) {
        let [(true, Turn::Right, near)] = pair[0][..] else {
            panic!("{turns:?}")
        };
        let [(true, Turn::Right, far)] = pair[1][..] else {
            panic!("{turns:?}")
        };
        assert_eq!(far, near + 1, "{turns:?}");
    }
}

#[test]
fn lanes_turning_side_by_side_keep_a_car_width_apart() {
    let (_, network) = ximending();
    let closest = |turn: Turn| {
        let turning = || network.links.iter().filter(move |l| l.turn == turn);
        let mut closest = f32::INFINITY;
        for (a, b) in turning().flat_map(|a| turning().map(move |b| (a, b))) {
            // 接到同一線的是匯入，不是並排
            if network.strips[a.from].left != Some(b.from) || a.to == b.to {
                continue;
            }
            for i in 0..=100 {
                let here = a.path.at(a.path.length() * i as f32 / 100.0).pos;
                for k in 0..=100 {
                    let there = b.path.at(b.path.length() * k as f32 / 100.0).pos;
                    closest = closest.min(here.distance(there));
                }
            }
        }
        closest
    };
    // 汽車寬 2 m，再留 50 cm；迴轉受交會路的寬度限制，只留 20 cm
    for (turn, least) in [(Turn::Right, 2.5), (Turn::Left, 2.5), (Turn::Back, 2.2)] {
        let gap = closest(turn);
        assert!((least..4.0).contains(&gap), "{turn:?}：{gap}");
    }
}
