//! 街道上的東西放哪裡：從路網與建築推算（純函式）
//!
//! 路燈、垃圾桶、行人路線這些不存座標，照規則沿著路排；路網一換，它們跟著走

use bevy::prelude::*;
use serde::Deserialize;

use super::file::{RoadAxis, RoadKind, RoadSegmentSpec};
use super::geometry::{segment_reaches, segment_rect};
use super::layout::PlacedBuilding;
use super::section::Section;

/// 建築離路不超過這個距離的那一面算臨街
const STREET_FRONT_DISTANCE: f32 = 2.0;

/// 建築的一面
#[derive(Deserialize, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Side {
    North,
    South,
    West,
    East,
}

impl Side {
    /// 判斷臨街面時的順序：條件都一樣時取排在前面的
    pub const ALL: [Side; 4] = [Side::North, Side::South, Side::West, Side::East];

    /// 這一面朝外的方向（x 是世界 X、y 是世界 Z）
    pub fn outward(self) -> Vec2 {
        match self {
            Side::North => Vec2::NEG_Y,
            Side::South => Vec2::Y,
            Side::West => Vec2::NEG_X,
            Side::East => Vec2::X,
        }
    }

    /// 對面那一面
    pub fn opposite(self) -> Side {
        match self {
            Side::North => Side::South,
            Side::South => Side::North,
            Side::West => Side::East,
            Side::East => Side::West,
        }
    }

    /// 方位的名字（錯誤訊息用）
    pub(super) fn label(self) -> &'static str {
        match self {
            Side::North => "北",
            Side::South => "南",
            Side::West => "西",
            Side::East => "東",
        }
    }

    /// 正面在本地 +Z 的東西要朝這一面，繞 Y 軸轉的角度
    pub fn yaw(self) -> f32 {
        let out = self.outward();
        out.x.atan2(out.y)
    }
}

impl PlacedBuilding {
    /// 外框（x 是世界 X、y 是世界 Z）
    pub fn rect(&self) -> Rect {
        Rect::from_center_size(
            Vec2::new(self.pos.x, self.pos.z),
            Vec2::new(self.size.x, self.size.z),
        )
    }

    /// 以正面為準的大小：x 是面寬、y 是高、z 是進深（正面朝東西時，世界 X、Z 對調）
    pub fn front_size(&self) -> Vec3 {
        match self.facing {
            Side::North | Side::South => self.size,
            Side::East | Side::West => Vec3::new(self.size.z, self.size.y, self.size.x),
        }
    }

    /// 中心在 pos、把本地 +Z 轉向正面的 Transform；配 `front_size` 用
    pub fn front_transform(&self) -> Transform {
        Transform::from_translation(self.pos)
            .with_rotation(Quat::from_rotation_y(self.facing.yaw()))
    }

    /// 正面那面牆往外 distance 公尺的點 (x, z)；distance 是負的就在背面牆外
    pub fn front_point(&self, distance: f32) -> Vec2 {
        let side = if distance >= 0.0 {
            self.facing
        } else {
            self.facing.opposite()
        };
        face_center(self.rect(), side) + side.outward() * distance.abs()
    }
}

/// 矩形某一面的中點
pub fn face_center(rect: Rect, side: Side) -> Vec2 {
    let c = rect.center();
    match side {
        Side::North => Vec2::new(c.x, rect.min.y),
        Side::South => Vec2::new(c.x, rect.max.y),
        Side::West => Vec2::new(rect.min.x, c.y),
        Side::East => Vec2::new(rect.max.x, c.y),
    }
}

/// 點到矩形的距離（在裡面是 0）
fn distance_to_rect(point: Vec2, rect: Rect) -> f32 {
    point.distance(point.clamp(rect.min, rect.max))
}

/// 建築的正面朝哪一面。臨街的面（離路不超過 `STREET_FRONT_DISTANCE`）不只一面時，
/// 車行道優先於徒步街，再取路比較寬的；沒有任何一面臨街就取離路最近的那一面
pub fn street_side(rect: Rect, segments: &[RoadSegmentSpec]) -> Side {
    street_front(rect, segments).0
}

/// 建築的正面，以及正面臨著的那段路（沒有任何一面臨街時是 `None`）。規則同 [`street_side`]
pub fn street_front(rect: Rect, segments: &[RoadSegmentSpec]) -> (Side, Option<&RoadSegmentSpec>) {
    match front_of(rect, segments, &[]) {
        (side, Front::Road(seg)) => (side, Some(seg)),
        (side, _) => (side, None),
    }
}

/// 建築的正面臨著什麼
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Front<'a> {
    /// 臨著這段路
    Road(&'a RoadSegmentSpec),
    /// 臨著 OpenStreetMap 來源的廣場
    Plaza,
    /// 沒有任何一面臨街（正面取離路最近的那一面）
    Nothing,
}

/// 一般建築的正面臨著的路：哪一種路，正面離路面多遠（街屋貼著立面線是 0、往後退的錨點大於 0）
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FrontRoad {
    pub kind: RoadKind,
    pub gap: f32,
}

impl FrontRoad {
    /// 建地 rect 的正面臨著 front：臨路時記下那段路與正面中點離它多遠；臨廣場或不臨街是 `None`
    pub fn of(rect: Rect, facing: Side, front: Front) -> Option<FrontRoad> {
        match front {
            Front::Road(seg) => Some(FrontRoad {
                kind: seg.kind,
                gap: distance_to_rect(face_center(rect, facing), segment_rect(seg)),
            }),
            Front::Plaza | Front::Nothing => None,
        }
    }
}

/// 錨點的正面：每一面的中點離最近那段路、或離 plazas（OpenStreetMap 來源的廣場矩形）不超過
/// `STREET_FRONT_DISTANCE` 就算臨街。臨街的面不只一面時，車行道＞廣場＞徒步街，同一類再比路寬
/// （廣場之間不比），都一樣時照 [`Side::ALL`] 的順序。沒有任何一面臨街就取離路最近的那一面（廣場不算）
pub fn front_of<'a>(
    rect: Rect,
    segments: &'a [RoadSegmentSpec],
    plazas: &[Rect],
) -> (Side, Front<'a>) {
    // 每一面：(離最近那段路的距離, 那段路)
    let nearest = |side: Side| {
        let point = face_center(rect, side);
        segments
            .iter()
            .map(|seg| (distance_to_rect(point, segment_rect(seg)), seg))
            .min_by(|a, b| a.0.total_cmp(&b.0))
    };
    let faces: Vec<(Side, f32, &RoadSegmentSpec)> = Side::ALL
        .into_iter()
        .filter_map(|side| nearest(side).map(|(distance, seg)| (side, distance, seg)))
        .collect();
    // 排序：(類別, 路寬)；車行道 2、廣場 1、徒步街 0
    let rank = |front: &Front| match front {
        Front::Road(seg) if seg.kind == RoadKind::Asphalt => (2, seg.width),
        Front::Road(seg) => (0, seg.width),
        Front::Plaza | Front::Nothing => (1, 0.0),
    };
    let by_rank = |a: &Front, b: &Front| {
        let (a, b) = (rank(a), rank(b));
        a.0.cmp(&b.0).then(a.1.total_cmp(&b.1))
    };
    let on_plaza = |side: Side| {
        let point = face_center(rect, side);
        plazas
            .iter()
            .any(|plaza| distance_to_rect(point, *plaza) <= STREET_FRONT_DISTANCE)
    };
    let fronting: Vec<(Side, Front)> = Side::ALL
        .into_iter()
        .filter_map(|side| {
            let road = faces
                .iter()
                .find(|(s, distance, _)| *s == side && *distance <= STREET_FRONT_DISTANCE)
                .map(|(_, _, seg)| Front::Road(seg));
            let plaza = on_plaza(side).then_some(Front::Plaza);
            [road, plaza]
                .into_iter()
                .flatten()
                .max_by(by_rank)
                .map(|front| (side, front))
        })
        .collect();
    // max_by 在相等時取後面的，所以倒著排，讓 ALL 裡排前面的贏
    if let Some((side, front)) = fronting.iter().rev().max_by(|a, b| by_rank(&a.1, &b.1)) {
        return (*side, *front);
    }
    // min_by 在相等時取前面的，照 ALL 的順序就好
    let closest = faces.iter().min_by(|a, b| a.1.total_cmp(&b.1));
    (
        closest.map_or(Side::South, |(side, _, _)| *side),
        Front::Nothing,
    )
}

/// 路邊的一個點：位置 (x, z) 與指向路中線的方向
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CurbPoint {
    pub pos: Vec2,
    pub inward: Vec2,
}

impl CurbPoint {
    /// 正面在本地 +Z 的東西要朝路中間，繞 Y 軸轉的角度
    pub fn yaw(&self) -> f32 {
        self.inward.x.atan2(self.inward.y)
    }
}

/// own 這段路上的點是不是在路口裡：落在別條路的路面上，或正對著一條接到這段路的橫向道路。
/// 後一種是橫向的路在這段路的路緣分段的情況——路口那一塊不屬於它的任何一段，要另外判斷：
/// 它接得到這段路（端點離中線不超過半個路寬）、點正對著它的路寬，而且它在點的這一側有路
/// （丁字路口只有接上的那一側算；剛好在中線上的點兩側都算）
fn in_another_street(point: Vec2, own: &RoadSegmentSpec, segments: &[RoadSegmentSpec]) -> bool {
    // 點沿著 own 的位置、橫向偏離 own 中線多少
    let (along, across) = match own.axis {
        RoadAxis::NorthSouth => (point.y, point.x - own.at),
        RoadAxis::EastWest => (point.x, point.y - own.at),
    };
    segments.iter().any(|other| {
        if other.street == own.street {
            return false;
        }
        if segment_rect(other).contains(point) {
            return true;
        }
        let on_this_side =
            (across <= 0.0 && other.from < own.at) || (across >= 0.0 && other.to > own.at);
        other.axis != own.axis
            && segment_reaches(other.from, other.to, own.at, own.width / 2.0)
            && (along - other.at).abs() <= other.width / 2.0
            && on_this_side
    })
}

/// 沿著路段兩側排點：離建築立面 inset 公尺、每側每隔 spacing 一個，兩側錯開半個間距；
/// 在路口裡的不放。`pick` 決定哪些路段要排
pub fn curb_points(
    segments: &[RoadSegmentSpec],
    pick: impl Fn(&RoadSegmentSpec) -> bool,
    spacing: f32,
    inset: f32,
) -> Vec<CurbPoint> {
    curb_points_by(segments, pick, spacing, |_, _| inset)
}

/// 同 [`curb_points`]，離立面的距離每段路、每一側各自給：`inset(路段的索引, 哪一側)`，
/// 哪一側是 −1（西或北）或 +1（東或南）
pub fn curb_points_by(
    segments: &[RoadSegmentSpec],
    pick: impl Fn(&RoadSegmentSpec) -> bool,
    spacing: f32,
    inset: impl Fn(usize, f32) -> f32,
) -> Vec<CurbPoint> {
    let mut points = Vec::new();
    for (i, seg) in segments.iter().enumerate().filter(|(_, seg)| pick(seg)) {
        for (side, phase) in [(-1.0_f32, 0.25_f32), (1.0, 0.75)] {
            let lateral = seg.at + side * (seg.width / 2.0 - inset(i, side));
            let mut along = seg.from + spacing * phase;
            while along < seg.to {
                let (pos, inward) = match seg.axis {
                    RoadAxis::NorthSouth => (Vec2::new(lateral, along), Vec2::new(-side, 0.0)),
                    RoadAxis::EastWest => (Vec2::new(along, lateral), Vec2::new(0.0, -side)),
                };
                if !in_another_street(pos, seg, segments) {
                    points.push(CurbPoint { pos, inward });
                }
                along += spacing;
            }
        }
    }
    points
}

/// 沿著路段中線排點：從起點算半個間距起，每隔 spacing 一個；落在路口裡的不放
pub fn centerline_points(
    segments: &[RoadSegmentSpec],
    pick: impl Fn(&RoadSegmentSpec) -> bool,
    spacing: f32,
) -> Vec<Vec2> {
    let mut points = Vec::new();
    for seg in segments.iter().filter(|seg| pick(seg)) {
        let mut along = seg.from + spacing / 2.0;
        while along < seg.to {
            let pos = match seg.axis {
                RoadAxis::NorthSouth => Vec2::new(seg.at, along),
                RoadAxis::EastWest => Vec2::new(along, seg.at),
            };
            if !in_another_street(pos, seg, segments) {
                points.push(pos);
            }
            along += spacing;
        }
    }
    points
}

/// 離 point 最近、而且落在 surfaces（路面、徒步廣場這些走得到的範圍）裡的點：落在最近那一塊裡、
/// 離它的邊緣至少 inset（那一塊比兩倍 inset 還窄時取中線）；沒有任何一塊時不動
pub fn nearest_on(point: Vec2, surfaces: impl IntoIterator<Item = Rect>, inset: f32) -> Vec2 {
    surfaces
        .into_iter()
        .map(|road| {
            let shrink = Vec2::splat(inset).min(road.half_size());
            point.clamp(road.min + shrink, road.max - shrink)
        })
        .min_by(|a, b| {
            a.distance_squared(point)
                .total_cmp(&b.distance_squared(point))
        })
        .unwrap_or(point)
}

/// 一條行人走的路線
#[derive(Debug, Clone, PartialEq)]
pub struct SidewalkLine {
    pub name: String,
    pub points: Vec<Vec2>,
}

/// 每段路兩側各一條行人路線：車行道走兩側人行道的中線（`sections` 是每段路的斷面，順序同 `segments`），
/// 徒步街走離立面四分之一路寬的地方；從路段一端到另一端等距取點，間距最接近 spacing
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
pub fn sidewalk_lines(
    segments: &[RoadSegmentSpec],
    sections: &[Section],
    spacing: f32,
) -> Vec<SidewalkLine> {
    let mut lines = Vec::new();
    for (i, (seg, section)) in segments.iter().zip(sections).enumerate() {
        let laterals = match (seg.kind, section.bands.first(), section.bands.last()) {
            (RoadKind::Asphalt, Some(lo), Some(hi)) => {
                [f32::midpoint(lo.lo, lo.hi), f32::midpoint(hi.lo, hi.hi)]
            }
            _ => [seg.at - seg.width / 4.0, seg.at + seg.width / 4.0],
        };
        let length = seg.to - seg.from;
        let steps = (length / spacing).round().max(1.0) as usize;
        for (side, lateral) in [-1.0_f32, 1.0].into_iter().zip(laterals) {
            #[allow(clippy::cast_precision_loss)]
            let points = (0..=steps)
                .map(|k| {
                    let along = seg.from + length * k as f32 / steps as f32;
                    match seg.axis {
                        RoadAxis::NorthSouth => Vec2::new(lateral, along),
                        RoadAxis::EastWest => Vec2::new(along, lateral),
                    }
                })
                .collect();
            let label = match (seg.axis, side < 0.0) {
                (RoadAxis::NorthSouth, true) => "西側",
                (RoadAxis::NorthSouth, false) => "東側",
                (RoadAxis::EastWest, true) => "北側",
                (RoadAxis::EastWest, false) => "南側",
            };
            lines.push(SidewalkLine {
                name: format!("{}{label}#{i}", seg.street),
                points,
            });
        }
    }
    lines
}
