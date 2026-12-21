//! 路的斷面：人行道、車行道、分隔島的位置，車道數與方向，讀檔檢查

use super::tests::{assert_error, errors_of, test_layout, test_osm, test_own};
use super::*;

/// 測試地圖的某一條路改成給定的斷面
fn own_with(street: &str, sidewalk: Option<f32>, bands: Option<Vec<BandSpec>>) -> MapFile {
    let mut own = test_own();
    let spec = own
        .sections
        .iter_mut()
        .find(|s| s.street == street)
        .expect("測試地圖有這條路的斷面");
    spec.sidewalk = sidewalk;
    spec.bands = bands;
    own
}

/// 東路（南北向、中線 x 50、寬 20）改成有分隔島：人行道 3、車行道 6.5（2 線）、分隔島 1、車行道 6.5（2 線）、人行道 3
fn divided_east_road() -> MapFile {
    use BandSpec::{Carriageway, Island, Sidewalk};
    own_with(
        "東路",
        None,
        Some(vec![
            Sidewalk(3.0),
            Carriageway(6.5, 2),
            Island(1.0),
            Carriageway(6.5, 2),
            Sidewalk(3.0),
        ]),
    )
}

fn section_of(layout: &MapLayout, street: &str) -> Section {
    let i = layout
        .segments
        .iter()
        .position(|s| s.street == street)
        .expect("有這條路");
    layout.sections[i].clone()
}

fn band(lo: f32, hi: f32, kind: BandKind) -> Band {
    Band { lo, hi, kind }
}

// ============================================================================
// 斷面的位置
// ============================================================================

#[test]
fn sidewalk_section_splits_into_two_sidewalks_and_one_carriageway() {
    // 東路：中線 x 50、寬 20、人行道 4；雙向的車行道 12 m，每個方向 12 ÷ 2 ÷ 3.25 ≈ 2 線
    let layout = test_layout();
    assert_eq!(
        section_of(&layout, "東路").bands,
        [
            band(40.0, 44.0, BandKind::Sidewalk),
            band(
                44.0,
                56.0,
                BandKind::Carriageway {
                    lanes: 2,
                    flow: Flow::TwoWay
                }
            ),
            band(56.0, 60.0, BandKind::Sidewalk),
        ]
    );
}

#[test]
fn every_segment_has_a_section_in_segment_order() {
    let layout = test_layout();
    assert_eq!(layout.sections.len(), layout.segments.len());
    for (seg, section) in layout.segments.iter().zip(&layout.sections) {
        assert_eq!(section.axis, seg.axis);
        let first = section.bands.first().expect("至少一條");
        let last = section.bands.last().expect("至少一條");
        assert_eq!(
            (first.lo, last.hi),
            (seg.at - seg.width / 2.0, seg.at + seg.width / 2.0)
        );
        assert!(section.bands.windows(2).all(|w| w[0].hi == w[1].lo));
    }
}

#[test]
fn a_pedestrian_segment_is_paving_from_facade_to_facade() {
    let layout = test_layout();
    assert_eq!(
        section_of(&layout, "中街").bands,
        [band(-5.0, 5.0, BandKind::Paving)]
    );
}

#[test]
fn listed_bands_follow_the_data_and_each_carriageway_drives_on_the_right() {
    // 雙向的路逐條給：路中線以西的車行道往南（沿路座標變大），以東的往北
    let layout = MapLayout::from_files(&test_osm(), &divided_east_road()).expect("讀得進來");
    let carriageway = |dir| BandKind::Carriageway {
        lanes: 2,
        flow: Flow::OneWay(dir),
    };
    assert_eq!(
        section_of(&layout, "東路").bands,
        [
            band(40.0, 43.0, BandKind::Sidewalk),
            band(43.0, 49.5, carriageway(OneWay::Increasing)),
            band(49.5, 50.5, BandKind::Island),
            band(50.5, 57.0, carriageway(OneWay::Decreasing)),
            band(57.0, 60.0, BandKind::Sidewalk),
        ]
    );
}

#[test]
fn listed_bands_on_a_one_way_segment_all_follow_it() {
    let mut osm = test_osm();
    osm.roads[1].oneway = Some(OneWay::Decreasing);
    let layout = MapLayout::from_files(&osm, &divided_east_road()).expect("讀得進來");
    let dirs: Vec<Flow> = section_of(&layout, "東路")
        .bands
        .iter()
        .filter_map(|b| match b.kind {
            BandKind::Carriageway { flow, .. } => Some(flow),
            _ => None,
        })
        .collect();
    assert_eq!(dirs, [Flow::OneWay(OneWay::Decreasing); 2]);
}

// ============================================================================
// 車道
// ============================================================================

#[test]
fn lane_count_rounds_the_carriageway_by_three_and_a_quarter_metres() {
    assert_eq!(lane_count(9.5, false), 3);
    assert_eq!(lane_count(12.0, false), 4);
    assert_eq!(lane_count(7.5, false), 2);
    assert_eq!(lane_count(12.0, true), 2);
    assert_eq!(lane_count(9.5, true), 1);
    // 最少一線
    assert_eq!(lane_count(1.0, false), 1);
    assert_eq!(lane_count(1.0, true), 1);
}

#[test]
fn two_way_lanes_split_at_the_middle_and_keep_right() {
    // 東路（南北向）車行道 44～56、每個方向 2 線各 3 m：西半邊往南、東半邊往北
    use OneWay::{Decreasing, Increasing};
    let lanes = section_of(&test_layout(), "東路").lanes();
    let lane = |lo: f32, hi: f32, dir| Lane { lo, hi, dir };
    assert_eq!(
        lanes,
        [
            lane(44.0, 47.0, Increasing),
            lane(47.0, 50.0, Increasing),
            lane(50.0, 53.0, Decreasing),
            lane(53.0, 56.0, Decreasing),
        ]
    );
    // 南街（東西向）車行道 46～54、每個方向 1 線：北半邊往西、南半邊往東
    let lanes = section_of(&test_layout(), "南街").lanes();
    assert_eq!(
        lanes,
        [lane(46.0, 50.0, Decreasing), lane(50.0, 54.0, Increasing)]
    );
}

#[test]
fn lane_centres_count_from_the_curb_and_only_in_one_direction_on_a_two_way_road() {
    let east = section_of(&test_layout(), "東路");
    assert_eq!(east.lane_center(-1), Some(45.5));
    assert_eq!(east.lane_center(-2), Some(48.5));
    assert_eq!(east.lane_center(-3), None, "西半邊只有兩線往南");
    assert_eq!(east.lane_center(1), Some(54.5));
    assert_eq!(east.lane_center(2), Some(51.5));
    assert_eq!(east.lane_center(3), None);
    assert_eq!(east.lane_center(0), None);
}

#[test]
fn lane_centres_on_a_one_way_road_count_across_the_whole_carriageway() {
    // 西路單行（車行道 -54～-46，8 ÷ 3.25 ≈ 2 線各 4 m）：從哪一側都數得到兩線
    let mut osm = test_osm();
    osm.roads[0].oneway = Some(OneWay::Decreasing);
    let layout = MapLayout::from_files(&osm, &test_own()).expect("讀得進來");
    let west = section_of(&layout, "西路");
    assert_eq!(west.lane_center(-1), Some(-52.0));
    assert_eq!(west.lane_center(-2), Some(-48.0));
    assert_eq!(west.lane_center(2), Some(-52.0));
    assert_eq!(west.lane_center(3), None);
}

#[test]
fn lane_centres_on_listed_bands_skip_the_islands() {
    // 西側車行道 43～49.5 兩線（各 3.25）、東側 50.5～57 兩線
    let layout = MapLayout::from_files(&test_osm(), &divided_east_road()).expect("讀得進來");
    let east = section_of(&layout, "東路");
    assert_eq!(east.lane_center(-1), Some(44.625));
    assert_eq!(east.lane_center(-2), Some(47.875));
    assert_eq!(east.lane_center(-3), None);
    assert_eq!(east.lane_center(1), Some(55.375));
    assert_eq!(east.carriageway_span(), Some((43.0, 57.0)));
}

#[test]
fn a_paved_section_has_no_lanes() {
    let paved = section_of(&test_layout(), "中街");
    assert_eq!(paved.lanes(), []);
    assert_eq!(paved.lane_center(-1), None);
    assert_eq!(paved.carriageway_span(), None);
}

// ============================================================================
// 讀檔檢查
// ============================================================================

#[test]
fn every_street_with_a_carriageway_needs_exactly_one_section() {
    let mut own = test_own();
    own.sections.retain(|s| s.street != "北街");
    assert_error(&test_osm(), &own, "路「北街」有車行段，要有一筆斷面");

    let mut own = test_own();
    let copy = own.sections[0].clone();
    own.sections.push(copy);
    let last = own.sections.len() - 1;
    assert_error(
        &test_osm(),
        &own,
        &format!("斷面 #{last}（西路）：和 #0 是同一條路"),
    );
}

#[test]
fn a_section_must_name_a_street_with_a_carriageway() {
    let mut own = test_own();
    let mut extra = own.sections[0].clone();
    extra.street = "沒有路".to_string();
    own.sections.push(extra.clone());
    extra.street = "中街".to_string();
    own.sections.push(extra);
    let n = own.sections.len();
    assert_error(
        &test_osm(),
        &own,
        &format!("斷面 #{}（沒有路）：沒有這條路", n - 2),
    );
    assert_error(
        &test_osm(),
        &own,
        &format!("斷面 #{}（中街）：這條路沒有車行段，不用斷面", n - 1),
    );
}

#[test]
fn a_section_gives_either_a_sidewalk_width_or_bands() {
    let needle = "斷面 #1（東路）：人行道寬（sidewalk）和逐條給（bands）要擇一";
    assert_error(&test_osm(), &own_with("東路", None, None), needle);
    let both = own_with(
        "東路",
        Some(3.0),
        divided_east_road().sections[1].bands.clone(),
    );
    assert_error(&test_osm(), &both, needle);
}

#[test]
fn sidewalks_must_be_at_least_a_metre() {
    assert_error(
        &test_osm(),
        &own_with("東路", Some(0.8), None),
        "斷面 #1（東路）：人行道 0.8 m，至少要 1 m",
    );
    assert_error(
        &test_osm(),
        &own_with("東路", Some(f32::NAN), None),
        "斷面 #1（東路）：人行道 NaN m",
    );
    // 無限大也報在人行道上，不是報成扣掉人行道後車行道只剩負無限大
    assert_error(
        &test_osm(),
        &own_with("東路", Some(f32::INFINITY), None),
        "斷面 #1（東路）：人行道 inf m",
    );
}

#[test]
fn a_carriageway_must_fit_one_lane_each_way() {
    // 東路寬 20、人行道 7.5：雙向剩 5 m 不夠（至少 6）；單行剩 5 m 夠（至少 3）
    assert_error(
        &test_osm(),
        &own_with("東路", Some(7.5), None),
        "斷面 #1（東路）：雙向的路段（-100～100）扣掉人行道後車行道只剩 5 m，至少要 6 m",
    );
    let mut osm = test_osm();
    osm.roads[1].oneway = Some(OneWay::Increasing);
    let errors = errors_of(&osm, &own_with("東路", Some(7.5), None));
    assert_eq!(errors, Vec::<String>::new());
    assert_error(
        &osm,
        &own_with("東路", Some(8.75), None),
        "斷面 #1（東路）：單行的路段（-100～100）扣掉人行道後車行道只剩 2.5 m，至少要 3 m",
    );
}

#[test]
fn listed_bands_start_and_end_with_a_sidewalk() {
    use BandSpec::{Carriageway, Island, Sidewalk};
    let needle = "斷面 #1（東路）：兩端要是人行道";
    let own = own_with(
        "東路",
        None,
        Some(vec![Carriageway(17.0, 5), Sidewalk(3.0)]),
    );
    assert_error(&test_osm(), &own, needle);
    let own = own_with(
        "東路",
        None,
        Some(vec![Sidewalk(3.0), Carriageway(17.0, 5)]),
    );
    assert_error(&test_osm(), &own, needle);
    assert_error(
        &test_osm(),
        &own_with("東路", None, Some(vec![Sidewalk(10.0), Sidewalk(10.0)])),
        needle,
    );
    // 至少三條、中間只有一塊車行道，但有一端不是人行道
    for bands in [
        vec![Island(2.0), Carriageway(15.0, 4), Sidewalk(3.0)],
        vec![Sidewalk(3.0), Carriageway(15.0, 4), Island(2.0)],
    ] {
        assert_error(&test_osm(), &own_with("東路", None, Some(bands)), needle);
    }
}

#[test]
fn listed_carriageways_are_separated_by_islands() {
    use BandSpec::{Carriageway, Island, Sidewalk};
    let needle = "斷面 #1（東路）：兩側人行道之間要是車行道、分隔島輪流，頭尾是車行道";
    for bands in [
        // 兩塊車行道相鄰
        vec![
            Sidewalk(3.0),
            Carriageway(7.0, 2),
            Carriageway(7.0, 2),
            Sidewalk(3.0),
        ],
        // 分隔島貼著人行道
        vec![
            Sidewalk(3.0),
            Island(1.0),
            Carriageway(13.0, 4),
            Sidewalk(3.0),
        ],
        // 分隔島貼著另一側的人行道（車行道、分隔島輪流，但最後一條不是車行道）
        vec![
            Sidewalk(3.0),
            Carriageway(13.0, 4),
            Island(1.0),
            Sidewalk(3.0),
        ],
        // 中間又有人行道
        vec![
            Sidewalk(3.0),
            Carriageway(6.5, 2),
            Sidewalk(1.0),
            Carriageway(6.5, 2),
            Sidewalk(3.0),
        ],
        // 只有分隔島
        vec![Sidewalk(9.0), Island(2.0), Sidewalk(9.0)],
    ] {
        assert_error(&test_osm(), &own_with("東路", None, Some(bands)), needle);
    }
}

#[test]
fn listed_band_widths_must_be_sensible() {
    use BandSpec::{Carriageway, Island, Sidewalk};
    let check = |bands: Vec<BandSpec>, needle: &str| {
        assert_error(&test_osm(), &own_with("東路", None, Some(bands)), needle);
    };
    check(
        vec![
            Sidewalk(0.5),
            Carriageway(6.5, 2),
            Island(6.0),
            Carriageway(6.5, 2),
            Sidewalk(0.5),
        ],
        "斷面 #1（東路）：第 0 條人行道 0.5 m，至少要 1 m",
    );
    check(
        vec![
            Sidewalk(3.0),
            Carriageway(6.8, 2),
            Island(0.4),
            Carriageway(6.8, 2),
            Sidewalk(3.0),
        ],
        "斷面 #1（東路）：第 2 條分隔島 0.4 m，至少要 0.5 m",
    );
    check(
        vec![
            Sidewalk(3.0),
            Carriageway(6.5, 0),
            Island(1.0),
            Carriageway(6.5, 2),
            Sidewalk(3.0),
        ],
        "斷面 #1（東路）：第 1 條車行道至少要一線",
    );
    check(
        vec![
            Sidewalk(3.0),
            Carriageway(6.5, 3),
            Island(1.0),
            Carriageway(6.5, 1),
            Sidewalk(3.0),
        ],
        "斷面 #1（東路）：第 1 條車行道 6.5 m 分 3 線，每線 2.1666667 m，要在 2.75～4 m 之間",
    );
    check(
        vec![
            Sidewalk(3.0),
            Carriageway(6.5, 2),
            Island(1.0),
            Carriageway(6.5, 1),
            Sidewalk(3.0),
        ],
        "斷面 #1（東路）：第 3 條車行道 6.5 m 分 1 線，每線 6.5 m，要在 2.75～4 m 之間",
    );
    check(
        vec![
            Sidewalk(7.5),
            Carriageway(2.0, 1),
            Island(1.0),
            Carriageway(2.0, 1),
            Sidewalk(7.5),
        ],
        "斷面 #1（東路）：第 1 條車行道 2 m，至少要 3 m",
    );
    check(
        vec![
            Sidewalk(3.0),
            Carriageway(6.5, 2),
            Island(f32::INFINITY),
            Carriageway(6.5, 2),
            Sidewalk(3.0),
        ],
        "斷面 #1（東路）：第 2 條分隔島 inf m",
    );
}

#[test]
fn listed_bands_add_up_to_the_street_width() {
    use BandSpec::{Carriageway, Island, Sidewalk};
    let own = own_with(
        "東路",
        None,
        Some(vec![
            Sidewalk(3.0),
            Carriageway(6.5, 2),
            Island(1.0),
            Carriageway(6.5, 2),
            Sidewalk(3.5),
        ]),
    );
    assert_error(
        &test_osm(),
        &own,
        "斷面 #1（東路）：每條加起來 20.5 m，和路寬 20 m 不一樣",
    );
    // 容差之內的誤差可以
    let own = own_with(
        "東路",
        None,
        Some(vec![
            Sidewalk(3.0),
            Carriageway(6.5, 2),
            Island(1.0),
            Carriageway(6.5, 2),
            Sidewalk(3.005),
        ]),
    );
    assert_eq!(errors_of(&test_osm(), &own), Vec::<String>::new());
    // 容差之內的誤差由最後一條吸收：最後一條停在立面線上，不會超出去
    let layout = MapLayout::from_files(&test_osm(), &own).expect("讀得進來");
    let bands = section_of(&layout, "東路").bands;
    assert_eq!(bands.last().map(|b| b.hi), Some(60.0));
    assert_eq!(bands[0].lo, 40.0);
}

#[test]
fn a_band_width_error_is_not_repeated_as_a_wrong_sum() {
    use BandSpec::{Carriageway, Island, Sidewalk};
    // 兩條人行道太窄，加起來也因此不等於路寬：只報窄的那兩條
    let own = own_with(
        "東路",
        None,
        Some(vec![
            Sidewalk(0.5),
            Carriageway(6.5, 2),
            Island(1.0),
            Carriageway(6.5, 2),
            Sidewalk(0.5),
        ]),
    );
    assert_eq!(
        errors_of(&test_osm(), &own),
        [
            "斷面 #1（東路）：第 0 條人行道 0.5 m，至少要 1 m",
            "斷面 #1（東路）：第 4 條人行道 0.5 m，至少要 1 m",
        ]
    );
}

#[test]
fn segment_errors_are_not_repeated_as_section_errors() {
    // 東路沒有寬度：只報路段，不再報斷面扣掉人行道後車行道不夠寬
    let mut osm = test_osm();
    osm.roads[1].width = 0.0;
    assert_eq!(
        errors_of(&osm, &test_own()),
        ["路段 #1（東路）：寬度必須大於 0 且是有限數（0）"]
    );
}

#[test]
fn a_two_way_road_cannot_have_a_carriageway_across_its_centre_line() {
    use BandSpec::{Carriageway, Island, Sidewalk};
    // 東路中線 x 50：第 1 條車行道 43～52 跨過中線
    let bands = vec![
        Sidewalk(3.0),
        Carriageway(9.0, 3),
        Island(1.0),
        Carriageway(4.0, 1),
        Sidewalk(3.0),
    ];
    let own = own_with("東路", None, Some(bands));
    assert_error(
        &test_osm(),
        &own,
        "斷面 #1（東路）：第 1 條車行道跨過路中線，雙向的路分不出往哪走",
    );
    // 單行的路段可以
    let mut osm = test_osm();
    osm.roads[1].oneway = Some(OneWay::Increasing);
    assert_eq!(errors_of(&osm, &own), Vec::<String>::new());
}

#[test]
fn ending_a_carriageway_on_the_centre_line_is_not_crossing_it() {
    use BandSpec::{Carriageway, Island, Sidewalk};
    // 第 1 條車行道 43～50 剛好停在中線上
    let bands = vec![
        Sidewalk(3.0),
        Carriageway(7.0, 2),
        Island(1.0),
        Carriageway(6.0, 2),
        Sidewalk(3.0),
    ];
    assert_eq!(
        errors_of(&test_osm(), &own_with("東路", None, Some(bands))),
        Vec::<String>::new()
    );
}

#[test]
fn puddles_sit_inside_the_outer_carriageway_on_each_side() {
    use BandSpec::{Carriageway, Island, Sidewalk};
    // 東路（x 40～60）兩側人行道不一樣寬：西 2、東 3，分隔島 49.5～50.5。積水離各自那一側
    // 最外面那塊車行道的路緣 1.5 m：西側 42 + 1.5，東側 57 − 1.5（只看北街、南街之間，避開路口）
    let own = own_with(
        "東路",
        None,
        Some(vec![
            Sidewalk(2.0),
            Carriageway(7.5, 2),
            Island(1.0),
            Carriageway(6.5, 2),
            Sidewalk(3.0),
        ]),
    );
    let layout = MapLayout::from_files(&test_osm(), &own).expect("讀得進來");
    let mut xs: Vec<f32> = puddle_positions(&layout)
        .iter()
        .filter(|p| (40.0..60.0).contains(&p.x) && (-44.0..42.0).contains(&p.z))
        .map(|p| p.x)
        .collect();
    xs.sort_by(f32::total_cmp);
    xs.dedup_by(|a, b| (*a - *b).abs() < 1e-4);
    assert_eq!(xs, [43.5, 55.5]);
}
