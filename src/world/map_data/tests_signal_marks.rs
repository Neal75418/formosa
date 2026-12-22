//! 號誌點的地面標記：斑馬線、停止線、標線切斷（測試地圖逐一核對；真實資料看規則）

use bevy::prelude::*;

use super::tests::test_osm;
use super::tests_signal_sites::{approach, layout_of, pair, site_at};
use super::tests_surface_rules::{assert_markings_on_carriageway, intersection_area, Net};
use super::*;

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-4
}

fn close_pair(a: (f32, f32), b: (f32, f32)) -> bool {
    close(a.0, b.0) && close(a.1, b.1)
}

/// 斑馬線剛好是這幾塊（不看順序）：(路的方向, 沿路範圍, 橫向範圍)
fn assert_zebras(site: &SignalSite, want: &[(RoadAxis, (f32, f32), (f32, f32))]) {
    assert_eq!(site.zebras.len(), want.len(), "{:?}", site.zebras);
    for &(axis, along, across) in want {
        assert!(
            site.zebras.iter().any(|z| z.axis == axis
                && close_pair(z.along, along)
                && close_pair(z.across, across)),
            "沒有 {axis:?} 沿路 {along:?} 橫向 {across:?} 的斑馬線：{:?}",
            site.zebras
        );
    }
}

/// 標線不畫的範圍剛好是這幾段（不看順序）：(路的方向, 路中線, 沿路範圍)
fn assert_gaps(site: &SignalSite, want: &[(RoadAxis, f32, (f32, f32))]) {
    assert_eq!(site.gaps.len(), want.len(), "{:?}", site.gaps);
    for &(axis, road_at, along) in want {
        assert!(
            site.gaps
                .iter()
                .any(|g| g.axis == axis && close(g.road_at, road_at) && close_pair(g.along, along)),
            "沒有 {axis:?} {road_at} 沿路 {along:?} 的切斷：{:?}",
            site.gaps
        );
    }
}

fn close_rect(a: Rect, b: Rect) -> bool {
    a.min.distance(b.min) < 1e-4 && a.max.distance(b.max) < 1e-4
}

/// 所有號誌點的停止線
fn stop_lines(sites: &[SignalSite]) -> Vec<Rect> {
    sites
        .iter()
        .flat_map(|s| &s.approaches)
        .flat_map(Approach::stop_lines)
        .collect()
}

/// 標線裡扣掉停止線的部分（車道線、雙黃線、邊線）
fn lane_lines(layout: &MapLayout, sites: &[SignalSite]) -> Vec<Rect> {
    let stops = stop_lines(sites);
    layout
        .lane_markings()
        .into_iter()
        .map(|m| m.rect)
        .filter(|r| !stops.iter().any(|s| close_rect(*s, *r)))
        .collect()
}

/// 西路（X −54～−46）上、這段 Z 範圍內的標線
fn on_west_road(lines: &[Rect], z_lo: f32, z_hi: f32) -> Vec<Rect> {
    lines
        .iter()
        .copied()
        .filter(|r| r.min.x >= -54.0 && r.max.x <= -46.0 && r.min.y >= z_lo && r.max.y <= z_hi)
        .collect()
}

const NS: RoadAxis = RoadAxis::NorthSouth;
const EW: RoadAxis = RoadAxis::EastWest;

// ============================================================================
// 斑馬線與切斷的範圍
// ============================================================================

#[test]
fn junction_has_a_zebra_on_every_carriageway_arm_from_the_cross_curb_outward() {
    // 西路（路寬 X −56～−44，車行道 −54～−46）×北街（路寬 Z −56～−44，車行道 −54～−46），都雙向：
    // 四邊各一條，內緣在交會路的路緣、往外 5 m，橫跨整個路寬；切斷從斑馬線內緣到停止線上游邊（6.4 m）
    let layout = layout_of(&test_osm());
    let sites = layout.signal_sites();
    let site = site_at(&sites, -50.0, -50.0);
    assert_zebras(
        site,
        &[
            (NS, (-59.0, -54.0), (-56.0, -44.0)),
            (NS, (-46.0, -41.0), (-56.0, -44.0)),
            (EW, (-59.0, -54.0), (-56.0, -44.0)),
            (EW, (-46.0, -41.0), (-56.0, -44.0)),
        ],
    );
    assert_gaps(
        site,
        &[
            (NS, -50.0, (-60.4, -54.0)),
            (NS, -50.0, (-46.0, -39.6)),
            (EW, -50.0, (-60.4, -54.0)),
            (EW, -50.0, (-46.0, -39.6)),
        ],
    );
}

#[test]
fn one_way_exit_has_a_zebra_but_no_stop_line_so_its_gap_ends_at_the_zebra() {
    // 西路單行往南：南邊是開出去的那一側，照樣畫斑馬線，切斷只到斑馬線外緣
    let mut osm = test_osm();
    osm.roads[0].oneway = Some(OneWay::Increasing);
    let layout = layout_of(&osm);
    let sites = layout.signal_sites();
    let site = site_at(&sites, -50.0, -50.0);
    assert_eq!(site.zebras.len(), 4, "{:?}", site.zebras);
    assert_gaps(
        site,
        &[
            (NS, -50.0, (-60.4, -54.0)),
            (NS, -50.0, (-46.0, -41.0)),
            (EW, -50.0, (-60.4, -54.0)),
            (EW, -50.0, (-46.0, -39.6)),
        ],
    );
}

#[test]
fn pedestrian_arm_gets_no_zebra_and_the_others_start_at_its_facade() {
    // 短街（徒步街，X −5～5）接到北街：短街那一邊不畫；北街兩邊的斑馬線從短街的立面線起算
    let mut osm = test_osm();
    osm.signal_junctions.push(pair("短街", "北街"));
    let layout = layout_of(&osm);
    let sites = layout.signal_sites();
    let site = site_at(&sites, 0.0, -50.0);
    assert_zebras(
        site,
        &[
            (EW, (-10.0, -5.0), (-56.0, -44.0)),
            (EW, (5.0, 10.0), (-56.0, -44.0)),
        ],
    );
    assert_gaps(
        site,
        &[(EW, -50.0, (-11.4, -5.0)), (EW, -50.0, (5.0, 11.4))],
    );
}

#[test]
fn crossing_signal_has_a_zebra_on_each_side_of_the_pedestrian_street_mouth() {
    // 西巷（徒步街，Z 76～84）橫過西路：街口兩側在西路上各一條，街口本身不畫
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
    assert_zebras(
        site,
        &[
            (NS, (71.0, 76.0), (-56.0, -44.0)),
            (NS, (84.0, 89.0), (-56.0, -44.0)),
        ],
    );
    assert_gaps(
        site,
        &[(NS, -50.0, (69.6, 76.0)), (NS, -50.0, (84.0, 90.4))],
    );
}

#[test]
fn midblock_zebra_is_centred_on_its_spot_with_a_stop_line_each_way() {
    // 北街 X 20：斑馬線 17.5～22.5；兩邊都有車開進來，切斷到兩條停止線的上游邊
    let mut osm = test_osm();
    osm.midblock_signals.push(MidblockSignalSpec {
        street: "北街".to_string(),
        at: 20.0,
    });
    let layout = layout_of(&osm);
    let sites = layout.signal_sites();
    let site = site_at(&sites, 20.0, -50.0);
    assert_zebras(site, &[(EW, (17.5, 22.5), (-56.0, -44.0))]);
    assert_gaps(site, &[(EW, -50.0, (16.1, 23.9))]);
}

#[test]
fn one_way_midblock_gap_reaches_only_the_upstream_stop_line() {
    // 西路單行往南、Z 20：只有北邊有停止線，切斷 16.1～22.5
    let mut osm = test_osm();
    osm.roads[0].oneway = Some(OneWay::Increasing);
    osm.midblock_signals.push(MidblockSignalSpec {
        street: "西路".to_string(),
        at: 20.0,
    });
    let layout = layout_of(&osm);
    let sites = layout.signal_sites();
    let site = site_at(&sites, -50.0, 20.0);
    assert_zebras(site, &[(NS, (17.5, 22.5), (-56.0, -44.0))]);
    assert_gaps(site, &[(NS, -50.0, (16.1, 22.5))]);
}

// ============================================================================
// 停止線、條紋
// ============================================================================

#[test]
fn stop_line_is_0_4m_deep_downstream_of_where_cars_stop() {
    // 西路×北街：往南停在 Z −60.4，線在 −60.4～−60.0；往北停在 −39.6，線在 −40.0～−39.6；
    // 往東停在 X −60.4，線沿 X −60.4～−60.0、橫跨南半邊
    let layout = layout_of(&test_osm());
    let sites = layout.signal_sites();
    let site = site_at(&sites, -50.0, -50.0);
    let cases = [
        (Side::South, Rect::new(-53.9, -60.4, -50.25, -60.0)),
        (Side::North, Rect::new(-49.75, -40.0, -46.1, -39.6)),
        (Side::East, Rect::new(-60.4, -49.75, -60.0, -46.1)),
        (Side::West, Rect::new(-40.0, -53.9, -39.6, -50.25)),
    ];
    for (heading, want) in cases {
        let lines = approach(site, heading).stop_lines();
        assert_eq!(lines.len(), 1, "往 {heading:?}：{lines:?}");
        assert!(
            close_rect(lines[0], want),
            "往 {heading:?}：{lines:?} ≠ {want:?}"
        );
    }
}

#[test]
fn zebra_stripes_are_half_a_metre_wide_and_centred_across_the_road() {
    // 路寬 12 m：12 條，間隔 0.5 m，以路中線對稱；每條沿路是整條斑馬線的深度
    let ns = Zebra {
        axis: NS,
        along: (-59.0, -54.0),
        across: (-56.0, -44.0),
    };
    let stripes = ns.stripes();
    assert_eq!(stripes.len(), 12);
    assert!(
        close_rect(stripes[0], Rect::new(-55.75, -59.0, -55.25, -54.0)),
        "{stripes:?}"
    );
    assert!(
        close_rect(stripes[11], Rect::new(-44.75, -59.0, -44.25, -54.0)),
        "{stripes:?}"
    );
    // 東西向的路：條紋沿 Z 排開、沿 X 長 5 m
    let ew = Zebra {
        axis: EW,
        along: (17.5, 22.5),
        across: (-56.0, -44.0),
    };
    let stripes = ew.stripes();
    assert_eq!(stripes.len(), 12);
    assert!(
        close_rect(stripes[0], Rect::new(17.5, -55.75, 22.5, -55.25)),
        "{stripes:?}"
    );
}

// ============================================================================
// 標線切斷
// ============================================================================

#[test]
fn lane_markings_stop_at_the_stop_line_and_resume_past_the_zebra() {
    // 西路北邊的標線（邊線、雙黃線是實線）停在停止線的上游邊 −60.4；
    // 單行往南時，南邊開出去那一側沒有停止線，標線從斑馬線外緣 −41 接著畫
    let mut osm = test_osm();
    osm.roads[0].oneway = Some(OneWay::Increasing);
    let layout = layout_of(&osm);
    let sites = layout.signal_sites();
    let lines = lane_lines(&layout, &sites);
    let north = on_west_road(&lines, -100.0, -54.0);
    let last = north
        .iter()
        .map(|r| r.max.y)
        .fold(f32::NEG_INFINITY, f32::max);
    assert!(close(last, -60.4), "北邊的標線到 {last}：{north:?}");
    let south = on_west_road(&lines, -46.0, 100.0);
    let first = south.iter().map(|r| r.min.y).fold(f32::INFINITY, f32::min);
    assert!(close(first, -41.0), "南邊的標線從 {first} 起：{south:?}");
    // 只切這條路：同樣東西向的南街（車行道 Z 46～54），在北街切斷的 X −60.4～−54 照樣有標線
    assert!(
        lines
            .iter()
            .any(|r| r.min.x <= -58.0 && r.max.x >= -58.0 && r.min.y >= 46.0 && r.max.y <= 54.0),
        "南街在 X −58 沒有標線"
    );
    // 停止線也是標線
    let markings = layout.lane_markings();
    for stop in stop_lines(&sites) {
        assert!(
            markings
                .iter()
                .any(|m| m.color == MarkingColor::White && close_rect(m.rect, stop)),
            "停止線 {stop:?} 沒畫"
        );
    }
}

#[test]
fn midblock_cuts_every_line_across_its_zebra_and_stop_lines() {
    // 北街 X 20：16.1～23.9 整個路寬沒有車道線、雙黃線、邊線，前後都接著畫
    let mut osm = test_osm();
    osm.midblock_signals.push(MidblockSignalSpec {
        street: "北街".to_string(),
        at: 20.0,
    });
    let layout = layout_of(&osm);
    let sites = layout.signal_sites();
    let lines: Vec<Rect> = lane_lines(&layout, &sites)
        .into_iter()
        .filter(|r| r.min.y >= -54.0 && r.max.y <= -46.0)
        .collect();
    let gap = Rect::new(16.1, -56.0, 23.9, -44.0);
    assert!(
        lines.iter().all(|r| intersection_area(*r, gap) < 1e-6),
        "{:?}",
        lines
            .iter()
            .filter(|r| intersection_area(**r, gap) >= 1e-6)
            .collect::<Vec<_>>()
    );
    // 實線停在兩邊的停止線：北街的邊線、雙黃線都在 16.1 結束、23.9 開始
    assert!(lines.iter().any(|r| close(r.max.x, 16.1)), "{lines:?}");
    assert!(lines.iter().any(|r| close(r.min.x, 23.9)), "{lines:?}");
}

// ============================================================================
// 真實的西門町
// ============================================================================

/// 整條斑馬線的範圍
fn zebra_rect(zebra: &Zebra) -> Rect {
    match zebra.axis {
        RoadAxis::NorthSouth => {
            Rect::new(zebra.across.0, zebra.along.0, zebra.across.1, zebra.along.1)
        }
        RoadAxis::EastWest => {
            Rect::new(zebra.along.0, zebra.across.0, zebra.along.1, zebra.across.1)
        }
    }
}

#[test]
fn ximending_zebras_stay_off_pedestrian_streets() {
    let layout = ximending_layout();
    let sites = layout.signal_sites();
    for zebra in sites.iter().flat_map(|s| &s.zebras) {
        for seg in layout
            .segments
            .iter()
            .filter(|s| s.kind == RoadKind::Pedestrian)
        {
            assert!(
                !rects_overlap(zebra_rect(zebra), segment_rect(seg)),
                "斑馬線 {zebra:?} 壓到徒步街 {}",
                seg.street
            );
        }
    }
}

#[test]
fn ximending_has_no_lane_lines_on_zebras_or_between_them_and_stop_lines() {
    // 範圍不從 gaps 拿（被測的就是它）：每條斑馬線本身，加上每個開進來的方向從停止線上游邊到
    // 斑馬線外緣（沿路 STOP_LINE_WIDTH＋STOP_LINE_GAP），都是那條路的整個路寬
    let layout = ximending_layout();
    let sites = layout.signal_sites();
    let lines = lane_lines(&layout, &sites);
    let mut regions: Vec<Rect> = sites
        .iter()
        .flat_map(|s| &s.zebras)
        .map(zebra_rect)
        .collect();
    for a in sites.iter().flat_map(|s| &s.approaches) {
        let seg = &layout.segments[a.segment];
        let s = match a.heading {
            Side::South | Side::East => 1.0,
            Side::North | Side::West => -1.0,
        };
        let end = a.stop_at + s * (STOP_LINE_WIDTH + STOP_LINE_GAP);
        let along = (a.stop_at.min(end), a.stop_at.max(end));
        let across = (seg.at - seg.width / 2.0, seg.at + seg.width / 2.0);
        regions.push(match seg.axis {
            RoadAxis::NorthSouth => Rect::new(across.0, along.0, across.1, along.1),
            RoadAxis::EastWest => Rect::new(along.0, across.0, along.1, across.1),
        });
    }
    assert_eq!(regions.len(), 58 + 39);
    for region in &regions {
        let inside: Vec<&Rect> = lines
            .iter()
            .filter(|r| intersection_area(**r, *region) > 1e-6)
            .collect();
        assert!(inside.is_empty(), "{region:?} 裡有標線：{inside:?}");
    }
    // 每個號誌點的切斷和斑馬線一對一、順序相同，切斷包住它的斑馬線
    for site in &sites {
        assert_eq!(site.gaps.len(), site.zebras.len(), "{site:?}");
        for (gap, zebra) in site.gaps.iter().zip(&site.zebras) {
            assert!(
                gap.axis == zebra.axis
                    && gap.along.0 <= zebra.along.0 + 1e-4
                    && gap.along.1 >= zebra.along.1 - 1e-4,
                "{gap:?} 沒包住 {zebra:?}"
            );
        }
    }
}

#[test]
fn ximending_markings_and_stop_lines_lie_on_carriageways() {
    let layout = ximending_layout();
    let markings = layout.lane_markings();
    // 停止線都在標線裡（不然下面的檢查看不到它們）
    for stop in stop_lines(&layout.signal_sites()) {
        assert!(
            markings
                .iter()
                .any(|m| m.color == MarkingColor::White && close_rect(m.rect, stop)),
            "停止線 {stop:?} 不在標線裡"
        );
    }
    let net = Net::from_layout(&layout);
    assert_markings_on_carriageway(&net, &layout.road_surfaces(), &markings);
}

#[test]
fn zebras_start_at_the_cross_streets_carriageway_even_where_one_side_is_pedestrian() {
    // 中華路×武昌街：武昌街西側是徒步段、東側是車行段（車行道 Z −86.7～−77.7，立面線 −88.7、−75.7）。
    // 中華路上的兩條從武昌街車行道的邊往外 5 m，不是從立面線；停止線跟著在 6.4 m 外。
    // 武昌街東側那一條從中華路車行道的東緣（X 124.8）往外，橫跨武昌街整個路寬；西側是徒步段，不畫
    let layout = ximending_layout();
    let sites = layout.signal_sites();
    let site = site_at(&sites, 102.8, -82.2);
    assert_zebras(
        site,
        &[
            (NS, (-91.7, -86.7), (63.55, 142.05)),
            (NS, (-77.7, -72.7), (63.55, 142.05)),
            (EW, (124.8, 129.8), (-88.7, -75.7)),
        ],
    );
    assert!(close(approach(site, Side::South).stop_at, -93.1));
    assert!(close(approach(site, Side::North).stop_at, -71.3));
}

#[test]
fn ximending_signal_sites_keep_their_zebras_and_stop_lines_apart() {
    // 讀檔檢查只看路口方塊；斑馬線與停止線伸出方塊外，另外看不同號誌點的切斷範圍互不重疊
    let layout = ximending_layout();
    let sites = layout.signal_sites();
    for (i, a) in sites.iter().enumerate() {
        for b in &sites[i + 1..] {
            for (ga, gb) in a
                .gaps
                .iter()
                .flat_map(|ga| b.gaps.iter().map(move |gb| (ga, gb)))
            {
                let same_road = ga.axis == gb.axis && close(ga.road_at, gb.road_at);
                let overlap = ga.along.1.min(gb.along.1) - ga.along.0.max(gb.along.0);
                assert!(
                    !same_road || overlap <= JUNCTION_EPSILON,
                    "{:?} 的 {ga:?} 和 {:?} 的 {gb:?} 重疊",
                    a.center,
                    b.center
                );
            }
        }
    }
}

#[test]
fn ximending_zebras_and_stop_lines_count() {
    // 路口 14 個：56 邊扣掉 4 個徒步街那一邊，52 條斑馬線＝35 個開進來的方向＋17 個單行開出去的邊；
    // 行人穿越 2 個：街口兩側各一條，4 條；路段中間 2 條。
    // 停止線：39 個開進來的方向，中華路的每一塊車行道各一條，共 45 條
    let layout = ximending_layout();
    let sites = layout.signal_sites();
    let zebras = |kind| -> usize {
        sites
            .iter()
            .filter(|s| s.kind == kind)
            .map(|s| s.zebras.len())
            .sum()
    };
    assert_eq!(zebras(SignalKind::Junction), 52);
    assert_eq!(zebras(SignalKind::Crossing), 4);
    assert_eq!(zebras(SignalKind::Midblock), 2);
    let approaches: Vec<&Approach> = sites.iter().flat_map(|s| &s.approaches).collect();
    assert_eq!(approaches.len(), 39);
    assert_eq!(stop_lines(&sites).len(), 45);
    // 每一條斑馬線一段切斷
    assert!(sites.iter().all(|s| s.gaps.len() == s.zebras.len()));
}
