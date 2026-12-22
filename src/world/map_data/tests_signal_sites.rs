//! 號誌點的幾何：有車開進來的方向、停止線、燈頭、全紅秒數（測試地圖逐一核對；真實資料看數量與規則）

use bevy::prelude::*;

use super::tests::{test_osm, test_own};
use super::*;

pub(super) fn pair(a: &str, b: &str) -> (String, String) {
    (a.to_string(), b.to_string())
}

pub(super) fn layout_of(osm: &OsmFile) -> MapLayout {
    MapLayout::from_files(osm, &test_own()).unwrap_or_else(|e| panic!("{e:?}"))
}

/// 中心在 (x, z) 的號誌點
pub(super) fn site_at(sites: &[SignalSite], x: f32, z: f32) -> &SignalSite {
    sites
        .iter()
        .find(|s| s.center.distance(Vec2::new(x, z)) < 1e-3)
        .unwrap_or_else(|| panic!("({x}, {z}) 沒有號誌點：{sites:?}"))
}

/// 往 heading 開的那一個方向
pub(super) fn approach(site: &SignalSite, heading: Side) -> &Approach {
    let found: Vec<&Approach> = site
        .approaches
        .iter()
        .filter(|a| a.heading == heading)
        .collect();
    assert_eq!(found.len(), 1, "往 {heading:?} 的方向：{site:?}");
    found[0]
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-4
}

fn assert_approach(a: &Approach, group: usize, stop_at: f32, spans: &[(f32, f32)], head: Vec2) {
    assert_eq!(a.group, group, "{a:?}");
    assert!(
        close(a.stop_at, stop_at),
        "停止線 {} ≠ {stop_at}：{a:?}",
        a.stop_at
    );
    assert_eq!(a.stop_spans.len(), spans.len(), "{a:?}");
    for ((lo, hi), (want_lo, want_hi)) in a.stop_spans.iter().zip(spans) {
        assert!(close(*lo, *want_lo) && close(*hi, *want_hi), "{a:?}");
    }
    assert!(
        a.head.distance(head) < 1e-4,
        "燈頭 {} ≠ {head}：{a:?}",
        a.head
    );
}

// ============================================================================
// 路口
// ============================================================================

#[test]
fn junction_has_an_approach_from_every_road_arm_with_its_stop_line_and_head() {
    // 西路（車行道 X −54～−46）×北街（車行道 Z −54～−46），兩條都雙向、四邊都有路
    let layout = layout_of(&test_osm());
    let sites = layout.signal_sites();
    let site = site_at(&sites, -50.0, -50.0);
    assert_eq!(site.kind, SignalKind::Junction);
    assert_eq!(site.approaches.len(), 4);
    // 往南：停止線上游邊在北街北側路緣外 6.4 m；橫跨西半邊（邊線外緣到雙黃線外緣）；
    // 燈頭在右手邊（西側）路緣外 0.5 m、過了北街南側路緣再 0.5 m
    assert_approach(
        approach(site, Side::South),
        0,
        -60.4,
        &[(-53.9, -50.25)],
        Vec2::new(-54.5, -45.5),
    );
    assert_approach(
        approach(site, Side::North),
        0,
        -39.6,
        &[(-49.75, -46.1)],
        Vec2::new(-45.5, -54.5),
    );
    // 東西向：北街南半邊往東、北半邊往西
    assert_approach(
        approach(site, Side::East),
        1,
        -60.4,
        &[(-49.75, -46.1)],
        Vec2::new(-45.5, -45.5),
    );
    assert_approach(
        approach(site, Side::West),
        1,
        -39.6,
        &[(-53.9, -50.25)],
        Vec2::new(-54.5, -54.5),
    );
}

#[test]
fn junction_all_red_clears_the_cross_carriageway_rounded_up_to_half_a_second() {
    // 全紅＝（6.4 m 加交會路車行道寬，再加車長 5 m）÷ 14 m/s，進位到 0.5 秒
    let layout = layout_of(&test_osm());
    let sites = layout.signal_sites();
    // 西路×北街：兩組都橫過 8 m 的車行道 → 19.4 ÷ 14 ≈ 1.39 → 1.5
    assert_eq!(site_at(&sites, -50.0, -50.0).all_red, [1.5, 1.5]);
    // 東路×南街：南北向橫過南街 8 m → 1.5；東西向橫過東路 12 m → 23.4 ÷ 14 ≈ 1.67 → 2
    assert_eq!(site_at(&sites, 50.0, 50.0).all_red, [1.5, 2.0]);
}

#[test]
fn all_red_is_at_least_one_second() {
    assert_eq!(all_red_for(0.0), 1.0);
    assert_eq!(all_red_for(6.4), 1.0);
    // 剛好整除不再進位
    assert_eq!(all_red_for(16.0), 1.5);
    assert_eq!(all_red_for(16.1), 2.0);
}

#[test]
fn one_way_road_has_one_approach_stopping_across_its_whole_carriageway() {
    // 西路改成單行往南：只有北邊開進來；停止線整塊車行道，兩側各留 0.1 m
    let mut osm = test_osm();
    osm.roads[0].oneway = Some(OneWay::Increasing);
    let layout = layout_of(&osm);
    let sites = layout.signal_sites();
    let site = site_at(&sites, -50.0, -50.0);
    let headings: Vec<Side> = site.approaches.iter().map(|a| a.heading).collect();
    assert_eq!(headings.len(), 3, "{headings:?}");
    assert!(!headings.contains(&Side::North));
    assert_approach(
        approach(site, Side::South),
        0,
        -60.4,
        &[(-53.9, -46.1)],
        Vec2::new(-54.5, -45.5),
    );
}

#[test]
fn pedestrian_arm_has_no_approach_and_its_facade_is_the_cross_curb() {
    // 短街（徒步街，X −5～5）從北邊接到北街：短街那一邊沒有車開進來；
    // 北街的車停在短街的立面線外 6.4 m，燈頭過了另一側立面線 0.5 m
    let mut osm = test_osm();
    osm.signal_junctions.push(pair("短街", "北街"));
    let layout = layout_of(&osm);
    let sites = layout.signal_sites();
    let site = site_at(&sites, 0.0, -50.0);
    assert_eq!(site.approaches.len(), 2);
    assert_approach(
        approach(site, Side::East),
        1,
        -11.4,
        &[(-49.75, -46.1)],
        Vec2::new(5.5, -45.5),
    );
    assert_approach(
        approach(site, Side::West),
        1,
        11.4,
        &[(-53.9, -50.25)],
        Vec2::new(-5.5, -54.5),
    );
    // 南北向那一組沒有車，全紅取最少的 1 秒
    assert_eq!(site.all_red[0], 1.0);
}

// ============================================================================
// 行人穿越號誌
// ============================================================================

#[test]
fn crossing_signal_cars_stop_before_the_pedestrian_street_mouth() {
    // 西巷（徒步街，Z 76～84）橫過西路：西路的車停在西巷立面線外 6.4 m
    let mut osm = test_osm();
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
    osm.crossing_signals.push(pair("西路", "西巷"));
    let layout = layout_of(&osm);
    let sites = layout.signal_sites();
    let site = site_at(&sites, -50.0, 80.0);
    assert_eq!(site.kind, SignalKind::Crossing);
    assert_eq!(site.approaches.len(), 2);
    assert_approach(
        approach(site, Side::South),
        0,
        69.6,
        &[(-53.9, -50.25)],
        Vec2::new(-54.5, 84.5),
    );
    assert_approach(
        approach(site, Side::North),
        0,
        90.4,
        &[(-49.75, -46.1)],
        Vec2::new(-45.5, 75.5),
    );
    // 車那一組清到遠側斑馬線的外緣：6.4＋街口 8＋斑馬線 5＝19.4，加車長 5 → 24.4 ÷ 14 ≈ 1.74 → 2；行人那一組 1 秒
    assert_eq!(site.all_red, [2.0, 1.0]);
}

#[test]
fn midblock_signal_has_an_approach_each_way_stopping_before_its_zebra() {
    // 北街 X 20：斑馬線 17.5～22.5，停止線上游邊在 ±3.9 m，燈頭過了遠側斑馬線外緣 0.5 m
    let mut osm = test_osm();
    osm.midblock_signals.push(MidblockSignalSpec {
        street: "北街".to_string(),
        at: 20.0,
    });
    let layout = layout_of(&osm);
    let sites = layout.signal_sites();
    let site = site_at(&sites, 20.0, -50.0);
    assert_eq!(site.kind, SignalKind::Midblock);
    assert_eq!(site.approaches.len(), 2);
    assert_approach(
        approach(site, Side::East),
        0,
        16.1,
        &[(-49.75, -46.1)],
        Vec2::new(23.0, -45.5),
    );
    assert_approach(
        approach(site, Side::West),
        0,
        23.9,
        &[(-53.9, -50.25)],
        Vec2::new(17.0, -54.5),
    );
    // 清到遠側斑馬線外緣只有 6.4 m，不到 1 秒，取 1 秒
    assert_eq!(site.all_red, [1.0, 1.0]);
}

// ============================================================================
// 燈頭避開路邊固定物
// ============================================================================

#[test]
fn head_moves_along_its_sidewalk_until_clear_of_every_fixture() {
    // 沒有碰到的不動
    assert_eq!(
        clear_of_fixtures(Vec2::ZERO, Vec2::X, &[Vec2::new(0.0, 1.0)], 1.0),
        Vec2::ZERO
    );
    // 橫向差 0.6：往前移到沿路差 0.8，剛好相隔 1 m
    let moved = clear_of_fixtures(Vec2::ZERO, Vec2::X, &[Vec2::new(0.5, 0.6)], 1.0);
    assert!(moved.distance(Vec2::new(1.3, 0.0)) < 1e-5, "{moved}");
    // 在後面的也算，只往前移到剛好相隔：後方 0.5、橫向 0.6 → 往前 0.3。
    // 移過去又碰到原本剛好相隔 1 m 的下一個（相隔 0.7），再往前移 1.7
    let moved = clear_of_fixtures(
        Vec2::ZERO,
        Vec2::NEG_Y,
        &[Vec2::new(0.0, -1.0), Vec2::new(0.6, 0.5)],
        1.0,
    );
    assert!(moved.distance(Vec2::new(0.0, -2.0)) < 1e-5, "{moved}");
}

#[test]
fn head_that_would_stand_by_a_lamppost_steps_past_it() {
    // 北街北側的路燈在 (12.5, −55)。路段中間號誌在 15.5 時，往西的燈頭本來在 (12.5, −54.5)，
    // 和路燈只差 0.5 m，往行車方向（西）移到剛好相隔 1 m：12.5 − √(1 − 0.5²)
    let mut osm = test_osm();
    osm.midblock_signals.push(MidblockSignalSpec {
        street: "北街".to_string(),
        at: 15.5,
    });
    let layout = layout_of(&osm);
    assert!(lamppost_points(&layout)
        .iter()
        .any(|p| p.pos.distance(Vec2::new(12.5, -55.0)) < 1e-4));
    let sites = layout.signal_sites();
    let west = approach(site_at(&sites, 15.5, -50.0), Side::West);
    let want = Vec2::new(12.5 - 0.75_f32.sqrt(), -54.5);
    assert!(
        west.head.distance(want) < 1e-4,
        "燈頭 {} ≠ {want}",
        west.head
    );
}

#[test]
fn head_at_the_end_of_a_road_steps_along_the_cross_street_sidewalk() {
    // 東路改成停在南街北側立面線（z 42）的 T 字支路，人行道 1 m（車行道 x 41～59）；南街人行道
    // 2 m（車行道 z 44～56）。往南的燈頭在南街南側的人行道上 (40.5, 56.5)，南街南側的路燈 (39.9, 57)
    // 離它 0.78 m。往前（南）推會推到立面線旁，要沿南街的人行道往西（右手邊、離開路口）移：
    // 40.5 − (0.6 + √(1 − 0.5²))
    let mut osm = test_osm();
    osm.roads[1].to = 42.0;
    osm.roads[3].from = -97.6;
    let layout = layout_with_sidewalks(&osm, 1.0);
    assert!(lamppost_points(&layout)
        .iter()
        .any(|p| p.pos.distance(Vec2::new(39.9, 57.0)) < 1e-4));
    let sites = layout.signal_sites();
    let site = site_at(&sites, 50.0, 50.0);
    // 南邊沒有東路：沒有往北開進來的車
    assert_eq!(site.approaches.len(), 3, "{site:?}");
    let south = approach(site, Side::South);
    let want = Vec2::new(40.5 - 0.6 - 0.75_f32.sqrt(), 56.5);
    assert!(
        south.head.distance(want) < 1e-4,
        "燈頭 {} ≠ {want}",
        south.head
    );
}

#[test]
fn fixture_step_follows_the_road_or_turns_right_along_the_cross_street() {
    // (行車方向, 過了號誌還有路時, 沒有路時)：右手邊——往北是東、往南是西、往西是北、往東是南
    let cases = [
        (Side::North, Vec2::new(0.0, -1.0), Vec2::new(1.0, 0.0)),
        (Side::South, Vec2::new(0.0, 1.0), Vec2::new(-1.0, 0.0)),
        (Side::West, Vec2::new(-1.0, 0.0), Vec2::new(0.0, -1.0)),
        (Side::East, Vec2::new(1.0, 0.0), Vec2::new(0.0, 1.0)),
    ];
    for (heading, goes_on, ends) in cases {
        assert_eq!(
            fixture_step(heading, true),
            goes_on,
            "往 {heading:?}、路繼續"
        );
        assert_eq!(fixture_step(heading, false), ends, "往 {heading:?}、路到底");
    }
}

/// osm 的路網，東路人行道 east_sidewalk、南街人行道 2 m（車行道 z 44～56）
fn layout_with_sidewalks(osm: &OsmFile, east_sidewalk: f32) -> MapLayout {
    let mut own = test_own();
    for section in &mut own.sections {
        match section.street.as_str() {
            "東路" => section.sidewalk = Some(east_sidewalk),
            "南街" => section.sidewalk = Some(2.0),
            _ => {}
        }
    }
    MapLayout::from_files(osm, &own).unwrap_or_else(|e| panic!("{e:?}"))
}

#[test]
fn head_on_a_through_road_steps_along_its_heading() {
    // 和上一條同一個路口，但東路往南繼續：往南的燈頭 (40.5, 56.5) 在東路西側的人行道上，
    // 碰到 (39.9, 57) 的路燈時沿東路往南移（沿路差 0.5、橫向差 0.6）：56.5 + 0.5 + √(1 − 0.6²)
    let mut osm = test_osm();
    osm.roads[3].from = -97.6;
    let layout = layout_with_sidewalks(&osm, 1.0);
    assert!(lamppost_points(&layout)
        .iter()
        .any(|p| p.pos.distance(Vec2::new(39.9, 57.0)) < 1e-4));
    let sites = layout.signal_sites();
    let south = approach(site_at(&sites, 50.0, 50.0), Side::South);
    let want = Vec2::new(40.5, 56.5 + 0.5 + 0.8);
    assert!(
        south.head.distance(want) < 1e-4,
        "燈頭 {} ≠ {want}",
        south.head
    );
}

#[test]
fn head_at_the_end_of_an_east_west_road_steps_south_along_the_cross_street() {
    // 南街改成停在東路西側立面線（x 40）的 T 字支路；東路人行道 2 m（車行道 x 42～58）、從 z −80.6 起，
    // 東側的路燈有一盞在 (59, 56.9)。往東的燈頭本來在東路東側的人行道上 (58.5, 56.5)，離路燈 0.64 m；
    // 南街到這裡就沒了，沿東路的人行道往南（往東開的右手邊）移（沿路差 0.4、橫向差 0.5）：
    // 56.5 + 0.4 + √(1 − 0.5²)
    let mut osm = test_osm();
    osm.roads[1].from = -80.6;
    osm.roads[3].to = 40.0;
    let layout = layout_with_sidewalks(&osm, 2.0);
    assert!(lamppost_points(&layout)
        .iter()
        .any(|p| p.pos.distance(Vec2::new(59.0, 56.9)) < 1e-4));
    let sites = layout.signal_sites();
    let site = site_at(&sites, 50.0, 50.0);
    // 東邊沒有南街：沒有往西開進來的車
    assert_eq!(site.approaches.len(), 3, "{site:?}");
    let east = approach(site, Side::East);
    let want = Vec2::new(58.5, 56.5 + 0.4 + 0.75_f32.sqrt());
    assert!(
        east.head.distance(want) < 1e-4,
        "燈頭 {} ≠ {want}",
        east.head
    );
}

// ============================================================================
// 真實的西門町
// ============================================================================

#[test]
fn ximending_has_39_signal_heads_one_per_approach() {
    // 14 個路口 35 個有車開進來的方向、兩個行人穿越各一個（昆明街往北、西寧南路往南）、
    // 成都路兩個路段中間的各一個（往西單行）
    let layout = ximending_layout();
    let sites = layout.signal_sites();
    let count = |kind: SignalKind| -> usize {
        sites
            .iter()
            .filter(|s| s.kind == kind)
            .map(|s| s.approaches.len())
            .sum()
    };
    assert_eq!(count(SignalKind::Junction), 35);
    assert_eq!(count(SignalKind::Crossing), 2);
    assert_eq!(count(SignalKind::Midblock), 2);
    // 康定路×武昌街：武昌街西段往西單行、東段是徒步街，東西向沒有車開進來
    let kangding_wuchang = site_at(&sites, -289.7, -82.2);
    assert!(kangding_wuchang
        .approaches
        .iter()
        .all(|a| matches!(a.heading, Side::North | Side::South)));
}

#[test]
fn zhonghua_road_stops_on_each_inbound_carriageway_and_takes_four_seconds_to_clear() {
    // 中華路×成都路：往北的車在東側兩塊車行道（105.05～114.8、118.3～124.8）各一段停止線
    let layout = ximending_layout();
    let sites = layout.signal_sites();
    let site = site_at(&sites, 102.8, 69.6);
    let north = approach(site, Side::North);
    assert_eq!(north.stop_spans.len(), 2, "{north:?}");
    assert!(close(north.stop_spans[0].0, 105.15) && close(north.stop_spans[1].1, 124.7));
    // 東西向的車橫過中華路（路緣到路緣 44 m）：(6.4 + 44 + 5) ÷ 14 ≈ 3.96 → 4 秒
    assert_eq!(site.all_red[1], 4.0);
}

/// 點落在哪幾段路的範圍裡，各是那段斷面上的哪一種
fn bands_under(layout: &MapLayout, p: Vec2) -> Vec<BandKind> {
    layout
        .segments
        .iter()
        .zip(&layout.sections)
        .filter_map(|(seg, section)| {
            let (along, across) = match seg.axis {
                RoadAxis::NorthSouth => (p.y, p.x),
                RoadAxis::EastWest => (p.x, p.y),
            };
            let on_segment =
                (seg.from..=seg.to).contains(&along) && (across - seg.at).abs() <= seg.width / 2.0;
            on_segment.then(|| {
                section
                    .bands
                    .iter()
                    .find(|b| (b.lo..=b.hi).contains(&across))
                    .map(|b| b.kind)
            })?
        })
        .collect()
}

#[test]
fn ximending_signal_heads_stand_on_sidewalks_clear_of_buildings_fixtures_and_each_other() {
    // 燈桿半徑 0.15，四周再留 0.15：往四個方向 0.3 m 的點都要在人行道上、不在建築裡
    const MARGIN: f32 = 0.3;
    let layout = ximending_layout();
    let heads: Vec<Vec2> = layout
        .signal_sites()
        .iter()
        .flat_map(|s| s.approaches.iter().map(|a| a.head))
        .collect();
    let fixtures: Vec<Vec2> = [
        lamppost_points(&layout),
        trash_can_points(&layout),
        vending_machine_points(&layout),
    ]
    .into_iter()
    .flatten()
    .map(|p| p.pos)
    .collect();
    let buildings: Vec<Rect> = layout
        .buildings
        .iter()
        .chain(&layout.street_buildings)
        .map(PlacedBuilding::rect)
        .collect();
    for head in &heads {
        for offset in [Vec2::ZERO, Vec2::X, Vec2::NEG_X, Vec2::Y, Vec2::NEG_Y] {
            let p = *head + offset * MARGIN;
            let kinds = bands_under(&layout, p);
            assert!(
                !kinds.is_empty() && kinds.iter().all(|k| *k == BandKind::Sidewalk),
                "燈頭 {head} 旁的 {p} 不全在人行道上：{kinds:?}"
            );
            assert!(
                buildings.iter().all(|r| !r.contains(p)),
                "燈頭 {head} 旁的 {p} 在建築裡"
            );
        }
        for fixture in &fixtures {
            assert!(
                fixture.distance(*head) >= HEAD_FIXTURE_CLEARANCE - 1e-4,
                "燈頭 {head} 離路邊固定物 {fixture} 太近"
            );
        }
    }
    for (i, a) in heads.iter().enumerate() {
        for b in &heads[i + 1..] {
            assert!(
                a.distance(*b) >= HEAD_FIXTURE_CLEARANCE,
                "燈頭 {a} 和 {b} 太近"
            );
        }
    }
}

/// 往 heading 開、停止線上游邊在沿路 10、橫跨 2～5 與 8～9 兩段的方向
fn approach_heading(heading: Side) -> Approach {
    Approach {
        group: 0,
        heading,
        segment: 0,
        stop_at: 10.0,
        stop_spans: vec![(2.0, 5.0), (8.0, 9.0)],
        head: Vec2::ZERO,
    }
}

#[test]
fn distance_to_stop_runs_along_the_heading_and_turns_negative_past_the_line() {
    // 南北向的路沿路是 Z、東西向是 X；往北、往西開時沿路座標變小
    for (heading, before, at, past) in [
        (
            Side::North,
            Vec2::new(3.0, 14.0),
            Vec2::new(3.0, 10.0),
            Vec2::new(3.0, 9.0),
        ),
        (
            Side::South,
            Vec2::new(3.0, 6.0),
            Vec2::new(3.0, 10.0),
            Vec2::new(3.0, 11.0),
        ),
        (
            Side::West,
            Vec2::new(14.0, 3.0),
            Vec2::new(10.0, 3.0),
            Vec2::new(9.0, 3.0),
        ),
        (
            Side::East,
            Vec2::new(6.0, 3.0),
            Vec2::new(10.0, 3.0),
            Vec2::new(11.0, 3.0),
        ),
    ] {
        let a = approach_heading(heading);
        assert!(close(a.distance_to_stop(before), 4.0), "{heading:?}");
        assert!(close(a.distance_to_stop(at), 0.0), "{heading:?}");
        assert!(close(a.distance_to_stop(past), -1.0), "{heading:?}");
    }
}

#[test]
fn covers_checks_the_across_coordinate_against_every_span_with_slack() {
    // 南北向的路橫向是 X、東西向是 Z；放寬 1 m 後兩段是 1～6 與 7～10
    for heading in Side::ALL {
        let a = approach_heading(heading);
        let at = |across: f32| match heading {
            Side::North | Side::South => Vec2::new(across, 50.0),
            Side::West | Side::East => Vec2::new(50.0, across),
        };
        for (across, covered) in [
            (0.9, false),
            (1.0, true),
            (3.5, true),
            (6.0, true),
            (6.5, false),
            (7.0, true),
            (10.0, true),
            (10.1, false),
        ] {
            assert_eq!(
                a.covers(at(across), 1.0),
                covered,
                "{heading:?} 橫向 {across}"
            );
        }
        // 不放寬時只認停止線本身的範圍
        assert!(!a.covers(at(1.5), 0.0), "{heading:?}");
        assert!(a.covers(at(2.0), 0.0), "{heading:?}");
    }
}

#[test]
fn road_covers_every_direction_on_the_same_axis_but_not_the_cross_road() {
    // 南北向的雙向路：往北的在 x 2～5、8～9，往南的在 x −4～0；交會的往東的在 z 2～5、8～9。
    // 放寬 1 m 後南北向整條路是 −5～6 與 7～10
    let mut south = approach_heading(Side::South);
    south.stop_spans = vec![(-4.0, 0.0)];
    let site = SignalSite {
        kind: SignalKind::Junction,
        center: Vec2::ZERO,
        all_red: [1.0, 1.0],
        approaches: vec![
            approach_heading(Side::North),
            south,
            approach_heading(Side::East),
        ],
        zebras: Vec::new(),
        gaps: Vec::new(),
    };
    for heading in [Side::North, Side::South] {
        for (x, covered) in [
            (-5.1, false),
            (-4.9, true),
            (1.0, true),
            (6.5, false),
            (9.5, true),
            (10.1, false),
        ] {
            assert_eq!(
                site.road_covers(heading, Vec2::new(x, 3.0), 1.0),
                covered,
                "{heading:?} x {x}"
            );
        }
    }
    // 東西向只看往東的那一條：x 落在南北向的路上不算，看的是 z
    for (heading, p, covered) in [
        (Side::East, Vec2::new(-4.5, -3.0), false),
        (Side::West, Vec2::new(-4.5, -3.0), false),
        (Side::East, Vec2::new(-30.0, 3.0), true),
        (Side::West, Vec2::new(-30.0, 8.5), true),
    ] {
        assert_eq!(
            site.road_covers(heading, p, 1.0),
            covered,
            "{heading:?} {p}"
        );
    }
}
