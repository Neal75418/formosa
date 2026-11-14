//! 地圖資料：讀檔、檢查規則、路口與路線的解析（用一張小的測試地圖）

use bevy::prelude::*;

use super::*;
use crate::world::{MapBounds, WorldPlugin};

/// 測試地圖的 OpenStreetMap 衍生資料：四條車行道圍成一圈，中間一條東西向徒步街（中街，被短街分成兩段）
/// 和一條南北向徒步街（短街：北端到北街南緣，南端到中街南緣）
pub(super) const TEST_OSM: &str = r#"(
    bounds: (min_x: -100.0, max_x: 100.0, min_z: -100.0, max_z: 100.0),
    roads: [
        (street: "西路", axis: NorthSouth, at: -50.0, width: 12.0, from: -100.0, to: 100.0, kind: Asphalt),
        (street: "東路", axis: NorthSouth, at: 50.0, width: 20.0, from: -100.0, to: 100.0, kind: Asphalt),
        (street: "北街", axis: EastWest, at: -50.0, width: 12.0, from: -100.0, to: 100.0, kind: Asphalt),
        (street: "南街", axis: EastWest, at: 50.0, width: 16.0, from: -100.0, to: 100.0, kind: Asphalt),
        (street: "中街", axis: EastWest, at: 0.0, width: 10.0, from: -44.0, to: -5.0, kind: Pedestrian),
        (street: "中街", axis: EastWest, at: 0.0, width: 10.0, from: 5.0, to: 40.0, kind: Pedestrian),
        (street: "短街", axis: NorthSouth, at: 0.0, width: 10.0, from: -44.0, to: 5.0, kind: Pedestrian),
    ],
    signal_junctions: [
        ("西路", "北街"),
        ("東路", "南街"),
    ],
    landmarks: [
        (name: "大樓", rect: (min_x: 10.0, max_x: 34.0, min_z: 10.0, max_z: 30.0), levels: Some(4)),
        (name: "貼路樓", rect: (min_x: -43.0, max_x: -20.0, min_z: 4.0, max_z: 20.0), levels: Some(2)),
        (name: "廟", rect: (min_x: 10.0, max_x: 20.0, min_z: -30.0, max_z: -15.0), levels: None),
        (name: "公園", rect: (min_x: -40.0, max_x: -10.0, min_z: -40.0, max_z: -10.0), levels: None),
    ],
    buildings: [
        (id: "w1", rect: (min_x: 60.0, max_x: 78.0, min_z: -40.0, max_z: -28.0), levels: Some(5)),
        (id: "w2", rect: (min_x: 62.0, max_x: 70.0, min_z: 10.0, max_z: 24.0), levels: None),
    ],
)"#;

/// 測試地圖的自創內容
pub(super) const TEST_OWN: &str = r#"(
    spawn: (0.0, 0.0),
    npc_routes: [
        (name: "環", corners: [
            (ns: "西路", ns_lane: 1.0, ew: "北街", ew_lane: 1.0),
            (ns: "東路", ns_lane: -1.0, ew: "北街", ew_lane: 1.0),
            (ns: "東路", ns_lane: -1.0, ew: "南街", ew_lane: -1.0),
            (ns: "西路", ns_lane: 1.0, ew: "南街", ew_lane: -1.0),
        ]),
    ],
    landmarks: [
        (footprint: "大樓", name: "測試大樓"),
        (footprint: "貼路樓", name: "貼路樓"),
        (footprint: "廟", name: "小廟", floors: Some(2), facing: Some(South)),
    ],
)"#;

pub(super) fn test_osm() -> OsmFile {
    bevy::asset::ron::from_str(TEST_OSM).expect("測試資料要能解析")
}

pub(super) fn test_own() -> MapFile {
    bevy::asset::ron::from_str(TEST_OWN).expect("測試資料要能解析")
}

/// 測試地圖解析後的結果
pub(super) fn test_layout() -> MapLayout {
    MapLayout::from_files(&test_osm(), &test_own()).expect("測試地圖要通過檢查")
}

/// 所有錯誤訊息；解析成功時是空的
pub(super) fn errors_of(osm: &OsmFile, own: &MapFile) -> Vec<String> {
    MapLayout::from_files(osm, own)
        .err()
        .unwrap_or_default()
        .into_iter()
        .map(|e| e.0)
        .collect()
}

pub(super) fn assert_error(osm: &OsmFile, own: &MapFile, needle: &str) {
    let errors = errors_of(osm, own);
    assert!(
        errors.iter().any(|e| e.contains(needle)),
        "預期有含「{needle}」的錯誤，實際：{errors:?}"
    );
}

/// 改了 OSM 那一份之後要有含 needle 的錯誤
pub(super) fn assert_osm_error(change: impl FnOnce(&mut OsmFile), needle: &str) {
    let mut osm = test_osm();
    change(&mut osm);
    assert_error(&osm, &test_own(), needle);
}

/// 改了自創內容那一份之後要有含 needle 的錯誤
fn assert_own_error(change: impl FnOnce(&mut MapFile), needle: &str) {
    let mut own = test_own();
    change(&mut own);
    assert_error(&test_osm(), &own, needle);
}

fn pair(a: &str, b: &str) -> (String, String) {
    (a.to_string(), b.to_string())
}

// ============================================================================
// 讀檔
// ============================================================================

#[test]
fn test_map_loads() {
    assert_eq!(errors_of(&test_osm(), &test_own()), Vec::<String>::new());
}

#[test]
fn bounds_and_spawn_come_from_the_files() {
    let layout = test_layout();
    let b = &layout.bounds;
    assert_eq!(
        (b.min_x, b.max_x, b.min_z, b.max_z),
        (-100.0, 100.0, -100.0, 100.0)
    );
    assert_eq!(layout.spawn, Vec2::new(0.0, 0.0));
}

#[test]
fn reports_which_file_has_the_syntax_error() {
    let errors = load_map("(", TEST_OWN).unwrap_err();
    assert!(
        errors[0].0.contains("ximending_osm.ron 格式錯誤"),
        "{errors:?}"
    );
    let errors = load_map(TEST_OSM, "(").unwrap_err();
    assert!(errors[0].0.contains("ximending.ron 格式錯誤"), "{errors:?}");
}

#[test]
fn rejects_unknown_fields_in_either_file() {
    // 多寫或拼錯的欄位要報錯，不能默默忽略
    let osm = TEST_OSM.replacen("bounds:", "bounsd: 1.0,\n    bounds:", 1);
    let errors = load_map(&osm, TEST_OWN).unwrap_err();
    assert!(errors[0].0.contains("bounsd"), "{errors:?}");
    let own = TEST_OWN.replacen("spawn:", "spwan: (0.0, 0.0),\n    spawn:", 1);
    let errors = load_map(TEST_OSM, &own).unwrap_err();
    assert!(errors[0].0.contains("spwan"), "{errors:?}");
}

#[test]
fn rejects_unknown_field_in_segment_and_landmark() {
    let osm = TEST_OSM.replacen(
        "(street: \"西路\", axis:",
        "(street: \"西路\", lenght: 1.0, axis:",
        1,
    );
    let errors = load_map(&osm, TEST_OWN).unwrap_err();
    assert!(errors[0].0.contains("lenght"), "{errors:?}");
    let own = TEST_OWN.replacen(
        "(footprint: \"大樓\",",
        "(footprint: \"大樓\", hieght: 3,",
        1,
    );
    let errors = load_map(TEST_OSM, &own).unwrap_err();
    assert!(errors[0].0.contains("hieght"), "{errors:?}");
}

#[test]
fn world_plugin_installs_map_layout() {
    // 遊戲本體靠 WorldPlugin 插入地圖；所有外掛的 build() 都在第一次 update 前跑完
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, AssetPlugin::default()))
        .init_asset::<Image>()
        .add_plugins(WorldPlugin);
    assert!(app.world().contains_resource::<MapLayout>());
    assert!(app.world().contains_resource::<MapBounds>());
}

// ============================================================================
// 邊界、出生點
// ============================================================================

#[test]
fn rejects_inverted_bounds() {
    assert_osm_error(|osm| osm.bounds.min_x = 200.0, "邊界：min 必須小於 max");
}

#[test]
fn rejects_spawn_outside_bounds() {
    assert_own_error(|own| own.spawn = (500.0, 0.0), "出生點 (500, 0) 在邊界外");
}

#[test]
fn inverted_bounds_do_not_cascade_into_segment_errors() {
    // 邊界本身錯了就不再拿它檢查路段，免得列出一串其實沒錯的路段
    let mut osm = test_osm();
    osm.bounds.min_x = 200.0;
    let errors = errors_of(&osm, &test_own());
    assert_eq!(errors.len(), 1, "{errors:?}");
}

// ============================================================================
// 路段
// ============================================================================

#[test]
fn streets_merge_segments_of_same_name() {
    let layout = test_layout();
    assert_eq!(layout.segments.len(), 7);
    assert_eq!(layout.streets().len(), 6);
    assert_eq!(
        *layout.street("中街"),
        Street {
            name: "中街".to_string(),
            axis: RoadAxis::EastWest,
            at: 0.0,
            width: 10.0
        }
    );
    assert_eq!(layout.at("東路"), 50.0);
}

#[test]
#[should_panic(expected = "地圖沒有「中衔」這條路")]
fn street_lookup_panics_on_unknown_name() {
    test_layout().street("中衔");
}

#[test]
fn rejects_segment_whose_start_is_not_before_end() {
    assert_osm_error(
        |osm| osm.roads[6].from = 50.0,
        "路段 #6（短街）：起點 50 必須小於終點 5",
    );
}

#[test]
fn rejects_segment_without_width() {
    assert_osm_error(
        |osm| osm.roads[0].width = 0.0,
        "路段 #0（西路）：寬度必須大於 0",
    );
}

#[test]
fn rejects_street_outside_bounds() {
    assert_osm_error(
        |osm| osm.roads[0].at = 150.0,
        "路段 #0（西路）：位置 150 在邊界外",
    );
}

#[test]
fn east_west_street_is_checked_against_z_bounds() {
    // X 範圍比 Z 範圍寬的地圖：150 在 X 範圍內、Z 範圍外，東西向的路要用 Z 邊界檢查
    let mut osm = test_osm();
    osm.bounds.max_x = 200.0;
    osm.roads[2].at = 150.0;
    assert_error(&osm, &test_own(), "路段 #2（北街）：位置 150 在邊界外");
}

#[test]
fn street_on_the_boundary_is_allowed() {
    let mut osm = test_osm();
    osm.roads[1].at = 100.0;
    let errors = errors_of(&osm, &test_own());
    assert!(!errors.iter().any(|e| e.contains("在邊界外")), "{errors:?}");
}

#[test]
fn rejects_segments_of_same_street_that_disagree() {
    // Street 只記一個方向、位置、寬度，所以同名路段三者都要一致
    let needle = "路段 #5（中街）：和同名路段的方向、位置或寬度不一致";
    assert_osm_error(|osm| osm.roads[5].at = 1.0, needle);
    assert_osm_error(|osm| osm.roads[5].width = 8.0, needle);
    assert_osm_error(|osm| osm.roads[5].axis = RoadAxis::NorthSouth, needle);
}

#[test]
fn same_street_is_compared_with_its_first_segment() {
    // 第三段和第一段一致時不該被報，只報真正不一致的那段
    let mut osm = test_osm();
    let mut third = osm.roads[4].clone();
    third.from = 61.0;
    third.to = 70.0;
    osm.roads.push(third);
    osm.roads[5].at = 1.0;
    let errors = errors_of(&osm, &test_own());
    assert!(errors.iter().any(|e| e.contains("路段 #5")), "{errors:?}");
    assert!(!errors.iter().any(|e| e.contains("路段 #7")), "{errors:?}");
}

#[test]
fn rejects_asphalt_narrower_than_both_sidewalks() {
    // 柏油路扣掉兩側各 4 m 人行道後車道寬會變負的
    assert_osm_error(
        |osm| osm.roads[2].width = 6.0,
        "路段 #2（北街）：柏油路寬 6 要大於兩側人行道 8",
    );
}

// ============================================================================
// 行人範圍、人行道
// ============================================================================

#[test]
fn pedestrian_area_is_map_bounds() {
    assert_eq!(
        test_layout().pedestrian_area(),
        Rect::new(-100.0, -100.0, 100.0, 100.0)
    );
}

#[test]
fn flee_area_is_5m_inside_map_bounds() {
    assert_eq!(
        test_layout().flee_area(),
        Rect::new(-95.0, -95.0, 95.0, 95.0)
    );
}

#[test]
fn north_sidewalk_is_2m_inside_the_north_edge() {
    // 南街中線 50、寬 16：北緣 42，人行道寬 4，中線在 44
    assert_eq!(test_layout().north_sidewalk_z("南街"), 44.0);
}

// ============================================================================
// 路口、號誌、斑馬線
// ============================================================================

#[test]
fn signals_resolve_to_junctions() {
    let layout = test_layout();
    assert_eq!(layout.signals.len(), 2);
    assert_eq!(
        layout.signals[1],
        Junction {
            center: Vec3::new(50.0, 0.0, 50.0),
            ns_width: 20.0,
            ew_width: 16.0,
            arms: [true; 4],
        }
    );
}

#[test]
fn junction_has_both_streets_on_their_own_axes_in_either_order() {
    let expected = Junction {
        center: Vec3::new(-50.0, 0.0, 50.0),
        ns_width: 12.0,
        ew_width: 16.0,
        arms: [true; 4],
    };
    let layout = test_layout();
    assert_eq!(layout.junction("西路", "南街"), Ok(expected));
    assert_eq!(layout.junction("南街", "西路"), Ok(expected));
}

#[test]
fn rejects_signal_with_unknown_street() {
    assert_osm_error(
        |osm| osm.signal_junctions.push(pair("西路", "沒有街")),
        "號誌 #2（西路×沒有街）：沒有「沒有街」這條路",
    );
}

#[test]
fn rejects_signal_with_parallel_streets() {
    assert_osm_error(
        |osm| osm.signal_junctions.push(pair("西路", "東路")),
        "號誌 #2（西路×東路）：「西路」和「東路」不是一南北、一東西",
    );
}

#[test]
fn rejects_duplicate_signal_junction() {
    // 順序對調也是同一個路口；重複的話會多蓋一組燈
    assert_osm_error(
        |osm| osm.signal_junctions.push(pair("北街", "西路")),
        "號誌 #2（北街×西路）：和 #0 是同一個路口",
    );
}

#[test]
fn junction_accepts_exact_half_width_and_rejects_beyond() {
    // 短街北端 −44 加北街半寬 6 剛好到北街中線 −50：通過
    assert!(test_layout().junction("短街", "北街").is_ok());
    // 北端退到 −43.9，差 0.1 m（超過 0.01 m 的浮點容差）：報錯
    assert_osm_error(
        |osm| {
            osm.roads[6].from = -43.9;
            osm.signal_junctions.push(pair("短街", "北街"));
        },
        "號誌 #2（短街×北街）：「短街」和「北街」沒有交會",
    );
}

#[test]
fn junction_slack_is_the_other_streets_half_width() {
    // 中街西段停在 X −5：等於短街的半寬（通過）
    assert!(test_layout().junction("短街", "中街").is_ok());
    // 短街改窄成 8（半寬 4）之後，同一個端點就搆不到了
    let mut osm = test_osm();
    osm.roads[6].width = 8.0;
    osm.roads[5].from = 20.0;
    let layout = MapLayout::from_files(&osm, &test_own()).unwrap();
    assert_eq!(
        layout.junction("短街", "中街"),
        Err("「短街」和「中街」沒有交會".to_string())
    );
}

#[test]
fn segment_reaches_tolerates_float_error_at_the_curb() {
    // OSM 那種小數：實數上剛好碰到路緣，f32 下差 1 ulp，要靠 0.01 m 的容差
    assert!(segment_reaches(0.15, 30.0, -8.0, 16.3 / 2.0));
    assert!(segment_reaches(-100.0, -64.05, -60.0, 8.1 / 2.0));
}

#[test]
fn junction_arms_follow_the_road_network() {
    let layout = test_layout();
    let arms = |a: &str, b: &str| layout.junction(a, b).unwrap().arms;
    // 北、南、西、東：那一側有沒有路伸出交會路的路緣
    assert_eq!(arms("西路", "北街"), [true, true, true, true]);
    assert_eq!(arms("短街", "中街"), [true, false, true, true]);
    assert_eq!(arms("短街", "北街"), [false, true, true, true]);
    assert_eq!(arms("西路", "中街"), [true, true, false, true]);
    assert_eq!(arms("東路", "中街"), [true, true, true, false]);
}

#[test]
fn junction_arm_ignores_float_overshoot_at_the_far_curb() {
    // 路段剛好停在交會路的遠側路緣：多出 0.005 m 的浮點誤差不算那一側有路（容差 0.01 m），四個方向各一例
    let cases: [(usize, f32, bool, (&str, &str), [bool; 4]); 4] = [
        // 短街北端伸到北街北側路緣 −56 再多一點
        (
            6,
            -56.005,
            true,
            ("短街", "北街"),
            [false, true, true, true],
        ),
        // 短街南端停在中街南側路緣 5 再多一點
        (6, 5.005, false, ("短街", "中街"), [true, false, true, true]),
        // 中街西段西端伸到西路西側路緣 −56 再多一點
        (
            4,
            -56.005,
            true,
            ("西路", "中街"),
            [true, true, false, true],
        ),
        // 中街東段東端伸到東路東側路緣 60 再多一點
        (
            5,
            60.005,
            false,
            ("東路", "中街"),
            [true, true, true, false],
        ),
    ];
    for (road, value, is_from, (a, b), expected) in cases {
        let mut osm = test_osm();
        if is_from {
            osm.roads[road].from = value;
        } else {
            osm.roads[road].to = value;
        }
        let layout = MapLayout::from_files(&osm, &test_own()).unwrap();
        assert_eq!(layout.junction(a, b).unwrap().arms, expected, "{a}×{b}");
    }
}

#[test]
fn junction_arm_needs_a_segment_that_reaches_the_junction() {
    // 中街東段改從 X 20 起：短街東側路緣（X 5）到 20 之間沒有路，遠處那一段不算東邊有路
    let mut osm = test_osm();
    osm.roads[5].from = 20.0;
    let layout = MapLayout::from_files(&osm, &test_own()).unwrap();
    let j = layout.junction("短街", "中街").unwrap();
    assert_eq!(j.arms, [true, false, true, false]);
    assert_eq!(zebra_crossings(&j, 0.06).len(), 2);
}

#[test]
fn zebra_crossings_sit_2_5m_outside_the_junction() {
    // X、Z 都不是 0，寬度也不同：中心與兩條路寬各自對到正確的軸
    let j = Junction {
        center: Vec3::new(-55.0, 0.0, 50.0),
        ns_width: 12.0,
        ew_width: 16.0,
        arms: [true; 4],
    };
    assert_eq!(
        zebra_crossings(&j, 0.06),
        vec![
            (Vec3::new(-55.0, 0.06, 39.5), 12.0, true),
            (Vec3::new(-55.0, 0.06, 60.5), 12.0, true),
            (Vec3::new(-63.5, 0.06, 50.0), 16.0, false),
            (Vec3::new(-46.5, 0.06, 50.0), 16.0, false),
        ]
    );
}

#[test]
fn zebra_crossings_skip_sides_without_a_road() {
    // T 字路口：短街×中街南邊沒有短街，只畫北、西、東
    let j = test_layout().junction("短街", "中街").unwrap();
    let crossings = zebra_crossings(&j, 0.06);
    assert_eq!(crossings.len(), 3);
    assert!(crossings.iter().all(|(c, _, _)| c.z < 6.0), "{crossings:?}");
}

// ============================================================================
// NPC 車路線
// ============================================================================

#[test]
fn lane_offset_is_quarter_of_driving_width() {
    assert_eq!(lane_offset(16.0), 2.0);
    assert_eq!(lane_offset(12.0), 1.0);
    assert_eq!(lane_offset(40.0), 8.0);
    assert_eq!(lane_offset(6.0), 0.0); // 比兩側人行道還窄
}

#[test]
fn routes_resolve_lane_points() {
    // 車道偏移：西路、北街 1，東路 3，南街 2；係數的正負各自套到自己的軸
    assert_eq!(
        test_layout().route("環").points,
        [
            Vec3::new(-49.0, 0.0, -49.0),
            Vec3::new(47.0, 0.0, -49.0),
            Vec3::new(47.0, 0.0, 48.0),
            Vec3::new(-49.0, 0.0, 48.0),
        ]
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
    // ns 欄位填了東西向的路：車道係數會套到錯的軸，要報方向不對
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

// ============================================================================
// 地標
// ============================================================================

#[test]
fn landmark_becomes_a_building_on_its_footprint() {
    // 大樓：X 10〜34、Z 10〜30，4 層 × 3.5 m
    let layout = test_layout();
    let b = layout.building("測試大樓");
    assert_eq!(b.pos, Vec3::new(22.0, 7.0, 20.0));
    assert_eq!(b.size, Vec3::new(24.0, 14.0, 20.0));
    assert_eq!(layout.buildings.len(), 3);
}

#[test]
fn landmark_is_clipped_where_its_footprint_reaches_into_a_road() {
    // 貼路樓的輪廓伸進中街 1 m（Z 4〜5）：裁到中街南緣 Z 5，其餘不動
    let layout = test_layout();
    assert_eq!(
        layout.building("貼路樓").rect(),
        Rect::new(-43.0, 5.0, -20.0, 20.0)
    );
    assert_eq!(
        layout.footprint("貼路樓"),
        Rect::new(-43.0, 5.0, -20.0, 20.0)
    );
}

#[test]
fn footprints_that_are_not_built_are_still_available() {
    let layout = test_layout();
    assert_eq!(
        layout.footprint("公園"),
        Rect::new(-40.0, -40.0, -10.0, -10.0)
    );
    assert!(layout.buildings.iter().all(|b| b.name != "公園"));
}

#[test]
#[should_panic(expected = "地圖沒有「遊樂園」這個輪廓")]
fn footprint_lookup_panics_on_unknown_name() {
    test_layout().footprint("遊樂園");
}

#[test]
#[should_panic(expected = "地圖沒有「不存在大樓」這棟建築")]
fn building_lookup_panics_on_unknown_name() {
    test_layout().building("不存在大樓");
}

#[test]
fn landmark_floors_come_from_the_footprint_or_the_landmark_but_not_both() {
    // 廟的輪廓沒標樓層，自己給 2 層
    assert_eq!(test_layout().building("小廟").size.y, 7.0);
    assert_own_error(
        |own| own.landmarks[2].floors = None,
        "地標 #2（小廟）：輪廓沒標樓層，要給 floors",
    );
    assert_own_error(
        |own| own.landmarks[0].floors = Some(9),
        "地標 #0（測試大樓）：輪廓已經標了 4 層，不能再給 floors",
    );
    assert_own_error(
        |own| own.landmarks[2].floors = Some(0),
        "地標 #2（小廟）：樓層數要大於 0",
    );
}

#[test]
fn rejects_landmark_with_unknown_footprint() {
    assert_own_error(
        |own| own.landmarks[0].footprint = "摩天樓".to_string(),
        "地標 #0（測試大樓）：沒有「摩天樓」這個輪廓",
    );
}

#[test]
fn rejects_landmark_that_a_road_cuts_down_to_nothing() {
    // 整個輪廓都在西路的路面上
    assert_osm_error(
        |osm| {
            osm.landmarks[0].rect = RectSpec {
                min_x: -55.0,
                max_x: -45.0,
                min_z: 60.0,
                max_z: 80.0,
            };
        },
        "地標 #0（測試大樓）：裁掉壓到路的部分後只剩",
    );
}

#[test]
fn rejects_landmark_left_too_thin_after_clipping() {
    // 伸進中街之後只剩 2 m 深（不到 3 m）
    assert_osm_error(
        |osm| osm.landmarks[1].rect.max_z = 7.0,
        "地標 #1（貼路樓）：裁掉壓到路的部分後只剩 23.0 × 2.0 m",
    );
}

#[test]
fn rejects_landmark_outside_bounds() {
    // 往南超出（輪廓的 max 那一角在界外）
    assert_osm_error(
        |osm| osm.landmarks[0].rect.max_z = 120.0,
        "地標 #0（測試大樓）：超出邊界",
    );
    // 往西超出（輪廓的 min 那一角在界外）；這塊地不壓到任何路
    assert_osm_error(
        |osm| {
            osm.landmarks[2].rect = RectSpec {
                min_x: -110.0,
                max_x: -95.0,
                min_z: -30.0,
                max_z: -15.0,
            };
        },
        "地標 #2（小廟）：超出邊界",
    );
}

#[test]
fn rejects_landmarks_that_overlap() {
    // 兩棟建築重疊要在讀檔時報錯並指出是哪兩棟，不能其中一棟無聲無息地消失
    assert_osm_error(
        |osm| {
            osm.landmarks[2].rect = RectSpec {
                min_x: 30.0,
                max_x: 38.0,
                min_z: 25.0,
                max_z: 35.0,
            };
        },
        "地標 #2（小廟）：和 #0（測試大樓）重疊",
    );
}

#[test]
fn landmarks_that_only_touch_do_not_overlap() {
    let mut osm = test_osm();
    osm.landmarks[2].rect = RectSpec {
        min_x: 34.0,
        max_x: 39.0,
        min_z: 10.0,
        max_z: 30.0,
    };
    assert_eq!(errors_of(&osm, &test_own()), Vec::<String>::new());
}

#[test]
fn rejects_two_landmarks_with_the_same_name() {
    assert_own_error(
        |own| own.landmarks[2].name = "測試大樓".to_string(),
        "地標 #2（測試大樓）：和 #0 同名",
    );
}

#[test]
fn rejects_duplicate_or_improper_footprints() {
    assert_osm_error(
        |osm| osm.landmarks[3].name = "大樓".to_string(),
        "輪廓 #3（大樓）：和 #0 同名",
    );
    assert_osm_error(
        |osm| osm.landmarks[3].rect.max_x = -50.0,
        "輪廓 #3（公園）：min 必須小於 max",
    );
}

#[test]
fn landmark_faces_the_street_unless_told_otherwise() {
    let layout = test_layout();
    // 貼路樓：北面貼中街（徒步街）、西面離西路 1 m（車行道）——車行道優先
    assert_eq!(layout.building("貼路樓").facing, Side::West);
    // 小廟自己指定朝南
    assert_eq!(layout.building("小廟").facing, Side::South);
}
