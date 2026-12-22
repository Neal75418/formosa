//! 拼路面：把路網拆成互不重疊的路面矩形（車行道、人行道、路緣石、分隔島、徒步鋪面）與標線，
//! 生成時只照著畫
//!
//! 兩段路（一南北、一東西）交會時，一條是主路、一條是交會路：
//! - 主路的車行道整段畫；它的人行道、分隔島在交會路的車行道穿過的範圍斷開
//! - 交會路的車行道在主路的車行道範圍內不畫（主路分隔島斷開的地方由它補上），
//!   其他的（人行道、分隔島、徒步鋪面）在主路的整個路寬內不畫
//! - 交會路停在主路的立面線上時，它的車行道延伸到主路那一側最外面那塊車行道的邊緣

use bevy::prelude::*;

use super::file::{RoadAxis, RoadKind, RoadSegmentSpec};
use super::geometry::JUNCTION_EPSILON;
use super::section::{Band, BandKind, Section, CURB_WIDTH};

/// 路面的種類
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SurfaceKind {
    Carriageway,
    Sidewalk,
    /// 人行道、分隔島朝車行道那一邊的路緣石
    Curb,
    /// 分隔島扣掉路緣石的部分
    Island,
    Paving,
}

/// 一塊路面：x 是世界 X、y 是世界 Z
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Surface {
    pub rect: Rect,
    pub kind: SurfaceKind,
}

/// 交會路從哪裡接進主路
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Entry {
    /// 穿過主路的整個路寬
    Through,
    /// 停在主路橫向座標小的那條立面線上（南北向的主路是西側、東西向的是北側）
    FromLow,
    /// 停在主路橫向座標大的那條立面線上
    FromHigh,
}

/// 兩段路的交會：`main`、`other` 是路段的索引
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Crossing {
    pub main: usize,
    pub other: usize,
    pub entry: Entry,
}

/// 標線的顏色
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarkingColor {
    White,
    Yellow,
}

/// 一條標線（虛線的每一段各一條）：x 是世界 X、y 是世界 Z
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Marking {
    pub rect: Rect,
    pub color: MarkingColor,
}

/// 白色標線（車道線、邊線）的寬度
pub const WHITE_LINE_WIDTH: f32 = 0.15;

/// 邊線離車行道邊緣的距離（邊線外側到路緣）
pub const EDGE_LINE_INSET: f32 = 0.1;

/// 中央雙黃線每一條的寬度
pub const YELLOW_LINE_WIDTH: f32 = 0.2;

/// 中央雙黃線每一條的中心離路中線的距離
pub const YELLOW_LINE_OFFSET: f32 = 0.15;

/// 車道虛線：畫 4 m、空 6 m；起點對齊世界座標，各段路的虛線節奏才接得上
pub const DASH_LENGTH: f32 = 4.0;
pub const DASH_PERIOD: f32 = 10.0;

/// 虛線被路口切掉一截後，短於這個長度的就不畫
const MIN_DASH: f32 = 1.0;

/// 路段的橫向範圍（南北向是 X、東西向是 Z）
fn across(seg: &RoadSegmentSpec) -> (f32, f32) {
    (seg.at - seg.width / 2.0, seg.at + seg.width / 2.0)
}

fn overlap_len(a: (f32, f32), b: (f32, f32)) -> f32 {
    a.1.min(b.1) - a.0.max(b.0)
}

/// range 蓋住 inner（容許浮點誤差）
fn covers(range: (f32, f32), inner: (f32, f32)) -> bool {
    range.0 <= inner.0 + JUNCTION_EPSILON && range.1 >= inner.1 - JUNCTION_EPSILON
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() <= JUNCTION_EPSILON
}

/// 橫向範圍 × 沿路範圍 → 世界的矩形
fn to_rect(axis: RoadAxis, (c0, c1): (f32, f32), (a0, a1): (f32, f32)) -> Rect {
    match axis {
        RoadAxis::NorthSouth => Rect::new(c0, a0, c1, a1),
        RoadAxis::EastWest => Rect::new(a0, c0, a1, c1),
    }
}

/// 路網裡每一對交會的路段，與主路、交會路的判定；判不出來的（L 字轉角、停在另一段路面中間）回傳錯誤
pub fn find_crossings(segments: &[RoadSegmentSpec]) -> Result<Vec<Crossing>, Vec<String>> {
    let mut crossings = Vec::new();
    let mut errors = Vec::new();
    for (n, ns) in segments.iter().enumerate() {
        if ns.axis != RoadAxis::NorthSouth {
            continue;
        }
        for (e, ew) in segments.iter().enumerate() {
            if ew.axis != RoadAxis::EastWest {
                continue;
            }
            match crossing_of(segments, n, e) {
                Ok(Some(c)) => crossings.push(c),
                Ok(None) => {}
                Err(reason) => errors.push(reason),
            }
        }
    }
    if errors.is_empty() {
        Ok(crossings)
    } else {
        Err(errors)
    }
}

/// 一段南北向（n）與一段東西向（e）的路：沒有交會是 None
fn crossing_of(
    segments: &[RoadSegmentSpec],
    n: usize,
    e: usize,
) -> Result<Option<Crossing>, String> {
    let (ns, ew) = (&segments[n], &segments[e]);
    let (n_along, n_across) = ((ns.from, ns.to), across(ns));
    let (e_along, e_across) = ((ew.from, ew.to), across(ew));
    // 路面矩形真的疊在一起
    let overlap = overlap_len(n_along, e_across) > JUNCTION_EPSILON
        && overlap_len(e_along, n_across) > JUNCTION_EPSILON;
    // 一段的端點停在另一段的立面線上，而且沿線的範圍有重疊
    let ends_on =
        |end_along: (f32, f32), facade: (f32, f32), across: (f32, f32), other_along: (f32, f32)| {
            (near(end_along.1, facade.0) || near(end_along.0, facade.1))
                && overlap_len(across, other_along) > JUNCTION_EPSILON
        };
    let n_ends_on_e = ends_on(n_along, e_across, n_across, e_along);
    let e_ends_on_n = ends_on(e_along, n_across, e_across, n_along);
    if !(overlap || n_ends_on_e || e_ends_on_n) {
        return Ok(None);
    }
    let name = |i: usize| format!("路段 #{i}（{}）", segments[i].street);
    let l_corner = || {
        format!(
            "{}和{}交會成 L 字轉角，兩段都沒有蓋住整個路口",
            name(n),
            name(e)
        )
    };
    let n_covers = covers(n_along, e_across);
    let e_covers = covers(e_along, n_across);
    let car = |seg: &RoadSegmentSpec| seg.kind == RoadKind::Asphalt;
    if !overlap {
        // 只是停在立面線上：沒有車行道接進來就什麼都不用切
        if !(car(ns) && car(ew)) {
            return Ok(None);
        }
        let (main, other, main_covers) = match (n_ends_on_e, e_ends_on_n) {
            (true, false) => (e, n, e_covers),
            (false, true) => (n, e, n_covers),
            _ => return Err(l_corner()),
        };
        if !main_covers {
            return Err(l_corner());
        }
        let facade = across(&segments[main]);
        let entry = if near(segments[other].to, facade.0) {
            Entry::FromLow
        } else {
            Entry::FromHigh
        };
        return Ok(Some(Crossing { main, other, entry }));
    }
    // 有車行道的路段穿過另一段、停在它遠側的立面線上：資料的路段一律停在近側立面線。照穿過畫，
    // 另一段有車行道時會把遠側的人行道挖成車行道，是徒步街時車行道會橫過整條徒步街、在建築線前斷頭。
    // 停下的那段是徒步街時畫出來和停在近側一樣，不擋。疊在一起時端點不可能落在近側立面線上
    let ends_on_far = |stop: &RoadSegmentSpec, along: (f32, f32), facade: (f32, f32)| {
        car(stop) && (near(along.1, facade.1) || near(along.0, facade.0))
    };
    for (stop, stop_seg, crossed, along, facade) in
        [(n, ns, e, n_along, e_across), (e, ew, n, e_along, n_across)]
    {
        if ends_on_far(stop_seg, along, facade) {
            return Err(format!(
                "{}穿過{}，停在它遠側的立面線上，要停在近側",
                name(stop),
                name(crossed)
            ));
        }
    }
    let main = if car(ns) ^ car(ew) {
        // 車行道和徒步街：一律是有車行道的那條
        if car(ns) {
            n
        } else {
            e
        }
    } else {
        match (n_covers, e_covers) {
            // 兩條都蓋住才比寬，一樣寬取南北向的
            (true, true) => {
                if ew.width > ns.width {
                    e
                } else {
                    n
                }
            }
            (true, false) => n,
            (false, true) => e,
            (false, false) => return Err(l_corner()),
        }
    };
    let other = if main == n { e } else { n };
    let (main_covers, other_covers) = if main == n {
        (n_covers, e_covers)
    } else {
        (e_covers, n_covers)
    };
    if !main_covers {
        return Err(format!("{}停在{}的路面中間", name(main), name(other)));
    }
    if !other_covers {
        return Err(format!("{}停在{}的路面中間", name(other), name(main)));
    }
    Ok(Some(Crossing {
        main,
        other,
        entry: Entry::Through,
    }))
}

/// 沿路方向不畫的一段；`curb`：斷開的那一端朝著交會路的車行道，要補路緣石
#[derive(Debug, Clone, Copy)]
struct Cut {
    lo: f32,
    hi: f32,
    curb: bool,
}

/// 每段路每一條（同斷面的順序）沿路方向不畫的範圍，與車行道的延伸（新的起點, 新的終點）
struct Cuts {
    bands: Vec<Vec<Vec<Cut>>>,
    extended: Vec<(f32, f32)>,
    /// 標線不畫的範圍：(路段, 斷面的第幾條或全部, 範圍)
    markings: Vec<(usize, Option<usize>, (f32, f32))>,
}

fn carriageway_ranges(section: &Section) -> Vec<(f32, f32)> {
    section
        .bands
        .iter()
        .filter(|b| b.is_carriageway())
        .map(|b| (b.lo, b.hi))
        .collect()
}

fn cuts_for(segments: &[RoadSegmentSpec], sections: &[Section], crossings: &[Crossing]) -> Cuts {
    let mut cuts = Cuts {
        bands: sections
            .iter()
            .map(|s| vec![Vec::new(); s.bands.len()])
            .collect(),
        extended: segments.iter().map(|s| (s.from, s.to)).collect(),
        markings: Vec::new(),
    };
    for c in crossings {
        let (m_sec, o_sec) = (&sections[c.main], &sections[c.other]);
        let (m_lo, m_hi) = across(&segments[c.main]);
        let m_cw = carriageway_ranges(m_sec);
        let o_cw = carriageway_ranges(o_sec);
        let span = m_sec.carriageway_span();
        // 交會路的標線在主路的整個路寬內不畫
        cuts.markings.push((c.other, None, (m_lo, m_hi)));
        // 主路被交會路的車行道碰到的那幾條：(條的範圍判斷)
        let touched: Box<dyn Fn(f32, f32) -> bool> = match (c.entry, span) {
            (Entry::Through, _) | (_, None) => Box::new(|_, _| true),
            (Entry::FromLow, Some((first, _))) => {
                Box::new(move |_, hi| hi <= first + JUNCTION_EPSILON)
            }
            (Entry::FromHigh, Some((_, last))) => {
                Box::new(move |lo, _| lo >= last - JUNCTION_EPSILON)
            }
        };
        match (c.entry, span) {
            (Entry::Through, _) | (_, None) => {
                for (k, band) in o_sec.bands.iter().enumerate() {
                    if band.is_carriageway() {
                        for &(lo, hi) in &m_cw {
                            cuts.bands[c.other][k].push(Cut {
                                lo,
                                hi,
                                curb: false,
                            });
                        }
                    } else {
                        cuts.bands[c.other][k].push(Cut {
                            lo: m_lo,
                            hi: m_hi,
                            curb: false,
                        });
                    }
                }
            }
            (Entry::FromLow, Some((first, _))) => cuts.extended[c.other].1 = first,
            (Entry::FromHigh, Some((_, last))) => cuts.extended[c.other].0 = last,
        }
        for (k, band) in m_sec.bands.iter().enumerate() {
            match band.kind {
                BandKind::Sidewalk | BandKind::Island if touched(band.lo, band.hi) => {
                    for &(lo, hi) in &o_cw {
                        cuts.bands[c.main][k].push(Cut { lo, hi, curb: true });
                    }
                }
                BandKind::Carriageway { .. } => {
                    // 主路的標線：被交會路的車行道碰到的那塊，在交會路車行道的範圍內不畫
                    let reached = match (c.entry, span) {
                        (Entry::FromLow, Some((first, _))) => near(band.lo, first),
                        (Entry::FromHigh, Some((_, last))) => near(band.hi, last),
                        _ => true,
                    };
                    if reached {
                        for &range in &o_cw {
                            cuts.markings.push((c.main, Some(k), range));
                        }
                    }
                }
                _ => {}
            }
        }
    }
    cuts
}

/// range 扣掉 cuts 後剩下的每一段（由小到大）
pub(super) fn remaining(
    range: (f32, f32),
    cuts: impl IntoIterator<Item = (f32, f32)>,
) -> Vec<(f32, f32)> {
    let mut cuts: Vec<(f32, f32)> = cuts.into_iter().collect();
    cuts.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut pieces = Vec::new();
    let mut start = range.0;
    for (lo, hi) in cuts {
        if lo > start + JUNCTION_EPSILON {
            pieces.push((start, lo.min(range.1)));
        }
        start = start.max(hi);
        if start >= range.1 - JUNCTION_EPSILON {
            break;
        }
    }
    if range.1 > start + JUNCTION_EPSILON {
        pieces.push((start, range.1));
    }
    pieces
        .into_iter()
        .filter(|(a, b)| b - a > JUNCTION_EPSILON)
        .collect()
}

/// 整個路網的路面：互不重疊，加起來剛好蓋滿每段路的範圍
pub fn road_surfaces(
    segments: &[RoadSegmentSpec],
    sections: &[Section],
    crossings: &[Crossing],
) -> Vec<Surface> {
    let cuts = cuts_for(segments, sections, crossings);
    let mut surfaces = Vec::new();
    for (i, section) in sections.iter().enumerate() {
        let axis = section.axis;
        let plain = (segments[i].from, segments[i].to);
        for (k, band) in section.bands.iter().enumerate() {
            let band_cuts = &cuts.bands[i][k];
            let range = if band.is_carriageway() {
                cuts.extended[i]
            } else {
                plain
            };
            for piece in remaining(range, band_cuts.iter().map(|c| (c.lo, c.hi))) {
                let rect = |c: (f32, f32), a: (f32, f32)| to_rect(axis, c, a);
                let kind = match band.kind {
                    BandKind::Carriageway { .. } => SurfaceKind::Carriageway,
                    BandKind::Paving => SurfaceKind::Paving,
                    BandKind::Sidewalk => SurfaceKind::Sidewalk,
                    BandKind::Island => SurfaceKind::Island,
                };
                if matches!(kind, SurfaceKind::Carriageway | SurfaceKind::Paving) {
                    surfaces.push(Surface {
                        rect: rect((band.lo, band.hi), piece),
                        kind,
                    });
                    continue;
                }
                // 路緣石：朝車行道的長邊整條，斷開的那一端補一截（轉角那一小塊歸長邊）
                let beside = |j: Option<usize>| {
                    j.and_then(|j| section.bands.get(j))
                        .is_some_and(Band::is_carriageway)
                };
                let lo_side = beside(k.checked_sub(1));
                let hi_side = beside(Some(k + 1));
                let at_start = band_cuts.iter().any(|c| c.curb && near(c.hi, piece.0));
                let at_end = band_cuts.iter().any(|c| c.curb && near(c.lo, piece.1));
                let c = CURB_WIDTH;
                let inner = (
                    band.lo + if lo_side { c } else { 0.0 },
                    band.hi - if hi_side { c } else { 0.0 },
                );
                let mut curb = |c: (f32, f32), a: (f32, f32)| {
                    surfaces.push(Surface {
                        rect: rect(c, a),
                        kind: SurfaceKind::Curb,
                    });
                };
                if lo_side {
                    curb((band.lo, band.lo + c), piece);
                }
                if hi_side {
                    curb((band.hi - c, band.hi), piece);
                }
                if at_start {
                    curb(inner, (piece.0, piece.0 + c));
                }
                if at_end {
                    curb(inner, (piece.1 - c, piece.1));
                }
                let middle = (
                    piece.0 + if at_start { c } else { 0.0 },
                    piece.1 - if at_end { c } else { 0.0 },
                );
                if inner.1 - inner.0 > JUNCTION_EPSILON && middle.1 - middle.0 > JUNCTION_EPSILON {
                    surfaces.push(Surface {
                        rect: rect(inner, middle),
                        kind,
                    });
                }
            }
        }
    }
    surfaces
}

/// 一條沿路的標線：橫向的中心與寬度、顏色、是不是虛線；邊線記著外面緊鄰的是斷面的第幾條
struct Line {
    center: f32,
    width: f32,
    color: MarkingColor,
    dashed: bool,
    beside: Option<usize>,
}

/// 一塊車行道上的標線：兩側白邊線、同方向的車道之間白虛線、雙向沒有分隔時中央雙黃線
fn band_lines(section: &Section, k: usize) -> Vec<Line> {
    let band = section.bands[k];
    let white = |center: f32, dashed: bool, beside: Option<usize>| Line {
        center,
        width: WHITE_LINE_WIDTH,
        color: MarkingColor::White,
        dashed,
        beside,
    };
    let edge = EDGE_LINE_INSET + WHITE_LINE_WIDTH / 2.0;
    let mut lines = vec![
        white(band.lo + edge, false, k.checked_sub(1)),
        white(band.hi - edge, false, Some(k + 1)),
    ];
    let lanes = band.lanes(section.axis);
    for pair in lanes.windows(2) {
        if pair[0].dir == pair[1].dir {
            lines.push(white(pair[0].hi, true, None));
        } else {
            for offset in [-YELLOW_LINE_OFFSET, YELLOW_LINE_OFFSET] {
                lines.push(Line {
                    center: pair[0].hi + offset,
                    width: YELLOW_LINE_WIDTH,
                    color: MarkingColor::Yellow,
                    dashed: false,
                    beside: None,
                });
            }
        }
    }
    lines
}

/// 整個路網的標線：都整條落在車行道上；交會路的標線在主路的整個路寬內不畫，主路的車道線只在
/// 被交會路車行道碰到的那幾塊、交會路車行道的範圍內不畫；邊線跟著外面的路緣石，
/// 緊鄰的人行道或分隔島斷開的地方才不畫（T 字路口對面那一側的邊線不斷）。
/// `gaps`（路段, 沿路範圍）：這個範圍內那一段路的每一條標線都不畫，邊線也一樣（號誌點的斑馬線與停止線）
pub fn lane_markings(
    segments: &[RoadSegmentSpec],
    sections: &[Section],
    crossings: &[Crossing],
    gaps: &[(usize, (f32, f32))],
) -> Vec<Marking> {
    let cuts = cuts_for(segments, sections, crossings);
    let mut markings = Vec::new();
    for (i, section) in sections.iter().enumerate() {
        let seg = &segments[i];
        let gaps_here: Vec<(f32, f32)> = gaps
            .iter()
            .filter(|(s, _)| *s == i)
            .map(|(_, range)| *range)
            .collect();
        for (k, band) in section.bands.iter().enumerate() {
            if !band.is_carriageway() {
                continue;
            }
            // 車道線、雙黃線不畫的範圍：交會路在主路的整個路寬內，主路在被碰到的這塊車行道上
            let blocked: Vec<(f32, f32)> = cuts
                .markings
                .iter()
                .filter(|(s, b, _)| *s == i && b.is_none_or(|b| b == k))
                .map(|(_, _, range)| *range)
                .chain(gaps_here.iter().copied())
                .collect();
            for line in band_lines(section, k) {
                // 邊線跟著外面緊鄰的人行道或分隔島：它斷開的地方才不畫
                let open = match line.beside {
                    Some(j) => remaining(
                        (seg.from, seg.to),
                        cuts.bands[i][j]
                            .iter()
                            .map(|c| (c.lo, c.hi))
                            .chain(gaps_here.iter().copied()),
                    ),
                    None => remaining((seg.from, seg.to), blocked.iter().copied()),
                };
                let c = (
                    line.center - line.width / 2.0,
                    line.center + line.width / 2.0,
                );
                for &(a0, a1) in &open {
                    if !line.dashed {
                        markings.push(Marking {
                            rect: to_rect(section.axis, c, (a0, a1)),
                            color: line.color,
                        });
                        continue;
                    }
                    let mut start = (a0 / DASH_PERIOD).floor() * DASH_PERIOD;
                    while start < a1 {
                        let (d0, d1) = (start.max(a0), (start + DASH_LENGTH).min(a1));
                        if d1 - d0 >= MIN_DASH {
                            markings.push(Marking {
                                rect: to_rect(section.axis, c, (d0, d1)),
                                color: line.color,
                            });
                        }
                        start += DASH_PERIOD;
                    }
                }
            }
        }
    }
    markings
}
