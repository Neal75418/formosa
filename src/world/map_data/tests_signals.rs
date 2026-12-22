//! 號誌點的讀檔與檢查：行人穿越號誌（車行道×徒步街）、路段中間的行人穿越號誌（用小的測試地圖）

use bevy::prelude::*;

use super::tests::{assert_osm_error, errors_of, test_osm, test_own};
use super::*;

fn pair(a: &str, b: &str) -> (String, String) {
    (a.to_string(), b.to_string())
}

fn midblock(street: &str, at: f32) -> MidblockSignalSpec {
    MidblockSignalSpec {
        street: street.to_string(),
        at,
    }
}

/// 測試地圖加一條東西向的徒步街「西巷」（Z 80、寬 8），從 X −100 橫過西路（路緣 −56、−44）到 −30
fn with_west_lane(osm: &mut OsmFile) {
    osm.roads.push(RoadSegmentSpec {
        street: "西巷".to_string(),
        axis: RoadAxis::EastWest,
        at: 80.0,
        width: 8.0,
        from: -100.0,
        to: -30.0,
        kind: RoadKind::Pedestrian,
        oneway: None,
    });
}

/// 測試地圖加一條南北向的徒步街：中線 X 30、寬 8，Z 從 from 到 to
fn with_north_lane(osm: &mut OsmFile, name: &str, from: f32, to: f32) {
    osm.roads.push(RoadSegmentSpec {
        street: name.to_string(),
        axis: RoadAxis::NorthSouth,
        at: 30.0,
        width: 8.0,
        from,
        to,
        kind: RoadKind::Pedestrian,
        oneway: None,
    });
}

fn layout_of(osm: &OsmFile) -> MapLayout {
    MapLayout::from_files(osm, &test_own()).unwrap_or_else(|e| panic!("{e:?}"))
}

// ============================================================================
// 行人穿越號誌（車行道×徒步街）
// ============================================================================

#[test]
fn crossing_signal_resolves_to_the_junction_of_a_road_and_a_pedestrian_street() {
    let mut osm = test_osm();
    with_west_lane(&mut osm);
    // 順序不拘：先寫徒步街也可以
    osm.crossing_signals.push(pair("西巷", "西路"));
    let layout = layout_of(&osm);
    assert_eq!(
        layout.crossing_signals,
        [CrossingSignal {
            junction: Junction {
                center: Vec3::new(-50.0, 0.0, 80.0),
                ns_width: 12.0,
                ew_width: 8.0,
                arms: [true; 4],
            },
            carriageway: RoadAxis::NorthSouth,
        }]
    );
    // 路口號誌照舊
    assert_eq!(layout.signals.len(), 2);
}

#[test]
fn crossing_signal_of_a_north_south_pedestrian_street_crosses_an_east_west_road() {
    // 北巷（X 26～34）從 Z −70 到 −30，在北街（路緣 Z −56、−44）兩側都是徒步街
    let mut osm = test_osm();
    with_north_lane(&mut osm, "北巷", -70.0, -30.0);
    osm.crossing_signals.push(pair("北巷", "北街"));
    assert_eq!(
        layout_of(&osm).crossing_signals,
        [CrossingSignal {
            junction: Junction {
                center: Vec3::new(30.0, 0.0, -50.0),
                ns_width: 8.0,
                ew_width: 12.0,
                arms: [true; 4],
            },
            carriageway: RoadAxis::EastWest,
        }]
    );
}

#[test]
fn rejects_crossing_signal_of_two_pedestrian_streets_naming_the_east_west_one() {
    // 南巷（X 26～34、Z −10～8）在中街兩側都是徒步街，中街在南巷兩側也都是：輪到東西向的中街當車行道，它沒有
    assert_osm_error(
        |osm| {
            with_north_lane(osm, "南巷", -10.0, 8.0);
            osm.crossing_signals.push(pair("南巷", "中街"));
        },
        "行人穿越號誌 #0（南巷×中街）：「中街」在這個路口沒有車行段",
    );
}

#[test]
fn rejects_crossing_signal_with_unknown_street() {
    assert_osm_error(
        |osm| osm.crossing_signals.push(pair("西路", "沒有街")),
        "行人穿越號誌 #0（西路×沒有街）：沒有「沒有街」這條路",
    );
}

#[test]
fn rejects_crossing_signal_between_two_roads() {
    // 西路、南街都是車行道（這個路口沒有路口號誌）：這是路口，不是行人穿越
    assert_osm_error(
        |osm| osm.crossing_signals.push(pair("西路", "南街")),
        "行人穿越號誌 #0（西路×南街）：沒有一條路在這個路口兩側都是徒步街",
    );
}

#[test]
fn rejects_crossing_signal_where_the_pedestrian_street_is_on_one_side_only() {
    // 中街只在西路的東側（西端停在西路東緣 −44）
    assert_osm_error(
        |osm| osm.crossing_signals.push(pair("西路", "中街")),
        "行人穿越號誌 #0（西路×中街）：沒有一條路在這個路口兩側都是徒步街",
    );
}

#[test]
fn rejects_crossing_signal_where_one_side_is_a_road() {
    // 西巷在西路西側是車行道、東側是徒步街：兩側都有路，但不是兩側都是徒步街
    let mut osm = test_osm();
    with_west_lane(&mut osm);
    let lane = osm.roads.len() - 1;
    osm.roads[lane].from = -44.0;
    let mut west = osm.roads[lane].clone();
    (west.from, west.to, west.kind) = (-100.0, -56.0, RoadKind::Asphalt);
    osm.roads.push(west);
    osm.crossing_signals.push(pair("西路", "西巷"));
    let mut own = test_own();
    own.sections.push(SectionSpec {
        street: "西巷".to_string(),
        sidewalk: Some(1.0),
        bands: None,
    });
    let errors = errors_of(&osm, &own);
    assert_eq!(
        errors,
        ["行人穿越號誌 #0（西路×西巷）：沒有一條路在這個路口兩側都是徒步街"]
    );
}

#[test]
fn rejects_crossing_signal_without_a_carriageway() {
    // 中街在短街兩側都是徒步街，但短街也是徒步街：沒有車要停
    assert_osm_error(
        |osm| osm.crossing_signals.push(pair("短街", "中街")),
        "行人穿越號誌 #0（短街×中街）：「短街」在這個路口沒有車行段",
    );
}

#[test]
fn rejects_crossing_signal_at_a_signal_junction() {
    assert_osm_error(
        |osm| {
            with_west_lane(osm);
            osm.signal_junctions.push(pair("西路", "西巷"));
            osm.crossing_signals.push(pair("西巷", "西路"));
        },
        "行人穿越號誌 #0（西巷×西路）：和號誌 #2 是同一個路口",
    );
}

#[test]
fn rejects_duplicate_crossing_signal() {
    assert_osm_error(
        |osm| {
            with_west_lane(osm);
            osm.crossing_signals.push(pair("西路", "西巷"));
            osm.crossing_signals.push(pair("西巷", "西路"));
        },
        "行人穿越號誌 #1（西巷×西路）：和 #0 是同一個路口",
    );
}

// ============================================================================
// 路段中間的行人穿越號誌
// ============================================================================

#[test]
fn midblock_signal_resolves_to_its_segment() {
    let mut osm = test_osm();
    osm.midblock_signals.push(midblock("北街", 20.0));
    let layout = layout_of(&osm);
    assert_eq!(
        layout.midblock_signals,
        [MidblockSignal {
            segment: 2,
            at: 20.0
        }]
    );
}

#[test]
fn rejects_midblock_signal_with_unknown_street() {
    assert_osm_error(
        |osm| osm.midblock_signals.push(midblock("沒有街", 20.0)),
        "路段中間號誌 #0（沒有街 20）：沒有「沒有街」這條路",
    );
}

#[test]
fn midblock_span_is_the_zebra_and_both_stop_lines() {
    // 斑馬線深 5、停止線離斑馬線外緣 1 m、寬 0.4 m：中心前後各 3.9 m
    assert!((MIDBLOCK_HALF_SPAN - 3.9).abs() < 1e-6);
}

#[test]
fn midblock_signal_must_keep_clear_of_junction_boxes() {
    // 西路的路口方塊是 X −56～−44。中心在 −40 時範圍到 −43.9：通過
    let mut osm = test_osm();
    osm.midblock_signals.push(midblock("北街", -40.0));
    assert_eq!(errors_of(&osm, &test_own()), Vec::<String>::new());
    // 中心在 −40.2 時範圍到 −44.1，伸進路口方塊
    assert_osm_error(
        |osm| osm.midblock_signals.push(midblock("北街", -40.2)),
        "路段中間號誌 #0（北街 -40.2）：斑馬線與兩側停止線（-44.1～-36.3）碰到「西路」的路口",
    );
    // 徒步街的路口也算：短街從北街南緣接進來（X −5～5）
    assert_osm_error(
        |osm| osm.midblock_signals.push(midblock("北街", 3.0)),
        "碰到「短街」的路口",
    );
    // 短街沒有接到南街：南街同一個位置不算路口
    let mut osm = test_osm();
    osm.midblock_signals.push(midblock("南街", 3.0));
    assert_eq!(errors_of(&osm, &test_own()), Vec::<String>::new());
}

#[test]
fn midblock_signal_touching_a_junction_box_within_the_tolerance_is_rejected() {
    // 範圍離路口方塊還差 0.005 m（比 0.01 m 的浮點容差小）也算碰到。西路方塊的東緣 −44、東路方塊的西緣 40
    for at in [-40.095, 36.095] {
        let mut osm = test_osm();
        osm.midblock_signals.push(midblock("北街", at));
        let errors = errors_of(&osm, &test_own());
        assert!(
            errors.len() == 1 && errors[0].contains("的路口"),
            "中心在 {at}：{errors:?}"
        );
    }
}

#[test]
fn midblock_signal_must_stay_within_one_carriageway_segment() {
    // 範圍伸出路的兩頭（北街從 X −100 到 100）
    assert_osm_error(
        |osm| osm.midblock_signals.push(midblock("北街", 98.0)),
        "路段中間號誌 #0（北街 98）：斑馬線與兩側停止線（94.1～101.9）沒有整段落在同一段車行路段裡",
    );
    assert_osm_error(
        |osm| osm.midblock_signals.push(midblock("北街", -98.0)),
        "路段中間號誌 #0（北街 -98）：斑馬線與兩側停止線（-101.9～-94.1）沒有整段落在同一段車行路段裡",
    );
    // 跨過兩段車行段的接縫
    assert_osm_error(
        |osm| {
            osm.roads[2].to = 20.0;
            let mut east = osm.roads[2].clone();
            east.from = 20.0;
            east.to = 100.0;
            osm.roads.push(east);
            osm.midblock_signals.push(midblock("北街", 18.0));
        },
        "沒有整段落在同一段車行路段裡",
    );
    // 徒步街上不算車行段
    assert_osm_error(
        |osm| osm.midblock_signals.push(midblock("中街", 20.0)),
        "路段中間號誌 #0（中街 20）：斑馬線與兩側停止線（16.1～23.9）沒有整段落在同一段車行路段裡",
    );
}

#[test]
fn midblock_signal_reaching_a_segment_end_within_the_tolerance_is_accepted() {
    // 範圍超出北街的兩端（X ±100）0.005 m，在 0.01 m 的浮點容差內
    for at in [96.105, -96.105] {
        let mut osm = test_osm();
        osm.midblock_signals.push(midblock("北街", at));
        assert_eq!(
            errors_of(&osm, &test_own()),
            Vec::<String>::new(),
            "中心在 {at}"
        );
    }
}

#[test]
fn midblock_signal_ignores_parallel_streets() {
    // 東巷和南街平行（東西向）：中線 Z 30 剛好落在南街這個號誌的範圍（X 26.1～33.9）裡，
    // 它的 X 範圍也搆到南街的中線 Z 50，但它不是南街的路口
    let mut osm = test_osm();
    osm.roads.push(RoadSegmentSpec {
        street: "東巷".to_string(),
        axis: RoadAxis::EastWest,
        at: 30.0,
        width: 8.0,
        from: 40.0,
        to: 100.0,
        kind: RoadKind::Pedestrian,
        oneway: None,
    });
    osm.midblock_signals.push(midblock("南街", 30.0));
    assert_eq!(errors_of(&osm, &test_own()), Vec::<String>::new());
}

#[test]
fn rejects_overlapping_midblock_signals() {
    assert_osm_error(
        |osm| {
            osm.midblock_signals.push(midblock("北街", 20.0));
            osm.midblock_signals.push(midblock("北街", 27.0));
        },
        "路段中間號誌 #1（北街 27）：和 #0 重疊",
    );
    // 剛好相接（各自的範圍 16.1～23.9、23.9～31.7）不算重疊；疊進去 0.015 m 就算
    let mut osm = test_osm();
    osm.midblock_signals.push(midblock("北街", 20.0));
    osm.midblock_signals.push(midblock("北街", 27.8));
    assert_eq!(layout_of(&osm).midblock_signals.len(), 2);
    assert_osm_error(
        |osm| {
            osm.midblock_signals.push(midblock("北街", 20.0));
            osm.midblock_signals.push(midblock("北街", 27.785));
        },
        "和 #0 重疊",
    );
    // 不同條路同一個座標不算重疊
    let mut osm = test_osm();
    osm.midblock_signals.push(midblock("北街", 20.0));
    osm.midblock_signals.push(midblock("南街", 20.0));
    assert_eq!(layout_of(&osm).midblock_signals.len(), 2);
}
