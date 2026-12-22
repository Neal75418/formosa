//! NPC 車路線：起點與一串轉向走過車道網、讀檔檢查、下一步往哪走（用 `tests` 的小測試地圖）

use bevy::prelude::*;

use super::tests::{assert_error, assert_own_error, errors_of, test_layout, test_osm, test_own};
use super::*;

/// 起點在 from 附近（1 cm）、往 heading 的車道段
fn strip_from(layout: &MapLayout, heading: Side, from: Vec2) -> usize {
    let mut strips = layout.lanes.strips.iter();
    strips
        .position(|s| s.heading == heading && s.path.at(0.0).pos.distance(from) < 0.01)
        .unwrap_or_else(|| panic!("沒有從 {from} 往 {heading:?} 的車道段"))
}

#[test]
fn routes_remember_the_turn_for_every_lane_along_the_way() {
    let layout = test_layout();
    let route = layout.route("環");
    let turn = |heading, x, z| route.turn_at(strip_from(&layout, heading, Vec2::new(x, z)));
    // 西路往北、北街往東、東路往南（兩線都記）、南街往西，下一個路口都是右轉
    assert_eq!(
        route.start,
        strip_from(&layout, Side::North, Vec2::new(-48.0, 39.6))
    );
    assert_eq!(turn(Side::North, -48.0, 39.6), Some(Turn::Right));
    assert_eq!(turn(Side::East, -39.6, -48.0), Some(Turn::Right));
    assert_eq!(turn(Side::South, 45.5, -39.6), Some(Turn::Right));
    assert_eq!(turn(Side::South, 48.5, -39.6), Some(Turn::Right));
    assert_eq!(turn(Side::West, 37.6, 48.0), Some(Turn::Right));
    // 反方向的、開出去的都不在路線上
    assert_eq!(turn(Side::South, -52.0, -39.6), None);
    assert_eq!(turn(Side::East, 62.4, -48.0), None);
}

#[test]
fn cars_take_the_turn_or_move_toward_the_lane_that_can() {
    let layout = test_layout();
    let lanes = &layout.lanes;
    // 東路往南開到南街：外側那一線直行、右轉都有，內側直行、左轉都有
    let outer = strip_from(&layout, Side::South, Vec2::new(45.5, -39.6));
    let inner = strip_from(&layout, Side::South, Vec2::new(48.5, -39.6));
    let next = |strip, wish| {
        let link = lanes.next_link(strip, wish).map(|i| &lanes.links[i]);
        link.map(|l| (l.turn, l.marked))
    };
    assert_eq!(next(outer, Some(Turn::Right)), Some((Turn::Right, true)));
    // 內側要右轉：先往外側換；沒換到就並排跟著轉
    assert_eq!(lanes.lane_toward(inner, Turn::Right), Some(outer));
    assert_eq!(next(inner, Some(Turn::Right)), Some((Turn::Right, false)));
    assert_eq!(lanes.lane_toward(outer, Turn::Right), None);
    assert_eq!(lanes.lane_toward(outer, Turn::Left), Some(inner));
    // 沒有要轉哪裡：直行只通到地圖邊界，走走得通的那一條
    assert_eq!(next(outer, None), Some((Turn::Right, true)));
    // 沒有這種轉向：一樣走走得通的
    assert_eq!(next(outer, Some(Turn::Back)), Some((Turn::Right, true)));
    assert_eq!(lanes.lane_toward(outer, Turn::Back), None);
    // 直行走得通時優先直行：東路往南穿過北街
    let north_end = strip_from(&layout, Side::South, Vec2::new(45.5, -100.0));
    assert_eq!(next(north_end, None), Some((Turn::Straight, true)));
}

#[test]
fn rejects_route_through_a_street_that_is_not_there() {
    assert_own_error(
        |own| own.npc_routes[0].start.street = "沒有路".to_string(),
        "NPC 路線 #0「環」：沒有「沒有路」這條路",
    );
    assert_own_error(
        |own| own.npc_routes[0].turns[1].at = "沒有路".to_string(),
        "NPC 路線 #0「環」轉向 #1（「沒有路」口右轉）：沒有「沒有路」這條路",
    );
}

#[test]
fn rejects_route_that_never_reaches_the_junction() {
    // 起點往反方向：西路往南開不到北街口（只有北端往南的那一截，直行會經過）
    assert_own_error(
        |own| own.npc_routes[0].start.heading = Side::East,
        "NPC 路線 #0「環」轉向 #0（「北街」口右轉）：「西路」沒有往東、開到這個路口的車道",
    );
    // 北街往東開不到南街口：一路直行到地圖邊界
    assert_own_error(
        |own| own.npc_routes[0].turns[1].at = "南街".to_string(),
        "NPC 路線 #0「環」轉向 #1（「南街」口右轉）：往東一路直行到不了這個路口",
    );
    // 徒步街的路口沒有車道
    assert_own_error(
        |own| own.npc_routes[0].turns[2].at = "中街".to_string(),
        "NPC 路線 #0「環」轉向 #2（「中街」口右轉）：往南一路直行到不了這個路口",
    );
}

#[test]
fn rejects_route_with_a_turn_that_is_not_allowed() {
    // 沒有分隔島的路不能迴轉
    assert_own_error(
        |own| own.npc_routes[0].turns[1].turn = Turn::Back,
        "NPC 路線 #0「環」轉向 #1（「東路」口迴轉）：這裡不能迴轉",
    );
    // 北街改成往西單行：西路往北不能右轉進去
    let mut osm = test_osm();
    osm.roads[2].oneway = Some(OneWay::Decreasing);
    assert_error(
        &osm,
        &test_own(),
        "NPC 路線 #0「環」轉向 #0（「北街」口右轉）：這裡不能右轉",
    );
}

#[test]
fn rejects_route_that_does_not_come_back() {
    // 最後左轉往南：開到地圖邊界，回不到西路往北
    assert_own_error(
        |own| own.npc_routes[0].turns[3].turn = Turn::Left,
        "NPC 路線 #0「環」：轉完之後往南一路直行回不到起點",
    );
    assert_own_error(
        |own| own.npc_routes[0].turns.clear(),
        "NPC 路線 #0「環」：至少要一個轉向",
    );
}

#[test]
fn rejects_route_turning_two_ways_from_the_same_stretch() {
    // 繞第一圈時北街往東在東路右轉，第二圈同一截改成直行
    let mut own = test_own();
    let route = &mut own.npc_routes[0];
    let mut again = route.turns.clone();
    again[1].turn = Turn::Straight;
    route.turns.extend(again);
    assert_error(
        &test_osm(),
        &own,
        "NPC 路線 #0「環」轉向 #5（「東路」口直行）：這一截已經走過，那次是右轉",
    );
}

#[test]
fn a_route_may_run_the_same_loop_twice() {
    let mut own = test_own();
    let again = own.npc_routes[0].turns.clone();
    own.npc_routes[0].turns.extend(again);
    assert_eq!(errors_of(&test_osm(), &own), Vec::<String>::new());
}

#[test]
#[should_panic(expected = "地圖沒有「外環」這條 NPC 路線")]
fn route_lookup_panics_on_unknown_name() {
    test_layout().route("外環");
}

#[test]
fn rejects_duplicate_route_name_and_still_checks_its_turns() {
    let mut own = test_own();
    let mut copy = own.npc_routes[0].clone();
    copy.start.street = "沒有路".to_string();
    own.npc_routes.push(copy);
    assert_error(&test_osm(), &own, "NPC 路線 #1「環」：和 #0 同名");
    assert_error(&test_osm(), &own, "NPC 路線 #1「環」：沒有「沒有路」這條路");
}
