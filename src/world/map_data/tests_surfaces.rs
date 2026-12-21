//! 拼路面與標線的測試：合成路口，和整張西門町照規則檢查（規則在 `tests_surface_rules`）

use bevy::prelude::*;

use super::tests_geometry::{paved, road};
use super::tests_surface_rules::*;
use super::*;

use RoadAxis::{EastWest as EW, NorthSouth as NS};

/// 甲路（南北向、x 0、寬 12、人行道 2，車行道 −4～4）
fn jia() -> (RoadSegmentSpec, Option<SectionSpec>) {
    with_sidewalk(road("甲路", NS, 0.0, 12.0, -50.0, 50.0), 2.0)
}

// ============================================================================
// 合成路口
// ============================================================================

#[test]
fn a_crossroads_keeps_the_main_carriageway_whole_and_cuts_the_sidewalks() {
    use SurfaceKind::{Carriageway, Curb, Sidewalk};
    // 一樣寬的十字路口：南北向的甲路是主路
    let net = Net::new(vec![
        jia(),
        with_sidewalk(road("乙街", EW, 0.0, 12.0, -50.0, 50.0), 2.0),
    ]);
    assert_eq!(
        net.crossings,
        [Crossing {
            main: 0,
            other: 1,
            entry: Entry::Through
        }]
    );
    net.check_rules();
    let s = net.surfaces();
    assert_has(&s, Carriageway, -4.0, -50.0, 4.0, 50.0);
    // 乙街的車行道在甲路車行道兩側，穿過甲路人行道斷開的地方
    assert_has(&s, Carriageway, -50.0, -4.0, -4.0, 4.0);
    assert_has(&s, Carriageway, 4.0, -4.0, 50.0, 4.0);
    // 甲路西側人行道在乙街車行道的範圍斷開：沿路的路緣石整條、斷開那一端補一截、轉角那一小塊歸沿路那條
    assert_has(&s, Curb, -4.2, -50.0, -4.0, -4.0);
    assert_has(&s, Curb, -6.0, -4.2, -4.2, -4.0);
    assert_has(&s, Sidewalk, -6.0, -50.0, -4.2, -4.2);
    // 斷開的另一頭（乙街車行道南側）也補一截
    assert_has(&s, Curb, -6.0, 4.0, -4.2, 4.2);
    assert_has(&s, Sidewalk, -6.0, 4.2, -4.2, 50.0);
    // 乙街的人行道在甲路的整個路寬內不畫，轉角那一塊是甲路的人行道
    assert_has(&s, Sidewalk, -50.0, -6.0, -6.0, -4.2);
    assert_eq!(kinds_at(&s, Vec2::new(-5.0, -5.0)), [Sidewalk]);
    assert_eq!(kinds_at(&s, Vec2::new(-5.0, 0.0)), [Carriageway]);
}

#[test]
fn the_wider_of_two_through_roads_is_the_main_road() {
    let net = Net::new(vec![
        jia(),
        with_sidewalk(road("乙街", EW, 0.0, 16.0, -50.0, 50.0), 2.0),
    ]);
    assert_eq!((net.crossings[0].main, net.crossings[0].other), (1, 0));
    net.check_rules();
    // 乙街的車行道 z −6～6 整段畫過甲路
    assert_has(
        &net.surfaces(),
        SurfaceKind::Carriageway,
        -50.0,
        -6.0,
        50.0,
        6.0,
    );
}

#[test]
fn a_road_ending_on_a_facade_extends_to_the_near_carriageway() {
    use SurfaceKind::{Carriageway, Curb, Sidewalk};
    // T 字：乙街從甲路東側立面線（x 6）往東，車行道延伸到甲路東側車行道的邊緣（x 4）
    let net = Net::new(vec![
        jia(),
        with_sidewalk(road("乙街", EW, 0.0, 12.0, 6.0, 50.0), 2.0),
    ]);
    assert_eq!(
        net.crossings,
        [Crossing {
            main: 0,
            other: 1,
            entry: Entry::FromHigh
        }]
    );
    net.check_rules();
    let s = net.surfaces();
    assert_has(&s, Carriageway, 4.0, -4.0, 50.0, 4.0);
    // 甲路東側人行道斷開，西側不斷
    assert_has(&s, Curb, 4.2, -4.2, 6.0, -4.0);
    assert_has(&s, Sidewalk, -6.0, -50.0, -4.2, 50.0);
    // 甲路只有一塊車行道，被乙街的車行道碰到：雙黃線與東側邊線在乙街車行道的範圍斷開；
    // 西側的人行道沒斷，西側邊線也不斷
    let lines: Vec<Rect> = net
        .markings()
        .into_iter()
        .filter(|m| marking_axis(m) == NS && m.rect.height() > 40.0)
        .map(|m| m.rect)
        .collect();
    let (whole, cut): (Vec<Rect>, Vec<Rect>) =
        lines.iter().partition(|r| r.min.y < -4.0 && r.max.y > 4.0);
    assert_eq!(whole.len(), 1, "只有西側邊線整條：{lines:?}");
    assert!((whole[0].min.x - -3.9).abs() < EPS, "{whole:?}");
    assert_eq!(cut.len(), 6, "東側邊線、兩條黃線，各斷成兩截：{lines:?}");
    assert!(
        cut.iter()
            .all(|r| r.max.y <= -4.0 + EPS || r.min.y >= 4.0 - EPS),
        "{lines:?}"
    );
}

#[test]
fn a_wider_road_ending_on_both_facades_of_a_narrower_one_makes_a_crossroads() {
    use SurfaceKind::Carriageway;
    // 西寧南路×漢口街的形狀：寬 17 的南北向路分兩段停在寬 15 的東西向路的南北立面線上，
    // 只有東西向的路蓋住路口方塊，所以它是主路，兩段各自延伸到它的車行道邊緣
    let net = Net::new(vec![
        with_sidewalk(road("丙路", NS, 0.0, 17.0, -50.0, -7.5), 2.5),
        with_sidewalk(road("丙路", NS, 0.0, 17.0, 7.5, 50.0), 2.5),
        with_sidewalk(road("乙街", EW, 0.0, 15.0, -50.0, 50.0), 2.0),
    ]);
    assert_eq!(
        net.crossings,
        [
            Crossing {
                main: 2,
                other: 0,
                entry: Entry::FromLow
            },
            Crossing {
                main: 2,
                other: 1,
                entry: Entry::FromHigh
            },
        ]
    );
    net.check_rules();
    let s = net.surfaces();
    assert_has(&s, Carriageway, -6.0, -50.0, 6.0, -5.5);
    assert_has(&s, Carriageway, -6.0, 5.5, 6.0, 50.0);
    assert_has(&s, Carriageway, -50.0, -5.5, 50.0, 5.5);
}

#[test]
fn a_pedestrian_street_stops_at_the_carriageway_road_and_its_sidewalks_go_on() {
    use SurfaceKind::{Paving, Sidewalk};
    let net = Net::new(vec![
        jia(),
        (paved("步道", EW, 0.0, 10.0, -50.0, 50.0), None),
    ]);
    assert_eq!((net.crossings[0].main, net.crossings[0].other), (0, 1));
    net.check_rules();
    let s = net.surfaces();
    // 甲路西側人行道整條不斷，鋪面停在甲路的立面線
    assert_has(&s, Sidewalk, -6.0, -50.0, -4.2, 50.0);
    assert_has(&s, Paving, -50.0, -5.0, -6.0, 5.0);
    assert_has(&s, Paving, 6.0, -5.0, 50.0, 5.0);
}

#[test]
fn a_pedestrian_street_ending_on_a_facade_cuts_nothing() {
    let net = Net::new(vec![jia(), (paved("步道", EW, 0.0, 10.0, 6.0, 50.0), None)]);
    assert_eq!(net.crossings, []);
    net.check_rules();
    assert_has(
        &net.surfaces(),
        SurfaceKind::Sidewalk,
        4.2,
        -50.0,
        6.0,
        50.0,
    );
}

#[test]
fn pedestrian_streets_crossing_each_other_lay_the_wider_one_through() {
    let net = Net::new(vec![
        (paved("步道", NS, 0.0, 10.0, -50.0, 50.0), None),
        (paved("廣街", EW, 0.0, 12.0, -50.0, 50.0), None),
    ]);
    assert_eq!((net.crossings[0].main, net.crossings[0].other), (1, 0));
    net.check_rules();
    let s = net.surfaces();
    assert_has(&s, SurfaceKind::Paving, -50.0, -6.0, 50.0, 6.0);
    assert_has(&s, SurfaceKind::Paving, -5.0, -50.0, 5.0, -6.0);
}

#[test]
fn segments_of_one_street_joined_end_to_end_do_not_cross() {
    // 成都路在 x 35.6 的形狀：西段單行、東段雙向，首尾相接，標線從白虛線直接換成雙黃線
    let mut west = road("丁路", EW, 0.0, 15.5, -50.0, 0.0);
    west.oneway = Some(OneWay::Decreasing);
    let net = Net::new(vec![
        with_sidewalk(west, 3.0),
        with_sidewalk(road("丁路", EW, 0.0, 15.5, 0.0, 50.0), 3.0),
    ]);
    assert_eq!(net.crossings, []);
    net.check_rules();
    let markings = net.markings();
    assert!(markings.iter().any(|m| m.color == MarkingColor::White
        && m.rect.max.x <= 0.0
        && m.rect.width() <= DASH_LENGTH + EPS));
    assert!(markings
        .iter()
        .any(|m| m.color == MarkingColor::Yellow && m.rect.min.x >= 0.0));
    assert!(!markings
        .iter()
        .any(|m| m.color == MarkingColor::Yellow && m.rect.min.x < 0.0));
}

#[test]
fn a_divided_main_road_opens_its_island_for_the_crossing_carriageway() {
    use BandSpec::{Carriageway as Cw, Island, Sidewalk as Sw};
    use SurfaceKind::{Carriageway, Curb, Island as Green};
    // 中路（寬 23）：人行道 4、車行道 6.5、分隔島 2、車行道 6.5、人行道 4；分隔島 x −1～1
    let net = Net::new(vec![
        with_bands(
            road("中路", NS, 0.0, 23.0, -50.0, 50.0),
            vec![Sw(4.0), Cw(6.5, 2), Island(2.0), Cw(6.5, 2), Sw(4.0)],
        ),
        with_sidewalk(road("乙街", EW, 0.0, 12.0, -50.0, 50.0), 2.0),
    ]);
    assert_eq!((net.crossings[0].main, net.crossings[0].other), (0, 1));
    net.check_rules();
    let s = net.surfaces();
    // 乙街的車行道補上分隔島斷開的地方
    assert_has(&s, Carriageway, -1.0, -4.0, 1.0, 4.0);
    // 分隔島：兩側路緣石整條，斷開的那一端補一截，中間綠色
    assert_has(&s, Curb, -1.0, -50.0, -0.8, -4.0);
    assert_has(&s, Curb, 0.8, -50.0, 1.0, -4.0);
    assert_has(&s, Curb, -0.8, -4.2, 0.8, -4.0);
    assert_has(&s, Green, -0.8, -50.0, 0.8, -4.2);
    // 每塊車行道各自的車道虛線在乙街車行道的範圍斷開
    let dashes_in_junction = net
        .markings()
        .iter()
        .filter(|m| m.rect.min.y < 4.0 && m.rect.max.y > -4.0 && marking_axis(m) == NS)
        .count();
    assert_eq!(dashes_in_junction, 0);
}

#[test]
fn a_road_ending_on_a_divided_road_leaves_the_far_carriageway_markings_alone() {
    use BandSpec::{Carriageway as Cw, Island, Sidewalk as Sw};
    // 乙街停在中路的一側：只有近側那塊車行道的車道線在乙街車行道的範圍斷開，
    // 遠側那塊和沒有乙街時一模一樣（分隔島沒斷，邊線也不斷）
    let zhong = || {
        with_bands(
            road("中路", NS, 0.0, 23.0, -50.0, 50.0),
            vec![Sw(4.0), Cw(6.5, 2), Island(2.0), Cw(6.5, 2), Sw(4.0)],
        )
    };
    let side = |markings: &[Marking], east: bool| -> Vec<Rect> {
        markings
            .iter()
            .filter(|m| marking_axis(m) == NS && (m.rect.center().x > 0.0) == east)
            .map(|m| m.rect)
            .collect()
    };
    let alone = Net::new(vec![zhong()]).markings();
    for (bi, far_is_east) in [
        (road("乙街", EW, 0.0, 12.0, 11.5, 50.0), false),
        (road("乙街", EW, 0.0, 12.0, -50.0, -11.5), true),
    ] {
        let net = Net::new(vec![zhong(), with_sidewalk(bi, 2.0)]);
        net.check_rules();
        let markings = net.markings();
        assert_eq!(side(&markings, far_is_east), side(&alone, far_is_east));
        assert_ne!(side(&markings, !far_is_east), side(&alone, !far_is_east));
    }
}

#[test]
fn lane_dashes_line_up_with_the_world_and_drop_stubs() {
    // 虛線每 10 m 一截、畫 4 m，對齊世界座標（不是路段的起點）：每一截都落在 10k～10k+4 之內。
    // 路段從 x −46.5 起，第一截只剩 0.5 m，太短不畫
    let mut seg = road("丁路", EW, 0.0, 15.5, -46.5, 53.0);
    seg.oneway = Some(OneWay::Increasing);
    let net = Net::new(vec![with_sidewalk(seg, 3.0)]);
    net.check_rules();
    // 車行道 z −4.75～4.75，邊線在 ±4.575；中間的都是車道虛線
    let dashes: Vec<Rect> = net
        .markings()
        .into_iter()
        .filter(|m| m.rect.center().y.abs() < 4.0)
        .map(|m| m.rect)
        .collect();
    // 3 線、兩條虛線，各從 x −40 起每 10 m 一截到 x 50～53：各 10 截
    assert_eq!(dashes.len(), 20, "{dashes:?}");
    for d in &dashes {
        let period = (d.min.x / DASH_PERIOD).floor() * DASH_PERIOD;
        assert!(
            d.max.x <= period + DASH_LENGTH + EPS,
            "x {}～{} 沒對齊世界座標",
            d.min.x,
            d.max.x
        );
        assert!(d.width() >= 1.0 - EPS, "x {}～{} 太短", d.min.x, d.max.x);
    }
    assert!(dashes.iter().all(|d| d.min.x >= -40.0 - EPS));
}

#[test]
fn remaining_keeps_the_pieces_inside_the_range() {
    // 切掉的範圍超出路段時，剩下的那段停在路段的端點，不跟著切的範圍跑出去
    assert_eq!(remaining((0.0, 4.0), [(5.0, 6.0)]), [(0.0, 4.0)]);
    assert_eq!(
        remaining((0.0, 10.0), [(2.0, 3.0), (8.0, 12.0)]),
        [(0.0, 2.0), (3.0, 8.0)]
    );
    // 短於容差的碎段不留
    assert_eq!(remaining((0.0, 0.001), [(0.5, 1.0)]), []);
}

// ============================================================================
// 西門町
// ============================================================================

#[test]
fn ximending_road_surfaces_follow_the_rules() {
    Net::from_layout(&ximending_layout()).check_rules();
}

#[test]
fn wuchang_pedestrian_street_does_not_pave_over_kunming_street() {
    // 昆明街 x −151.95～−139.45：武昌街徒步段的鋪面不進來，昆明街的人行道照樣通過
    let layout = ximending_layout();
    let s = layout.road_surfaces();
    assert_eq!(
        kinds_at(&s, Vec2::new(-145.7, -82.2)),
        [SurfaceKind::Carriageway]
    );
    assert_eq!(
        kinds_at(&s, Vec2::new(-151.0, -82.2)),
        [SurfaceKind::Sidewalk]
    );
    assert_eq!(
        kinds_at(&s, Vec2::new(-153.0, -82.2)),
        [SurfaceKind::Paving]
    );
}

#[test]
fn wuchang_street_joins_only_the_east_side_road_of_zhonghua_road() {
    // 武昌街東段停在中華路東側立面線（x 142.05），車行道只延伸到東側車道的外緣（x 124.8）；
    // 中華路只有東側人行道斷開、只有東側車道的標線在武昌街車行道（z −86.7～−77.7）的範圍斷開；
    // 東側車道靠分隔島那條邊線（x 118.4～118.55）跟著沒斷的分隔島，不斷
    let layout = ximending_layout();
    let s = layout.road_surfaces();
    assert_has(&s, SurfaceKind::Carriageway, 124.8, -86.7, 169.1, -77.7);
    assert_eq!(
        kinds_at(&s, Vec2::new(130.0, -82.2)),
        [SurfaceKind::Carriageway]
    );
    assert_eq!(
        kinds_at(&s, Vec2::new(70.0, -82.2)),
        [SurfaceKind::Sidewalk]
    );
    assert_eq!(kinds_at(&s, Vec2::new(116.0, -82.2)), [SurfaceKind::Island]);
    let markings = layout.lane_markings();
    let across_zhonghua = |x0: f32, x1: f32| {
        markings.iter().any(|m| {
            marking_axis(m) == NS
                && m.rect.min.x >= x0
                && m.rect.max.x <= x1
                && m.rect.min.y < -78.0
                && m.rect.max.y > -86.0
        })
    };
    assert!(
        !across_zhonghua(118.6, 124.8),
        "東側車道的車道線、東邊線要斷開"
    );
    assert!(across_zhonghua(118.3, 118.6), "東側車道靠分隔島的邊線不斷");
    assert!(across_zhonghua(80.8, 87.3), "西側車道的標線不斷");
}

#[test]
fn one_way_streets_have_no_yellow_line() {
    let layout = ximending_layout();
    let markings = layout.lane_markings();
    let net = Net::from_layout(&layout);
    for (seg, section) in net.segments.iter().zip(&net.sections) {
        let yellow_here = markings.iter().any(|m| {
            m.color == MarkingColor::Yellow
                && marking_axis(m) == seg.axis
                && segment_rect(seg).contains(m.rect.center())
        });
        let two_way = section.bands.iter().any(|b| {
            matches!(
                b.kind,
                BandKind::Carriageway {
                    flow: Flow::TwoWay,
                    ..
                }
            )
        });
        assert_eq!(
            yellow_here, two_way,
            "{}（{}～{}）",
            seg.street, seg.from, seg.to
        );
    }
}
