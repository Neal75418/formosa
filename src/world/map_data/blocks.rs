//! 一般建築怎麼擺（純函式）：OpenStreetMap 有輪廓的當錨點，其餘的臨街面用街屋補滿

use bevy::prelude::*;

use super::file::{RoadAxis, RoadKind, RoadSegmentSpec};
use super::geometry::{clip_to_roads, rects_overlap, segment_rect};
use super::layout::BuildingOutline;
use super::placement::{front_of, Front, FrontRoad, Side};
use super::plazas::{PlazaLine, PlazaPiece};
use crate::world::{hash_pick, BAY_WIDTH};

/// 一般建築每一邊至少這麼長；更窄的輪廓不當錨點，交給沿街補滿
pub const MIN_LOT_SIDE: f32 = 6.0;

/// 地標背面留給後巷的寬度：一般建築不蓋進來
pub const BACK_ALLEY_WIDTH: f32 = 3.0;

/// 地標正面離路不超過這個距離時，正面到路之間留作前庭
const FORECOURT_REACH: f32 = 25.0;

/// 路寬到這個數字就算大道（沒標樓層的建築蓋得比較高）
const AVENUE_WIDTH: f32 = 30.0;

/// 兩個邊算不算貼在一起的容差
const TOUCH_EPSILON: f32 = 0.05;

/// 一塊擺好的建地
#[derive(Debug, Clone, PartialEq)]
pub struct Lot {
    /// 錨點是 OpenStreetMap 的編號
    pub id: String,
    /// 範圍（x 是世界 X、y 是世界 Z）
    pub rect: Rect,
    pub floors: u32,
    /// 正面朝哪一面
    pub facing: Side,
    /// 正面臨著的路：排的時候就知道臨哪一段，事後重算可能算到別面
    pub front_road: Option<FrontRoad>,
}

/// 地標正面到正對著的街有多深：正對著的路裡最近的那一條（沿牆的方向要對得到；旁邊的路不算）；
/// 超過 `FORECOURT_REACH`、或沒有正對著的路是 0
fn forecourt_depth(rect: Rect, facing: Side, segments: &[RoadSegmentSpec]) -> f32 {
    let gap = segments
        .iter()
        .filter_map(|seg| {
            let road = segment_rect(seg);
            let across_x = road.min.x < rect.max.x && road.max.x > rect.min.x;
            let across_z = road.min.y < rect.max.y && road.max.y > rect.min.y;
            let (faces_it, gap) = match facing {
                Side::North => (across_x, rect.min.y - road.max.y),
                Side::South => (across_x, road.min.y - rect.max.y),
                Side::West => (across_z, rect.min.x - road.max.x),
                Side::East => (across_z, road.min.x - rect.max.x),
            };
            (faces_it && gap >= -TOUCH_EPSILON).then_some(gap.max(0.0))
        })
        .fold(f32::INFINITY, f32::min);
    if gap <= FORECOURT_REACH {
        gap
    } else {
        0.0
    }
}

/// 地標周圍不蓋一般建築的範圍：地標本身、背面的後巷，以及正面到街上之間的前庭
/// （退縮在街廓裡的地標要從街上看得到、走得到；正面離最近的路超過 `FORECOURT_REACH` 的不留）
pub fn kept_clear_around(rect: Rect, facing: Side, segments: &[RoadSegmentSpec]) -> Rect {
    let out = facing.outward() * forecourt_depth(rect, facing, segments);
    let back = facing.opposite().outward() * BACK_ALLEY_WIDTH;
    Rect {
        min: rect.min.min(rect.min + out).min(rect.min + back),
        max: rect.max.max(rect.max + out).max(rect.max + back),
    }
}

/// 地標的前庭：正面到正對著的街之間那一條（[`kept_clear_around`] 留空的那一塊）。
/// 沒有正對著的路時深度是 0；太淺的由裁切丟掉（[`super::plazas::clip_plaza`]）
pub fn forecourt(rect: Rect, facing: Side, segments: &[RoadSegmentSpec]) -> Rect {
    let depth = forecourt_depth(rect, facing, segments);
    match facing {
        Side::North => Rect::new(rect.min.x, rect.min.y - depth, rect.max.x, rect.min.y),
        Side::South => Rect::new(rect.min.x, rect.max.y, rect.max.x, rect.max.y + depth),
        Side::West => Rect::new(rect.min.x - depth, rect.min.y, rect.min.x, rect.max.y),
        Side::East => Rect::new(rect.max.x, rect.min.y, rect.max.x + depth, rect.max.y),
    }
}

/// 長度往下取整個開間
fn whole_bays(length: f32) -> f32 {
    // 多加一點：8.9999 這種浮點誤差要算 9
    ((length + 1e-3) / BAY_WIDTH).floor() * BAY_WIDTH
}

/// 兩邊都夠蓋一棟。寫成「不是夠大」的反面：讓到負寬度、或有 NaN 時也要落在「不夠」那一邊
fn big_enough(rect: Rect) -> bool {
    let (w, d) = (rect.max.x - rect.min.x, rect.max.y - rect.min.y);
    w >= MIN_LOT_SIDE - 1e-3 && d >= MIN_LOT_SIDE - 1e-3
}

/// rect 和 other 重疊時，沿重疊比較小的那一軸，把 rect 靠 other 的那一邊整邊退到 other 的邊緣。
/// 整個被 other 蓋住的會退成寬或深不大於 0 的矩形，由呼叫端檢查
fn give_way(rect: Rect, other: Rect) -> Rect {
    if !rects_overlap(rect, other) {
        return rect;
    }
    let overlap = rect.intersect(other);
    let (mut min, mut max) = (rect.min, rect.max);
    if overlap.width() <= overlap.height() {
        if rect.center().x <= other.center().x {
            max.x = other.min.x;
        } else {
            min.x = other.max.x;
        }
    } else if rect.center().y <= other.center().y {
        max.y = other.min.y;
    } else {
        min.y = other.max.y;
    }
    // 不用 Rect::new：它會把兩個角重新排成 min／max，退成負寬度的會變回正的
    Rect { min, max }
}

/// rect 的 side 那一邊有沒有貼著 obstacles 裡的任何一個（邊對邊，而且沿邊的方向有重疊）
fn touches(rect: Rect, side: Side, obstacles: &[Rect]) -> bool {
    obstacles.iter().any(|o| {
        let along_x = rect.min.x < o.max.x - TOUCH_EPSILON && o.min.x < rect.max.x - TOUCH_EPSILON;
        let along_z = rect.min.y < o.max.y - TOUCH_EPSILON && o.min.y < rect.max.y - TOUCH_EPSILON;
        match side {
            Side::North => along_x && (o.max.y - rect.min.y).abs() <= TOUCH_EPSILON,
            Side::South => along_x && (o.min.y - rect.max.y).abs() <= TOUCH_EPSILON,
            Side::West => along_z && (o.max.x - rect.min.x).abs() <= TOUCH_EPSILON,
            Side::East => along_z && (o.min.x - rect.max.x).abs() <= TOUCH_EPSILON,
        }
    })
}

/// 把建地縮到面寬、進深都是整個開間：正面不動，進深從背面縮；
/// 面寬從沒貼著東西的那一側縮（兩側都貼或都沒貼時，留西邊或北邊）
fn trim_to_bays(rect: Rect, facing: Side, obstacles: &[Rect]) -> Rect {
    let (mut min, mut max) = (rect.min, rect.max);
    let (wide, deep) = match facing {
        Side::North | Side::South => (rect.width(), rect.height()),
        Side::West | Side::East => (rect.height(), rect.width()),
    };
    let (wide, deep) = (whole_bays(wide), whole_bays(deep));
    match facing {
        Side::North => max.y = min.y + deep,
        Side::South => min.y = max.y - deep,
        Side::West => max.x = min.x + deep,
        Side::East => min.x = max.x - deep,
    }
    match facing {
        Side::North | Side::South => {
            if touches(rect, Side::East, obstacles) && !touches(rect, Side::West, obstacles) {
                min.x = max.x - wide;
            } else {
                max.x = min.x + wide;
            }
        }
        Side::West | Side::East => {
            if touches(rect, Side::South, obstacles) && !touches(rect, Side::North, obstacles) {
                min.y = max.y - wide;
            } else {
                max.y = min.y + wide;
            }
        }
    }
    Rect { min, max }
}

/// 沒標樓層的建築蓋幾層：看正面臨著的路。大道 8～14、其他車行道 4～8、徒步街 3～7、不臨街 3～5；
/// 範圍裡取哪一個由編號決定，每次啟動都一樣
pub(super) fn default_floors(id: &str, front: Front) -> u32 {
    let (lowest, highest) = match front {
        Front::Nothing => (3, 5),
        Front::Plaza => (3, 7),
        Front::Road(seg) if seg.kind == RoadKind::Pedestrian => (3, 7),
        Front::Road(seg) if seg.width >= AVENUE_WIDTH => (8, 14),
        Front::Road(_) => (4, 8),
    };
    lowest + hash_pick(id, "樓層", highest - lowest + 1)
}

/// 錨點：把建築輪廓擺成建地。面積大的先放（一樣大的照編號）；每一塊先裁掉壓到路的部分，
/// 碰到廣場的取不壓廣場、也不壓已經佔用的範圍（reserved 與先放的錨點）的最大矩形，
/// 再對已經佔用的範圍讓出重疊，最後縮到整個開間。正面也看 OpenStreetMap 來源的廣場（[`front_of`]）。
/// 任何一步之後有一邊不到 `MIN_LOT_SIDE` 的不蓋（本來就太窄的輪廓也是）
pub fn place_anchors(
    outlines: &[BuildingOutline],
    segments: &[RoadSegmentSpec],
    reserved: &[Rect],
    plazas: &[PlazaPiece],
) -> Vec<Lot> {
    let area = |o: &BuildingOutline| o.rect.width() * o.rect.height();
    let mut candidates: Vec<&BuildingOutline> = outlines.iter().collect();
    candidates.sort_by(|a, b| area(b).total_cmp(&area(a)).then_with(|| a.id.cmp(&b.id)));

    let roads: Vec<Rect> = segments.iter().map(segment_rect).collect();
    let fronting: Vec<Rect> = plazas.iter().filter(|p| p.osm).map(|p| p.rect).collect();
    let mut taken: Vec<Rect> = reserved
        .iter()
        .copied()
        .chain(plazas.iter().map(|p| p.rect))
        .collect();
    let mut lots = Vec::new();
    for outline in candidates {
        let mut rect = clip_to_roads(outline.rect, segments);
        // 整邊讓出碰到斜段這種一串矩形會被逐列削光；只避廣場的最大矩形又可能整片壓在保留地上被切成 0
        let proper = rect.width() > 0.0 && rect.height() > 0.0;
        if proper && plazas.iter().any(|p| rects_overlap(rect, p.rect)) {
            let blockers: Vec<Rect> = taken
                .iter()
                .copied()
                .filter(|t| rects_overlap(rect, *t))
                .collect();
            match largest_free_rect(rect, &blockers) {
                Some(free) => rect = free,
                None => continue,
            }
        }
        // 碰到廣場的已經避開，這一步只當保險
        for other in &taken {
            rect = give_way(rect, *other);
        }
        if !big_enough(rect) {
            continue;
        }
        let (facing, front) = front_of(rect, segments, &fronting);
        let obstacles: Vec<Rect> = taken.iter().chain(&roads).copied().collect();
        let rect = trim_to_bays(rect, facing, &obstacles);
        if !big_enough(rect) {
            continue;
        }
        let floors = outline
            .levels
            .filter(|levels| *levels > 0)
            .unwrap_or_else(|| default_floors(&outline.id, front));
        taken.push(rect);
        lots.push(Lot {
            id: outline.id.clone(),
            rect,
            floors,
            facing,
            front_road: FrontRoad::of(rect, facing, front),
        });
    }
    lots
}

/// 最大矩形「一樣大」的容差（m²）
const AREA_TIE: f32 = 0.01;

/// 碰到廣場的錨點用：outer 裡不壓任何 blockers、兩邊都蓋得下一棟的最大矩形（只碰到邊、重疊在容差內不算壓到）。
/// 候選的邊只會落在 outer 與 blockers 的邊上，逐一列舉；先求最大面積，面積差 `AREA_TIE` 以內的都算一樣大，
/// 取 min.x 小的、再取 min.z 小的（再一樣取大的）。沒有蓋得下的時是 `None`
pub fn largest_free_rect(outer: Rect, blockers: &[Rect]) -> Option<Rect> {
    let cuts = |lo: f32, hi: f32, edges: fn(&Rect) -> [f32; 2]| {
        let mut values: Vec<f32> = [lo, hi]
            .into_iter()
            .chain(
                blockers
                    .iter()
                    .flat_map(edges)
                    .filter(|v| lo < *v && *v < hi),
            )
            .collect();
        values.sort_by(f32::total_cmp);
        values.dedup();
        values
    };
    let xs = cuts(outer.min.x, outer.max.x, |b| [b.min.x, b.max.x]);
    let zs = cuts(outer.min.y, outer.max.y, |b| [b.min.y, b.max.y]);
    let mut free: Vec<(f32, Rect)> = Vec::new();
    for (i, &x0) in xs.iter().enumerate() {
        for &x1 in &xs[i + 1..] {
            for (k, &z0) in zs.iter().enumerate() {
                for &z1 in &zs[k + 1..] {
                    let rect = Rect {
                        min: Vec2::new(x0, z0),
                        max: Vec2::new(x1, z1),
                    };
                    if big_enough(rect) && !blockers.iter().any(|b| rects_overlap(rect, *b)) {
                        free.push((rect.width() * rect.height(), rect));
                    }
                }
            }
        }
    }
    let best = free
        .iter()
        .map(|(area, _)| *area)
        .fold(f32::NEG_INFINITY, f32::max);
    free.into_iter()
        .filter(|(area, _)| *area >= best - AREA_TIE)
        .min_by(|(area_a, a), (area_b, b)| {
            a.min
                .x
                .total_cmp(&b.min.x)
                .then(a.min.y.total_cmp(&b.min.y))
                .then(area_b.total_cmp(area_a))
        })
        .map(|(_, rect)| rect)
}

/// 街屋的面寬選項
const HOUSE_WIDTHS: [f32; 3] = [6.0, 9.0, 12.0];

/// 街屋的進深選項
const HOUSE_DEPTHS: [f32; 3] = [12.0, 15.0, 18.0];

/// 沿街擺東西時算不算碰到的容差
pub(super) const RUN_EPSILON: f32 = 1e-3;

/// 一段路某一側的立面線（廣場的邊也用它）。街屋的位置用「沿街的座標」和「離立面線往後多深」來算
pub(super) struct Frontage {
    pub(super) axis: RoadAxis,
    /// 立面線的位置（南北向的路是 X、東西向是 Z）
    pub(super) line: f32,
    /// 街屋在路的哪一側：−1 是西側或北側，+1 是東側或南側
    pub(super) sign: f32,
}

impl Frontage {
    /// 沿街 from～to、從立面線往後 depth 的矩形
    pub(super) fn rect(&self, from: f32, to: f32, depth: f32) -> Rect {
        let back = self.line + self.sign * depth;
        let (near, far) = (self.line.min(back), self.line.max(back));
        match self.axis {
            RoadAxis::NorthSouth => Rect::new(near, from, far, to),
            RoadAxis::EastWest => Rect::new(from, near, to, far),
        }
    }

    /// 矩形換成 (沿街的起點, 沿街的終點, 離立面線最近的深度, 最遠的深度)；在路那一側的深度是負的
    pub(super) fn span(&self, rect: Rect) -> (f32, f32, f32, f32) {
        let (from, to, low, high) = match self.axis {
            RoadAxis::NorthSouth => (rect.min.y, rect.max.y, rect.min.x, rect.max.x),
            RoadAxis::EastWest => (rect.min.x, rect.max.x, rect.min.y, rect.max.y),
        };
        let (a, b) = (
            (low - self.line) * self.sign,
            (high - self.line) * self.sign,
        );
        (from, to, a.min(b), a.max(b))
    }

    /// 立面線後面到邊界還有多深
    fn room_to(&self, bounds: Rect) -> f32 {
        let (low, high) = match self.axis {
            RoadAxis::NorthSouth => (bounds.min.x, bounds.max.x),
            RoadAxis::EastWest => (bounds.min.y, bounds.max.y),
        };
        if self.sign < 0.0 {
            self.line - low
        } else {
            high - self.line
        }
    }

    /// 這一側的街屋正面朝哪裡（朝路）、編號裡用哪個字
    fn facing(&self) -> (Side, &'static str) {
        match (self.axis, self.sign < 0.0) {
            (RoadAxis::NorthSouth, true) => (Side::East, "西"),
            (RoadAxis::NorthSouth, false) => (Side::West, "東"),
            (RoadAxis::EastWest, true) => (Side::South, "北"),
            (RoadAxis::EastWest, false) => (Side::North, "南"),
        }
    }
}

/// 沿街補滿：每段路兩側的立面線上，還沒被佔用的地方排街屋。
/// 沿著立面線一間接一間：面寬 6／9／12 m、進深 12／15／18 m，取哪一個由「路名＋路段＋側＋序號」決定；
/// 碰到路口、已佔用的地（taken 與先排好的街屋）就停，剩下不夠再蓋一間的縫由前一間延伸填滿，
/// 不到一間寬的空隙留空；後面有東西或快到邊界時進深縮到蓋得下的整開間
pub fn fill_frontages(segments: &[RoadSegmentSpec], bounds: Rect, taken: &[Rect]) -> Vec<Lot> {
    let mut obstacles: Vec<Rect> = segments
        .iter()
        .map(segment_rect)
        .chain(taken.iter().copied())
        .collect();
    let mut lots = Vec::new();
    for (index, seg) in segments.iter().enumerate() {
        for sign in [-1.0_f32, 1.0] {
            let frontage = Frontage {
                axis: seg.axis,
                line: seg.at + sign * seg.width / 2.0,
                sign,
            };
            let run = Run {
                from: seg.from,
                to: seg.to,
                prefix: format!("{}#{index}", seg.street),
                front: Front::Road(seg),
            };
            run_frontage(&frontage, &run, bounds, &mut obstacles, &mut lots);
        }
    }
    lots
}

/// 一條立面線上要排街屋的那一段：沿線的起訖、編號的前綴（後面接「側＋序號」）、樓層看的正面
struct Run<'a> {
    from: f32,
    to: f32,
    prefix: String,
    front: Front<'a>,
}

/// 沿一條立面線的 from～to 排街屋（規則見 [`fill_frontages`]）；排好的加進 obstacles 與 lots
fn run_frontage(
    frontage: &Frontage,
    run: &Run,
    bounds: Rect,
    obstacles: &mut Vec<Rect>,
    lots: &mut Vec<Lot>,
) {
    let limit = frontage.room_to(bounds);
    if limit < MIN_LOT_SIDE {
        return;
    }
    let (facing, label) = frontage.facing();
    // 立面線後面的東西：(沿街的起點, 終點, 離立面線多深)
    let behind: Vec<(f32, f32, f32)> = obstacles
        .iter()
        .map(|rect| frontage.span(*rect))
        .filter(|(_, _, _, far)| *far > RUN_EPSILON)
        .map(|(from, to, near, _)| (from, to, near))
        .collect();
    // 離立面線不到一間進深的，會擋住這一段不能蓋
    let blocking = || {
        behind
            .iter()
            .filter(|(_, _, near)| *near < MIN_LOT_SIDE - RUN_EPSILON)
    };
    let mut cursor = run.from;
    let mut count = 0;
    while cursor < run.to - MIN_LOT_SIDE + RUN_EPSILON {
        // 現在這個位置被擋住：跳到擋住它的東西後面
        let blocked_until = blocking()
            .filter(|(from, to, _)| *from <= cursor + RUN_EPSILON && *to > cursor + RUN_EPSILON)
            .map(|(_, to, _)| *to)
            .fold(f32::NEG_INFINITY, f32::max);
        if blocked_until > cursor {
            cursor = blocked_until;
            continue;
        }
        // 從這裡到下一個擋住的東西（或這一段的盡頭）有多長
        let free_end = blocking()
            .filter(|(from, _, _)| *from > cursor + RUN_EPSILON)
            .map(|(from, _, _)| *from)
            .fold(run.to, f32::min);
        let free = free_end - cursor;
        if free < MIN_LOT_SIDE - RUN_EPSILON {
            cursor = free_end;
            continue;
        }
        let id = format!("{}{label}{count}", run.prefix);
        // 面寬、進深各自抽，和牆色、樓層互不相干
        let mut wide = HOUSE_WIDTHS[hash_pick(&id, "面寬", 3) as usize];
        // 蓋完剩下的不夠再蓋一間：這一間延伸把它填滿
        if free - wide < MIN_LOT_SIDE - RUN_EPSILON {
            wide = free;
        }
        // 這一間的範圍裡，後面最近的東西離立面線多深
        let room = behind
            .iter()
            .filter(|(from, to, _)| {
                *from < cursor + wide - RUN_EPSILON && *to > cursor + RUN_EPSILON
            })
            .map(|(_, _, near)| *near)
            .fold(limit, f32::min);
        let deep = HOUSE_DEPTHS[hash_pick(&id, "進深", 3) as usize]
            .min(whole_bays(room))
            .max(MIN_LOT_SIDE);
        let rect = frontage.rect(cursor, cursor + wide, deep);
        obstacles.push(rect);
        lots.push(Lot {
            floors: default_floors(&id, run.front),
            id,
            rect,
            facing,
            front_road: FrontRoad::of(rect, facing, run.front),
        });
        cursor += wide;
        count += 1;
    }
}

/// 沿廣場排街屋：照 lines 的順序，每條線上排法同 [`fill_frontages`]，正面朝廣場、樓層照徒步街；
/// 編號「廣場:{代號}#{線的序號}{側}{序號}」（加「廣場:」才不會和沿街街屋的「漢中街#…」撞號）。
/// taken 要含沿街的街屋：沿街的照舊優先
pub fn fill_plaza_frontages(
    lines: &[PlazaLine],
    segments: &[RoadSegmentSpec],
    bounds: Rect,
    taken: &[Rect],
) -> Vec<Lot> {
    let mut obstacles: Vec<Rect> = segments
        .iter()
        .map(segment_rect)
        .chain(taken.iter().copied())
        .collect();
    let mut lots = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        let frontage = Frontage {
            axis: line.axis,
            line: line.line,
            sign: line.sign,
        };
        let run = Run {
            from: line.from,
            to: line.to,
            prefix: format!("廣場:{}#{index}", line.owner),
            front: Front::Plaza,
        };
        run_frontage(&frontage, &run, bounds, &mut obstacles, &mut lots);
    }
    lots
}
