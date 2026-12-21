//! NPC 車路線：轉角解析成車道上的點、讀檔檢查（用 `tests` 的小測試地圖）

use bevy::prelude::*;

use super::tests::{assert_error, assert_own_error, errors_of, test_layout, test_osm, test_own};
use super::*;

#[test]
fn routes_resolve_lane_points() {
    // 從路緣數來第一線的中心：西路、北街的車行道 8 m，每個方向一線（4 m），東側（南側）那一線在 −48；
    // 東路車行道 44～56，每個方向兩線（3 m），西側第一線 45.5；南街車行道 46～54，北側第一線 48
    assert_eq!(
        test_layout().route("環").points,
        [
            Vec3::new(-48.0, 0.0, -48.0),
            Vec3::new(45.5, 0.0, -48.0),
            Vec3::new(45.5, 0.0, 48.0),
            Vec3::new(-48.0, 0.0, 48.0),
        ]
    );
}

#[test]
fn rejects_route_lane_beyond_the_lanes_on_that_side() {
    // 東路雙向、每個方向兩線：從西側只數得到兩線
    assert_own_error(
        |own| own.npc_routes[0].corners[1].ns_lane = -3,
        "NPC 路線 #0「環」轉角 #1（東路×北街）：「東路」（-100～100）從西側的路緣數來沒有第 3 線",
    );
    assert_own_error(
        |own| own.npc_routes[0].corners[1].ew_lane = 2,
        "NPC 路線 #0「環」轉角 #1（東路×北街）：「北街」（-100～100）從南側的路緣數來沒有第 2 線",
    );
}

#[test]
fn rejects_route_lane_zero() {
    assert_own_error(
        |own| own.npc_routes[0].corners[0].ns_lane = 0,
        "NPC 路線 #0「環」轉角 #0（西路×北街）：「西路」的車道從 ±1 數起，不能是 0",
    );
}

#[test]
fn route_lane_is_taken_from_every_carriageway_segment_meeting_the_corner() {
    // 東路在北街口斷成兩段、各自停在北街的立面線上。人行道改成 5 m（車行道 45～55）：
    // 雙向每個方向 2 線（各 2.5 m），單行 3 線（各 3.33 m）；南段改成單行時，從西側數來第一線的位置不一樣
    let mut osm = test_osm();
    let mut south = osm.roads[1].clone();
    osm.roads[1].to = -56.0;
    south.from = -44.0;
    south.oneway = Some(OneWay::Increasing);
    osm.roads.push(south);
    let mut own = test_own();
    own.sections[1].sidewalk = Some(5.0);
    assert_error(
        &osm,
        &own,
        "NPC 路線 #0「環」轉角 #1（東路×北街）：「東路」接到這個路口的兩段，從西側數來第 1 線的位置不一樣（46.25、46.66",
    );
    // 兩段一樣（都雙向）就沒事
    osm.roads.last_mut().unwrap().oneway = None;
    assert_eq!(errors_of(&osm, &own), Vec::<String>::new());
}

#[test]
fn route_lane_ignores_pedestrian_segments_at_the_corner() {
    // 中街徒步段停在東路的西緣：東路×中街的轉角只看東路，中街沒有車道可數
    let mut own = test_own();
    own.npc_routes[0].corners[1].ew = "中街".to_string();
    assert_error(
        &test_osm(),
        &own,
        "NPC 路線 #0「環」轉角 #1（東路×中街）：「中街」在這個路口沒有車行段",
    );
}

#[test]
#[should_panic(expected = "地圖沒有「外環」這條 NPC 路線")]
fn route_lookup_panics_on_unknown_name() {
    test_layout().route("外環");
}

#[test]
fn rejects_route_corner_that_does_not_meet() {
    // 中街東段停在東路西緣，再縮短就到不了東路
    let mut osm = test_osm();
    osm.roads[5].to = 30.0;
    let mut own = test_own();
    own.npc_routes[0].corners[1].ew = "中街".to_string();
    assert_error(
        &osm,
        &own,
        "NPC 路線 #0「環」轉角 #1（東路×中街）：「東路」和「中街」沒有交會",
    );
}

#[test]
fn rejects_route_with_single_corner() {
    assert_own_error(
        |own| own.npc_routes[0].corners.truncate(1),
        "NPC 路線 #0「環」：至少要兩個轉角",
    );
}

#[test]
fn rejects_route_corner_with_streets_swapped() {
    // ns 欄位填了東西向的路：車道會數在錯的軸上，要報方向不對
    assert_own_error(
        |own| {
            let corner = &mut own.npc_routes[0].corners[0];
            std::mem::swap(&mut corner.ns, &mut corner.ew);
        },
        "NPC 路線 #0「環」轉角 #0（北街×西路）：「北街」的方向不對",
    );
}

#[test]
fn rejects_route_corner_with_north_south_street_as_ew() {
    assert_own_error(
        |own| own.npc_routes[0].corners[2].ew = "東路".to_string(),
        "NPC 路線 #0「環」轉角 #2（東路×東路）：「東路」的方向不對",
    );
}

#[test]
fn rejects_duplicate_route_name_and_still_checks_its_corners() {
    let mut own = test_own();
    let mut copy = own.npc_routes[0].clone();
    copy.corners[0].ns = "沒有路".to_string();
    own.npc_routes.push(copy);
    assert_error(&test_osm(), &own, "NPC 路線 #1「環」：和 #0 同名");
    assert_error(
        &test_osm(),
        &own,
        "NPC 路線 #1「環」轉角 #0（沒有路×北街）：沒有「沒有路」這條路",
    );
}
