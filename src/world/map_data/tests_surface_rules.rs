//! 拼路面與標線的規則檢查（不重疊、蓋在路裡面、沒有縫、人行道與車行道之間隔著路緣石、車道連得通、
//! 標線在車行道上、邊線跟著路緣），和合成路口測試共用的輔助函式

use bevy::prelude::*;

use super::*;

/// 浮點比較的容差
pub(super) const EPS: f32 = 1e-3;

/// 只給人行道寬的車行段
pub(super) fn with_sidewalk(
    seg: RoadSegmentSpec,
    sidewalk: f32,
) -> (RoadSegmentSpec, Option<SectionSpec>) {
    let spec = SectionSpec {
        street: seg.street.clone(),
        sidewalk: Some(sidewalk),
        bands: None,
    };
    (seg, Some(spec))
}

/// 逐條給的車行段
pub(super) fn with_bands(
    seg: RoadSegmentSpec,
    bands: Vec<BandSpec>,
) -> (RoadSegmentSpec, Option<SectionSpec>) {
    let spec = SectionSpec {
        street: seg.street.clone(),
        sidewalk: None,
        bands: Some(bands),
    };
    (seg, Some(spec))
}

/// 一張只有路的合成路網
pub(super) struct Net {
    pub(super) segments: Vec<RoadSegmentSpec>,
    pub(super) sections: Vec<Section>,
    pub(super) crossings: Vec<Crossing>,
}

impl Net {
    pub(super) fn new(roads: Vec<(RoadSegmentSpec, Option<SectionSpec>)>) -> Self {
        let sections = roads
            .iter()
            .map(|(seg, spec)| resolve_section(seg, spec.as_ref()))
            .collect();
        let segments: Vec<RoadSegmentSpec> = roads.into_iter().map(|(seg, _)| seg).collect();
        let crossings = find_crossings(&segments).expect("交會要判得出來");
        Self {
            segments,
            sections,
            crossings,
        }
    }

    pub(super) fn from_layout(layout: &MapLayout) -> Self {
        Self {
            segments: layout.segments.clone(),
            sections: layout.sections.clone(),
            crossings: layout.crossings.clone(),
        }
    }

    pub(super) fn surfaces(&self) -> Vec<Surface> {
        road_surfaces(&self.segments, &self.sections, &self.crossings)
    }

    pub(super) fn markings(&self) -> Vec<Marking> {
        lane_markings(&self.segments, &self.sections, &self.crossings, &[])
    }

    /// 四條規則都要成立（蓋滿與標線各分成兩個函式），人行道、分隔島和車行道之間隔著路緣石
    pub(super) fn check_rules(&self) {
        let surfaces = self.surfaces();
        assert_no_overlap(&surfaces);
        assert_inside_the_roads(&self.segments, &surfaces);
        assert_no_gaps(&self.segments, &surfaces);
        assert_curb_between_walkways_and_carriageways(&surfaces);
        assert_lanes_connected(&self.segments, &self.sections, &surfaces);
        let markings = self.markings();
        assert_markings_on_carriageway(self, &surfaces, &markings);
        assert_edge_lines_follow_curbs(self, &surfaces, &markings);
    }
}

/// 面積用 f64 從四個座標算：f32 先相減再加總，大塊路面會累積到 0.01 m² 的誤差
pub(super) fn area(r: Rect) -> f64 {
    let w = (f64::from(r.max.x) - f64::from(r.min.x)).max(0.0);
    let h = (f64::from(r.max.y) - f64::from(r.min.y)).max(0.0);
    w * h
}

pub(super) fn intersection_area(a: Rect, b: Rect) -> f64 {
    area(a.intersect(b))
}

pub(super) fn describe(s: &Surface) -> String {
    format!(
        "{:?} x {:.2}～{:.2} z {:.2}～{:.2}",
        s.kind, s.rect.min.x, s.rect.max.x, s.rect.min.y, s.rect.max.y
    )
}

/// 規則 1：任兩塊路面不重疊
pub(super) fn assert_no_overlap(surfaces: &[Surface]) {
    let mut clashes = Vec::new();
    for (i, a) in surfaces.iter().enumerate() {
        for b in &surfaces[i + 1..] {
            if intersection_area(a.rect, b.rect) > 1e-4 {
                clashes.push(format!("{} ⨯ {}", describe(a), describe(b)));
            }
        }
    }
    assert!(clashes.is_empty(), "重疊的路面：{clashes:#?}");
}

/// 一組矩形的聯集面積：座標壓縮後逐格加
pub(super) fn union_area(rects: &[Rect]) -> f64 {
    let mut xs: Vec<f32> = rects.iter().flat_map(|r| [r.min.x, r.max.x]).collect();
    let mut zs: Vec<f32> = rects.iter().flat_map(|r| [r.min.y, r.max.y]).collect();
    xs.sort_by(f32::total_cmp);
    zs.sort_by(f32::total_cmp);
    xs.dedup();
    zs.dedup();
    let mut total = 0.0;
    for x in xs.windows(2) {
        for z in zs.windows(2) {
            let centre = Vec2::new(f32::midpoint(x[0], x[1]), f32::midpoint(z[0], z[1]));
            if rects.iter().any(|r| r.contains(centre)) {
                total += (f64::from(x[1]) - f64::from(x[0])) * (f64::from(z[1]) - f64::from(z[0]));
            }
        }
    }
    total
}

/// 規則 2 的「不多」：每一塊都在路段的聯集裡（延伸進路口的車行道跨兩段路）
pub(super) fn assert_inside_the_roads(segments: &[RoadSegmentSpec], surfaces: &[Surface]) {
    let roads: Vec<Rect> = segments.iter().map(segment_rect).collect();
    for s in surfaces {
        assert!(
            s.rect.width() > 0.0 && s.rect.height() > 0.0,
            "空的路面 {}",
            describe(s)
        );
        let pieces: Vec<Rect> = roads
            .iter()
            .map(|r| r.intersect(s.rect))
            .filter(|r| !r.is_empty())
            .collect();
        assert!(
            (union_area(&pieces) - area(s.rect)).abs() < 1e-4,
            "{} 有一部分不在路上",
            describe(s)
        );
    }
}

/// 規則 2 的「不少」：每段路的範圍逐格看（座標壓縮成格子），每一格都有路面蓋住。
/// 浮點誤差造成、窄於 1 mm 的細縫不算；一個路緣石轉角（0.2 × 0.2）沒蓋到就會被抓到
pub(super) fn assert_no_gaps(segments: &[RoadSegmentSpec], surfaces: &[Surface]) {
    let mut gaps = Vec::new();
    for road in segments.iter().map(segment_rect) {
        let near: Vec<Rect> = surfaces
            .iter()
            .map(|s| s.rect)
            .filter(|r| !r.intersect(road).is_empty())
            .collect();
        let cuts = |lo: f32, hi: f32, edges: &dyn Fn(&Rect) -> [f32; 2]| {
            let mut v: Vec<f32> = near
                .iter()
                .flat_map(edges)
                .filter(|c| (lo..=hi).contains(c))
                .chain([lo, hi])
                .collect();
            v.sort_by(f32::total_cmp);
            v.dedup();
            v
        };
        let xs = cuts(road.min.x, road.max.x, &|r| [r.min.x, r.max.x]);
        let zs = cuts(road.min.y, road.max.y, &|r| [r.min.y, r.max.y]);
        for x in xs.windows(2).filter(|x| x[1] - x[0] > 1e-3) {
            for z in zs.windows(2).filter(|z| z[1] - z[0] > 1e-3) {
                let centre = Vec2::new(f32::midpoint(x[0], x[1]), f32::midpoint(z[0], z[1]));
                if !near.iter().any(|r| r.contains(centre)) {
                    gaps.push(format!(
                        "x {:.2}～{:.2} z {:.2}～{:.2}",
                        x[0], x[1], z[0], z[1]
                    ));
                }
            }
        }
    }
    assert!(gaps.is_empty(), "沒有路面蓋住的地方：{gaps:#?}");
}

/// 人行道、分隔島和車行道之間一定隔著路緣石：兩種路面不共用一段邊
pub(super) fn assert_curb_between_walkways_and_carriageways(surfaces: &[Surface]) {
    use SurfaceKind::{Carriageway, Island, Sidewalk};
    let shares_an_edge = |a: Rect, b: Rect| {
        let along_x = a.max.x.min(b.max.x) - a.min.x.max(b.min.x);
        let along_z = a.max.y.min(b.max.y) - a.min.y.max(b.min.y);
        let touch_x = (a.max.x - b.min.x).abs() < EPS || (b.max.x - a.min.x).abs() < EPS;
        let touch_z = (a.max.y - b.min.y).abs() < EPS || (b.max.y - a.min.y).abs() < EPS;
        (touch_x && along_z > EPS) || (touch_z && along_x > EPS)
    };
    let mut bare = Vec::new();
    for walk in surfaces
        .iter()
        .filter(|s| matches!(s.kind, Sidewalk | Island))
    {
        for road in surfaces.iter().filter(|s| s.kind == Carriageway) {
            if shares_an_edge(walk.rect, road.rect) {
                bare.push(format!("{} ⨯ {}", describe(walk), describe(road)));
            }
        }
    }
    assert!(bare.is_empty(), "沒隔著路緣石：{bare:#?}");
}

pub(super) fn on_carriageway(surfaces: &[Surface], p: Vec2) -> bool {
    surfaces
        .iter()
        .any(|s| s.kind == SurfaceKind::Carriageway && s.rect.inflate(EPS).contains(p))
}

/// 一段車行段的車道要延伸到哪裡（由路段資料直接算，不用拼路面的結果）：端點停在另一段車行段的
/// 立面線上時，延伸到那一段那一側最外面那塊車行道的邊緣
pub(super) fn lane_extent(
    segments: &[RoadSegmentSpec],
    sections: &[Section],
    i: usize,
) -> (f32, f32) {
    let seg = &segments[i];
    let (c0, c1) = (seg.at - seg.width / 2.0, seg.at + seg.width / 2.0);
    let (mut from, mut to) = (seg.from, seg.to);
    for (j, other) in segments.iter().enumerate() {
        if other.axis == seg.axis || other.kind != RoadKind::Asphalt {
            continue;
        }
        let side_by_side = c1.min(other.to) - c0.max(other.from) > EPS;
        let (lo, hi) = (other.at - other.width / 2.0, other.at + other.width / 2.0);
        let carriageways: Vec<&Band> = sections[j]
            .bands
            .iter()
            .filter(|b| matches!(b.kind, BandKind::Carriageway { .. }))
            .collect();
        if side_by_side && (seg.to - lo).abs() < EPS {
            to = carriageways[0].lo;
        }
        if side_by_side && (seg.from - hi).abs() < EPS {
            from = carriageways[carriageways.len() - 1].hi;
        }
    }
    (from, to)
}

/// 規則 3：車道連得通：每一線車道的中心線，連同延伸進路口的部分，每 0.5 m 一點都落在車行道上
pub(super) fn assert_lanes_connected(
    segments: &[RoadSegmentSpec],
    sections: &[Section],
    surfaces: &[Surface],
) {
    let mut gaps = Vec::new();
    for (i, (seg, section)) in segments.iter().zip(sections).enumerate() {
        if seg.kind != RoadKind::Asphalt {
            continue;
        }
        let (from, to) = lane_extent(segments, sections, i);
        for lane in section.lanes() {
            let mut along = from;
            loop {
                let p = match seg.axis {
                    RoadAxis::NorthSouth => Vec2::new(lane.center(), along),
                    RoadAxis::EastWest => Vec2::new(along, lane.center()),
                };
                if !on_carriageway(surfaces, p) {
                    gaps.push(format!(
                        "{} #{i} 的車道 {:.2} 在 {p} 斷了",
                        seg.street,
                        lane.center()
                    ));
                    break;
                }
                if along >= to {
                    break;
                }
                along = (along + 0.5).min(to);
            }
        }
    }
    assert!(gaps.is_empty(), "{gaps:#?}");
}

/// 標線的長邊沿哪一軸
pub(super) fn marking_axis(m: &Marking) -> RoadAxis {
    if m.rect.height() > m.rect.width() {
        RoadAxis::NorthSouth
    } else {
        RoadAxis::EastWest
    }
}

/// 規則 4：每一條標線都整條落在車行道上；要切斷的範圍內沒有標線：
/// 交會路方向的標線不進路口方塊，主路被交會路車行道碰到的那幾塊，在交會路車行道的範圍內沒有車道線
/// （兩側的邊線另由 [`assert_edge_lines_follow_curbs`] 看）
pub(super) fn assert_markings_on_carriageway(
    net: &Net,
    surfaces: &[Surface],
    markings: &[Marking],
) {
    let carriageway: Vec<Rect> = surfaces
        .iter()
        .filter(|s| s.kind == SurfaceKind::Carriageway)
        .map(|s| s.rect)
        .collect();
    for m in markings {
        let covered: f64 = carriageway
            .iter()
            .map(|&r| intersection_area(m.rect, r))
            .sum();
        assert!(
            (covered - area(m.rect)).abs() < 1e-5 * area(m.rect).max(1.0),
            "標線 {:?} 有一部分不在車行道上",
            m.rect
        );
    }
    let to_rect = |axis: RoadAxis, c: (f32, f32), a: (f32, f32)| match axis {
        RoadAxis::NorthSouth => Rect::new(c.0, a.0, c.1, a.1),
        RoadAxis::EastWest => Rect::new(a.0, c.0, a.1, c.1),
    };
    for c in &net.crossings {
        let (main, other) = (&net.segments[c.main], &net.segments[c.other]);
        let m_across = (main.at - main.width / 2.0, main.at + main.width / 2.0);
        let o_across = (other.at - other.width / 2.0, other.at + other.width / 2.0);
        let junction_box = to_rect(other.axis, o_across, m_across);
        for m in markings {
            assert!(
                !(marking_axis(m) == other.axis && intersection_area(m.rect, junction_box) > 0.0),
                "{} 的標線 {:?} 進了和 {} 的路口",
                other.street,
                m.rect,
                main.street
            );
        }
        // 交會路的車行道伸進主路的範圍（主路的橫向座標）；徒步街彼此交會時主路沒有車行道
        let m_section = &net.sections[c.main];
        let Some(span) = m_section.carriageway_span() else {
            continue;
        };
        let reach = match c.entry {
            Entry::Through => m_across,
            Entry::FromLow => (m_across.0, span.0),
            Entry::FromHigh => (span.1, m_across.1),
        };
        for band in &m_section.bands {
            let touched = band.lo <= reach.1 + EPS && band.hi >= reach.0 - EPS;
            if !matches!(band.kind, BandKind::Carriageway { .. }) || !touched {
                continue;
            }
            for o_band in net.sections[c.other]
                .bands
                .iter()
                .filter(|b| matches!(b.kind, BandKind::Carriageway { .. }))
            {
                let strip = EDGE_LINE_INSET + WHITE_LINE_WIDTH;
                let zone = to_rect(
                    main.axis,
                    (band.lo + strip, band.hi - strip),
                    (o_band.lo, o_band.hi),
                );
                for m in markings {
                    assert!(
                        intersection_area(m.rect, zone) <= 0.0,
                        "{} 的標線 {:?} 擋在 {} 接進來的地方",
                        main.street,
                        m.rect,
                        other.street
                    );
                }
            }
        }
    }
}

/// 規則 4 之二：邊線跟著路緣石。每塊車行道的兩側，旁邊是路緣石的地方畫白色邊線，不是的地方
/// （交會路的車行道從旁邊接進來、人行道與分隔島斷開）不畫。交會路在主路路寬內的那一段不看，
/// 那裡由規則 4 的「不進路口方塊」管
pub(super) fn assert_edge_lines_follow_curbs(
    net: &Net,
    surfaces: &[Surface],
    markings: &[Marking],
) {
    let edge = EDGE_LINE_INSET + WHITE_LINE_WIDTH / 2.0;
    for (i, (seg, section)) in net.segments.iter().zip(&net.sections).enumerate() {
        let inside_main: Vec<(f32, f32)> = net
            .crossings
            .iter()
            .filter(|c| c.other == i)
            .map(|c| {
                let m = &net.segments[c.main];
                (m.at - m.width / 2.0, m.at + m.width / 2.0)
            })
            .collect();
        let point = |c: f32, a: f32| match seg.axis {
            RoadAxis::NorthSouth => Vec2::new(c, a),
            RoadAxis::EastWest => Vec2::new(a, c),
        };
        for band in section.bands.iter().filter(|b| b.is_carriageway()) {
            let sides = [
                (band.lo + edge, band.lo - CURB_WIDTH / 2.0),
                (band.hi - edge, band.hi + CURB_WIDTH / 2.0),
            ];
            for (line_at, beside) in sides {
                let mut a = seg.from + 0.25;
                while a < seg.to {
                    if !inside_main
                        .iter()
                        .any(|&(lo, hi)| a > lo - EPS && a < hi + EPS)
                    {
                        let curb =
                            kinds_at(surfaces, point(beside, a)).contains(&SurfaceKind::Curb);
                        let line = markings.iter().any(|m| {
                            m.color == MarkingColor::White && m.rect.contains(point(line_at, a))
                        });
                        assert_eq!(
                            line,
                            curb,
                            "{}（{}～{}）沿路 {a}、橫向 {line_at} 的邊線：旁邊{}路緣石",
                            seg.street,
                            seg.from,
                            seg.to,
                            if curb { "是" } else { "不是" }
                        );
                    }
                    a += 0.5;
                }
            }
        }
    }
}

pub(super) fn find(
    surfaces: &[Surface],
    kind: SurfaceKind,
    x0: f32,
    z0: f32,
    x1: f32,
    z1: f32,
) -> bool {
    let want = Rect::new(x0, z0, x1, z1);
    surfaces.iter().any(|s| {
        s.kind == kind
            && (s.rect.min - want.min).length() < EPS
            && (s.rect.max - want.max).length() < EPS
    })
}

pub(super) fn assert_has(
    surfaces: &[Surface],
    kind: SurfaceKind,
    x0: f32,
    z0: f32,
    x1: f32,
    z1: f32,
) {
    assert!(
        find(surfaces, kind, x0, z0, x1, z1),
        "沒有 {kind:?} x {x0}～{x1} z {z0}～{z1}；有：{:#?}",
        surfaces.iter().map(describe).collect::<Vec<_>>()
    );
}

/// 落在某一點上的路面種類
pub(super) fn kinds_at(surfaces: &[Surface], p: Vec2) -> Vec<SurfaceKind> {
    surfaces
        .iter()
        .filter(|s| s.rect.contains(p))
        .map(|s| s.kind)
        .collect()
}
