use super::*;
use crate::world::{ximending_layout, MapLayout, Side};

/// 路名、方向、起點在 from 附近的車道段
fn strip(layout: &MapLayout, street: &str, heading: Side, from: Vec2) -> usize {
    let lanes = &layout.lanes;
    lanes
        .strips
        .iter()
        .position(|s| {
            layout.segments[s.segment].street == street
                && s.heading == heading
                && s.path.at(0.0).pos.distance(from) < 0.1
        })
        .unwrap_or_else(|| panic!("沒有這條車道段"))
}

/// 中華路往南的快車道最內側（x 98.925），漢口街口出來的那一截：下一個路口是武昌街，再來是成都路
fn zhonghua_south(layout: &MapLayout) -> usize {
    strip(layout, "中華路", Side::South, Vec2::new(98.925, -135.5))
}

#[test]
fn the_road_ahead_runs_on_through_junctions_without_a_gap() {
    let layout = ximending_layout();
    let lanes = &layout.lanes;
    let start = zhonghua_south(&layout);
    let route = layout.route("中華路");
    let track = Track::Strip(start);
    let ahead = Ahead::new(lanes, &track, 10.0, |i| route.turn_at(i), 260.0);
    assert_eq!(ahead.end, None);
    // 每 0.25 m 一點：位置與方向都連續，一路到成都路口迴轉、往回開
    let mut last = ahead.at(0.0);
    assert!(last.pos.distance(Vec2::new(98.925, -125.5)) < 0.01);
    for k in 1..=1040 {
        let here = ahead.at(k as f32 * 0.25);
        assert!(
            here.pos.distance(last.pos) < 0.26,
            "{} → {}",
            last.pos,
            here.pos
        );
        assert!(here.heading.dot(last.heading) > 0.99, "{}", here.pos);
        last = here;
    }
    assert!(last.heading.distance(Vec2::NEG_Y) < 0.01, "{last:?}");
}

#[test]
fn distances_to_curves_and_stop_lines_count_from_the_car() {
    let layout = ximending_layout();
    let lanes = &layout.lanes;
    let start = zhonghua_south(&layout);
    let route = layout.route("中華路");
    let track = Track::Strip(start);
    let near = |along: f32| {
        let ahead = Ahead::new(lanes, &track, along, |i| route.turn_at(i), 260.0);
        let stops: Vec<f32> = ahead.stops().map(|(d, _)| d).collect();
        let curves: Vec<(f32, f32)> = ahead.curves().collect();
        (stops, curves)
    };
    // 成都路口的停止線在 z 58.45；車在 z −125.5，迴轉的圓弧從停止線再過 6.7 m 開始，半徑 5.5 m
    let (stops, curves) = near(10.0);
    let turn = 58.45 + 125.5;
    assert!(stops.iter().any(|d| (d - turn).abs() < 0.01), "{stops:?}");
    assert!(stops.windows(2).all(|w| w[0] < w[1]));
    assert!((curves[0].0 - (turn + 6.7)).abs() < 0.01 && (curves[0].1 - 5.5).abs() < 0.01);
    // 再往前開 5 m，每一個距離都少 5 m
    let (closer, _) = near(15.0);
    for (a, b) in stops.iter().zip(&closer) {
        assert!((a - b - 5.0).abs() < 0.01);
    }
    // 開過現在這一截的停止線之後，距離是負的
    let length = lanes.strips[start].path.length();
    let (past, _) = near(length + 1.0);
    assert!((past[0] + 1.0).abs() < 0.01, "{past:?}");
}

#[test]
fn the_road_ends_where_the_map_does() {
    // 中華路往南、成都路以南：通到地圖南界，沒有路了
    let layout = ximending_layout();
    let lanes = &layout.lanes;
    let last = lanes
        .strips
        .iter()
        .position(|s| s.junction.is_none() && s.heading == Side::South)
        .expect("有開到南界的車道段");
    let track = Track::Strip(last);
    let length = lanes.strips[last].path.length();
    let ahead = Ahead::new(lanes, &track, 3.0, |_| None, 500.0);
    assert!((ahead.end.expect("有盡頭") - (length - 3.0)).abs() < 0.01);
}

#[test]
fn changing_lanes_leads_onto_the_new_lane() {
    let layout = ximending_layout();
    let lanes = &layout.lanes;
    let from = zhonghua_south(&layout);
    let to = lanes.strips[from].right.expect("右邊有車道");
    let begin = lanes.strips[from].path.at(10.0);
    let (along, lateral) = lanes.strips[to].path.project(begin.pos);
    let end = lanes.strips[to].path.at(along + 20.0).pos;
    let path = LanePath::shift(begin.pos, begin.heading, end);
    let length = path.length();
    let track = Track::Change { to, path };
    let ahead = Ahead::new(lanes, &track, 0.0, |_| None, 60.0);
    assert!((lateral.abs() - 3.25).abs() < 0.01);
    // 換完那一點和之後 10 m 都在新車道的中線上
    assert!(ahead.at(length).pos.distance(end) < 0.01);
    let (_, off) = lanes.strips[to].path.project(ahead.at(length + 10.0).pos);
    assert!(off.abs() < 0.01, "{off}");
    // 橫移的兩段圓弧算進彎道
    assert_eq!(ahead.curves().take_while(|(d, _)| *d < length).count(), 2);
}

#[test]
fn curves_and_stop_lines_already_passed_are_left_out() {
    let layout = ximending_layout();
    let lanes = &layout.lanes;
    // 連接線的圓弧轉完、還沒開到底：前面只剩直線
    let (index, link) = lanes
        .links
        .iter()
        .enumerate()
        .find(|(_, l)| {
            let last = l.path.curves().map(|c| c.1).fold(0.0, f32::max);
            last > 0.0 && last < l.path.length() - 1.0
        })
        .expect("有轉完還有一截直線的連接線");
    let turned = link.path.curves().map(|c| c.1).fold(0.0, f32::max);
    let track = Track::Link(index);
    let curves = |along: f32| {
        Ahead::new(lanes, &track, along, |_| None, 1.0)
            .curves()
            .count()
    };
    assert_eq!((curves(turned - 0.1), curves(turned + 0.1)), (1, 0));
    // 換車道途中：新車道上已經在後面的停止線不算
    let (from, to, stop) = lanes
        .strips
        .iter()
        .enumerate()
        .find_map(|(i, s)| {
            let stop = s.stops.first()?;
            (stop.at < s.path.length() - 50.0).then_some((i, s.left.or(s.right)?, *stop))
        })
        .expect("有停止線在中間的車道段");
    let begin = lanes.strips[from].path.at(stop.at + 10.0);
    let end = lanes.strips[to].path.at(stop.at + 30.0).pos;
    let path = LanePath::shift(begin.pos, begin.heading, end);
    let track = Track::Change { to, path };
    let ahead = Ahead::new(lanes, &track, 0.0, |_| None, 60.0);
    assert!(ahead.stops().all(|(distance, _)| distance > 0.0));
}
