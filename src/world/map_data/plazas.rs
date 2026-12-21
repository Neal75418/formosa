//! 徒步廣場怎麼排（純函式）：OpenStreetMap 的矩形裁掉路與地標、退縮地標的前庭鋪成廣場、
//! 補上廣場旁蓋不了房子的縫、互不重疊；以及廣場邊上排街屋用的立面線

use bevy::prelude::*;

use super::blocks::{Frontage, MIN_LOT_SIDE, RUN_EPSILON};
use super::file::RoadAxis;
use super::geometry::JUNCTION_EPSILON;

/// 判斷貼齊、補縫的下限、丟碎片的容差：和判斷矩形重疊用同一個
pub const PLAZA_EPSILON: f32 = JUNCTION_EPSILON;

/// OpenStreetMap 的矩形扣掉路與地標後、地標的前庭，比這個窄的丟掉
/// （萬年大樓正面離立面線只有 0.2 m，鋪成廣場只是一條細縫）
pub const MIN_PLAZA_PIECE: f32 = 1.0;

/// 補縫的上限：比蓋得下一間小（和沿街補滿判斷「蓋得下一間」同一個門檻，縫不會落在「既不補也不蓋」的區間）
const MAX_GAP: f32 = MIN_LOT_SIDE - RUN_EPSILON;

/// 補縫最多做幾輪：每一輪只補上一輪新露出來的縫，西門町三輪就停；做滿還沒停是規則出錯，由測試抓
pub const MAX_FILL_ROUNDS: usize = 32;

/// 地圖邊界外的四條（西、東、北、南）：補縫、立面線把地圖邊界當成貼著的東西
pub fn outside_of(bounds: Rect) -> [Rect; 4] {
    let m = MIN_LOT_SIDE;
    [
        Rect::new(
            bounds.min.x - m,
            bounds.min.y - m,
            bounds.min.x,
            bounds.max.y + m,
        ),
        Rect::new(
            bounds.max.x,
            bounds.min.y - m,
            bounds.max.x + m,
            bounds.max.y + m,
        ),
        Rect::new(
            bounds.min.x - m,
            bounds.min.y - m,
            bounds.max.x + m,
            bounds.min.y,
        ),
        Rect::new(
            bounds.min.x - m,
            bounds.max.y,
            bounds.max.x + m,
            bounds.max.y + m,
        ),
    ]
}

/// 一塊廣場矩形
#[derive(Debug, Clone, PartialEq)]
pub struct PlazaPiece {
    /// 屬於哪一塊：OpenStreetMap 廣場的 id；地標前庭是「{地標名}前庭」
    pub owner: String,
    /// 屬於的那一塊排第幾（OpenStreetMap 的照資料檔順序在前，前庭在後）：
    /// 一條縫兩邊都是廣場時，算排前面的那一塊的（[`fill_gaps`]）
    pub rank: usize,
    /// OpenStreetMap 來源（含它補縫補到的）：沿廣場排街屋的立面線、錨點的臨廣場面只看這些
    pub osm: bool,
    /// 第幾次補縫補出來的；不是補縫是 0
    pub fill: u8,
    /// 範圍（x 是世界 X、y 是世界 Z）
    pub rect: Rect,
}

/// 比較短的那一邊
fn min_side(rect: Rect) -> f32 {
    rect.width().min(rect.height())
}

/// a 扣掉 b：剩下的部分切成最多四塊（北、南整條，西、東夾在中間），順序固定。
/// 只碰到邊（重疊的寬或深不大於 0）不扣
pub fn subtract(a: Rect, b: Rect) -> Vec<Rect> {
    let cut = a.intersect(b);
    if cut.width() <= 0.0 || cut.height() <= 0.0 {
        return vec![a];
    }
    let mut parts = Vec::with_capacity(4);
    if a.min.y < cut.min.y {
        parts.push(Rect {
            min: a.min,
            max: Vec2::new(a.max.x, cut.min.y),
        });
    }
    if cut.max.y < a.max.y {
        parts.push(Rect {
            min: Vec2::new(a.min.x, cut.max.y),
            max: a.max,
        });
    }
    if a.min.x < cut.min.x {
        parts.push(Rect {
            min: Vec2::new(a.min.x, cut.min.y),
            max: Vec2::new(cut.min.x, cut.max.y),
        });
    }
    if cut.max.x < a.max.x {
        parts.push(Rect {
            min: Vec2::new(cut.max.x, cut.min.y),
            max: Vec2::new(a.max.x, cut.max.y),
        });
    }
    parts
}

/// 一串矩形依序扣掉每一個 cutter
fn subtract_all(rects: Vec<Rect>, cutters: impl IntoIterator<Item = Rect>) -> Vec<Rect> {
    cutters.into_iter().fold(rects, |rects, cutter| {
        rects
            .into_iter()
            .flat_map(|rect| subtract(rect, cutter))
            .collect()
    })
}

/// 廣場的矩形（OpenStreetMap 的、地標的前庭）扣掉 obstacles（路段、地標與公園的輪廓），比 `MIN_PLAZA_PIECE` 窄的丟掉
pub fn clip_plaza(rect: Rect, obstacles: &[Rect]) -> Vec<Rect> {
    subtract_all(vec![rect], obstacles.iter().copied())
        .into_iter()
        .filter(|part| min_side(*part) >= MIN_PLAZA_PIECE)
        .collect()
}

/// 矩形的四條邊，各當成一條朝外的立面線：(線, 沿線的起點, 終點)，順序北、南、西、東
fn edges(rect: Rect) -> [(Frontage, f32, f32); 4] {
    let line = |axis, line, sign| Frontage { axis, line, sign };
    [
        (
            line(RoadAxis::EastWest, rect.min.y, -1.0),
            rect.min.x,
            rect.max.x,
        ),
        (
            line(RoadAxis::EastWest, rect.max.y, 1.0),
            rect.min.x,
            rect.max.x,
        ),
        (
            line(RoadAxis::NorthSouth, rect.min.x, -1.0),
            rect.min.y,
            rect.max.y,
        ),
        (
            line(RoadAxis::NorthSouth, rect.max.x, 1.0),
            rect.min.y,
            rect.max.y,
        ),
    ]
}

/// 一條邊外側的一段縫：沿邊的起點、終點、深度
struct Gap {
    from: f32,
    to: f32,
    depth: f32,
}

/// 一條邊（from～to）外側，逐段找最近的東西（別的廣場矩形與 partners）；
/// 最近的東西離邊大於 `PLAZA_EPSILON`、小於 `MAX_GAP` 的那幾段就是縫，深度相同又相連的併成一段
fn gaps_in_front(
    edge: &Frontage,
    from: f32,
    to: f32,
    own: usize,
    pieces: &[PlazaPiece],
    partners: &[Rect],
) -> Vec<Gap> {
    // 外側伸出邊超過容差、離邊不到一間、沿邊和這條邊重疊的東西：(起點, 終點, 深度)
    let ahead: Vec<(f32, f32, f32)> = pieces
        .iter()
        .enumerate()
        .filter(|(k, _)| *k != own)
        .map(|(_, piece)| piece.rect)
        .chain(partners.iter().copied())
        .filter_map(|rect| {
            let (start, end, near, far) = edge.span(rect);
            let (start, end) = (start.max(from), end.min(to));
            (far > PLAZA_EPSILON && near < MAX_GAP && end - start > PLAZA_EPSILON).then_some((
                start,
                end,
                near.max(0.0),
            ))
        })
        .collect();
    let mut cuts: Vec<f32> = [from, to]
        .into_iter()
        .chain(ahead.iter().flat_map(|(start, end, _)| [*start, *end]))
        .collect();
    cuts.sort_by(f32::total_cmp);
    cuts.dedup();
    let mut gaps: Vec<Gap> = Vec::new();
    for pair in cuts.windows(2) {
        let (start, end) = (pair[0], pair[1]);
        let mid = f32::midpoint(start, end);
        let depth = ahead
            .iter()
            .filter(|(s, e, _)| *s < mid && mid < *e)
            .map(|c| c.2)
            .fold(f32::INFINITY, f32::min);
        if !(depth > PLAZA_EPSILON && depth < MAX_GAP) {
            continue;
        }
        match gaps.last_mut() {
            Some(last) if last.to == start && last.depth == depth => last.to = end,
            _ => gaps.push(Gap {
                from: start,
                to: end,
                depth,
            }),
        }
    }
    gaps
}

/// 補縫：每塊廣場矩形的每一條邊，沿著邊逐段找外側最近的東西（partners、別的廣場矩形，含同一塊的），
/// 中間大於 `PLAZA_EPSILON`、小於蓋得下一間（`MIN_LOT_SIDE` 減 0.001）就補成廣場；反覆做到沒有新的縫。
/// 補出來的算進產生它的那一塊。每一輪照 rank 由小到大處理：縫的兩邊（含疊在一起、邊重合的幾塊）都是廣場時，
/// 排前面的那一塊先補到，後面的扣掉已經補的就沒了。回傳做了幾輪
pub fn fill_gaps(pieces: &mut Vec<PlazaPiece>, partners: &[Rect], fill: u8) -> usize {
    let mut rounds = 0;
    while rounds < MAX_FILL_ROUNDS {
        let mut order: Vec<usize> = (0..pieces.len()).collect();
        order.sort_by_key(|&k| (pieces[k].rank, k));
        let mut added: Vec<PlazaPiece> = Vec::new();
        for own in order {
            let piece = &pieces[own];
            for (edge, from, to) in edges(piece.rect) {
                for gap in gaps_in_front(&edge, from, to, own, pieces, partners) {
                    let rect = edge.rect(gap.from, gap.to, gap.depth);
                    // 兩邊相對的縫、兩條補縫交會的角，同一輪會產生兩次：扣掉已經有的
                    let done = pieces.iter().chain(&added).map(|p| p.rect);
                    for part in subtract_all(vec![rect], done.collect::<Vec<_>>()) {
                        if min_side(part) > PLAZA_EPSILON {
                            added.push(PlazaPiece {
                                fill,
                                rect: part,
                                ..piece.clone()
                            });
                        }
                    }
                }
            }
        }
        if added.is_empty() {
            break;
        }
        pieces.extend(added);
        rounds += 1;
    }
    rounds
}

/// 互不重疊：後面的扣掉前面的，扣出來比 `PLAZA_EPSILON` 薄的碎片丟掉（兩條邊幾乎重合時剩下的浮點殘渣）
pub fn disjoint(pieces: Vec<PlazaPiece>) -> Vec<PlazaPiece> {
    let mut kept: Vec<PlazaPiece> = Vec::new();
    for piece in pieces {
        let parts = subtract_all(
            vec![piece.rect],
            kept.iter().map(|k| k.rect).collect::<Vec<_>>(),
        );
        for rect in parts {
            if min_side(rect) > PLAZA_EPSILON {
                kept.push(PlazaPiece {
                    rect,
                    ..piece.clone()
                });
            }
        }
    }
    kept
}

/// 沿廣場排街屋的一條立面線：街屋在 `sign` 那一側、正面朝廣場
#[derive(Debug, Clone, PartialEq)]
pub struct PlazaLine {
    pub axis: RoadAxis,
    /// 線的位置（南北向是 X、東西向是 Z）
    pub line: f32,
    /// 街屋在線的哪一側：−1 是西側或北側，+1 是東側或南側
    pub sign: f32,
    /// 沿線的起點、終點
    pub from: f32,
    pub to: f32,
    /// 編號用的代號：合併成一條時，取沿線起點最小那一段所屬的那一塊
    pub owner: String,
}

/// 區間 a～b 扣掉 start～end
fn cut_interval(a: f32, b: f32, start: f32, end: f32) -> Vec<(f32, f32)> {
    if end <= a || start >= b {
        return vec![(a, b)];
    }
    [(a, start), (end, b)]
        .into_iter()
        .filter(|(from, to)| from < to)
        .collect()
}

/// 立面線的順序：長的先排（長度乘 100 取整數來比，也就是取到公分；直接比容差不是全序），
/// 一樣長時南北向的先排，再照線的位置、起點、側由小到大
#[allow(clippy::cast_possible_truncation)]
fn line_order(a: &PlazaLine, b: &PlazaLine) -> std::cmp::Ordering {
    let length = |l: &PlazaLine| ((l.to - l.from) * 100.0).round() as i64;
    let east_west = |l: &PlazaLine| l.axis == RoadAxis::EastWest;
    length(b)
        .cmp(&length(a))
        .then(east_west(a).cmp(&east_west(b)))
        .then(a.line.total_cmp(&b.line))
        .then(a.from.total_cmp(&b.from))
        .then(a.sign.total_cmp(&b.sign))
}

/// 沿廣場排街屋的立面線：OpenStreetMap 來源的廣場矩形（含它補縫補到的）每一條邊上，外側沒貼著
/// blockers（路段、地標、地圖邊界外）或任何別的廣場矩形（前庭也算）的段落。同一條線（差 `PLAZA_EPSILON` 以內）上
/// 相連（間隔 `PLAZA_EPSILON` 以內）的段合併成一條：位置取座標最小的那段，代號取沿線起點最小那段所屬的那一塊；
/// 合併到沒有可以再併的為止（兩段之間可能隔著一段線座標比較大、排在它們後面的）。
/// 斜段一階的豎邊與踏面一樣長、搶同一個轉角，照 [`line_order`] 南北向的豎邊先排
pub fn plaza_frontage_lines(pieces: &[PlazaPiece], blockers: &[Rect]) -> Vec<PlazaLine> {
    let mut raw: Vec<PlazaLine> = Vec::new();
    for (own, piece) in pieces.iter().enumerate().filter(|(_, p)| p.osm) {
        for (edge, from, to) in edges(piece.rect) {
            let mut open = vec![(from, to)];
            let others = pieces
                .iter()
                .enumerate()
                .filter(|(k, _)| *k != own)
                .map(|(_, p)| p.rect)
                .chain(blockers.iter().copied());
            for rect in others {
                let (start, end, near, far) = edge.span(rect);
                // 貼著（離邊在容差內）或跨過這條邊、伸到外側的東西
                if near <= PLAZA_EPSILON && far > PLAZA_EPSILON {
                    open = open
                        .into_iter()
                        .flat_map(|(a, b)| cut_interval(a, b, start, end))
                        .collect();
                }
            }
            raw.extend(
                open.into_iter()
                    .filter(|(a, b)| b - a > PLAZA_EPSILON)
                    .map(|(a, b)| PlazaLine {
                        axis: edge.axis,
                        line: edge.line,
                        sign: edge.sign,
                        from: a,
                        to: b,
                        owner: piece.owner.clone(),
                    }),
            );
        }
    }
    raw.sort_by(|a, b| {
        (a.axis == RoadAxis::EastWest)
            .cmp(&(b.axis == RoadAxis::EastWest))
            .then(a.sign.total_cmp(&b.sign))
            .then(a.line.total_cmp(&b.line))
            .then(a.from.total_cmp(&b.from))
    });
    let mut lines = raw;
    loop {
        let count = lines.len();
        lines = merge_collinear(lines);
        if lines.len() == count {
            break;
        }
    }
    lines.sort_by(line_order);
    lines
}

/// 由前往後把每一段併進前面第一條同一條線上、和它相連的線；前面的線座標不大於後面的，位置因此留座標小的
fn merge_collinear(segments: Vec<PlazaLine>) -> Vec<PlazaLine> {
    let mut lines: Vec<PlazaLine> = Vec::new();
    for seg in segments {
        let same_line = lines.iter_mut().find(|l| {
            l.axis == seg.axis
                && l.sign == seg.sign
                && (l.line - seg.line).abs() <= PLAZA_EPSILON
                && seg.from <= l.to + PLAZA_EPSILON
                && seg.to >= l.from - PLAZA_EPSILON
        });
        match same_line {
            Some(line) => {
                if seg.from < line.from {
                    line.from = seg.from;
                    line.owner = seg.owner;
                }
                line.to = line.to.max(seg.to);
            }
            None => lines.push(seg),
        }
    }
    lines
}
