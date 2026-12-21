//! 騎樓：一般建築正面一樓往內退出來的走道（純函式）
//!
//! 只算範圍；蓋 mesh 與碰撞體、鋪地磚、行人網格都讀這裡的結果

use bevy::prelude::*;

use super::file::RoadKind;
use super::layout::PlacedBuilding;
use super::placement::Side;
use crate::world::FLOOR_HEIGHT;

/// 騎樓從建築正面往內多深（含柱子）
pub const ARCADE_DEPTH: f32 = 3.5;

/// 騎樓多高：一層樓
pub const ARCADE_HEIGHT: f32 = FLOOR_HEIGHT;

/// 柱子的邊長（方柱）
pub const ARCADE_COLUMN: f32 = 0.5;

/// 柱心距的上限
const ARCADE_MAX_SPAN: f32 = 6.0;

/// 一棟建築的騎樓（x 是世界 X、y 是世界 Z）
#[derive(Debug, Clone, PartialEq)]
pub struct Arcade {
    /// 開在哪一面（就是建築的正面）
    pub side: Side,
    /// 走道：建築正面往內 `ARCADE_DEPTH`、整個面寬，含柱子
    pub walkway: Rect,
    /// 一樓的實心範圍：建築扣掉走道
    pub ground_floor: Rect,
    /// 柱子：正面那一排，外緣貼著正面，兩端的貼著側牆
    pub columns: Vec<Rect>,
    /// 鋪地磚的範圍：從立面線到一樓的牆（正面退在立面線後面時比走道深）
    pub floor: Rect,
}

impl PlacedBuilding {
    /// 正面臨車行道、2 層以上的一般建築才有騎樓；其餘（含地標，地標不記臨的路）是 `None`
    pub fn arcade(&self) -> Option<Arcade> {
        let road = self.front_road?;
        // 樓高是樓層數乘層高，留一點浮點誤差
        let two_floors = self.size.y >= 2.0 * FLOOR_HEIGHT - 1e-3;
        if road.kind != RoadKind::Asphalt || !two_floors {
            return None;
        }
        let rect = self.rect();
        let side = self.facing;
        let walkway = front_strip(rect, side, ARCADE_DEPTH);
        Some(Arcade {
            side,
            walkway,
            ground_floor: behind_strip(rect, side, ARCADE_DEPTH),
            columns: columns(front_strip(rect, side, ARCADE_COLUMN), side),
            floor: grow(walkway, side, road.gap),
        })
    }
}

/// rect 靠 side 那一面、往內 depth 的一條
fn front_strip(rect: Rect, side: Side, depth: f32) -> Rect {
    let (mut min, mut max) = (rect.min, rect.max);
    match side {
        Side::North => max.y = min.y + depth,
        Side::South => min.y = max.y - depth,
        Side::West => max.x = min.x + depth,
        Side::East => min.x = max.x - depth,
    }
    Rect { min, max }
}

/// rect 扣掉靠 side 那一面、往內 depth 的一條之後剩下的
fn behind_strip(rect: Rect, side: Side, depth: f32) -> Rect {
    front_strip(rect, side.opposite(), along_depth(rect, side) - depth)
}

/// rect 從 side 那一面量到對面有多深
fn along_depth(rect: Rect, side: Side) -> f32 {
    match side {
        Side::North | Side::South => rect.height(),
        Side::West | Side::East => rect.width(),
    }
}

/// rect 往 side 那一面外推 distance
fn grow(rect: Rect, side: Side, distance: f32) -> Rect {
    let (mut min, mut max) = (rect.min, rect.max);
    match side {
        Side::North => min.y -= distance,
        Side::South => max.y += distance,
        Side::West => min.x -= distance,
        Side::East => max.x += distance,
    }
    Rect { min, max }
}

/// 在一條柱子那麼深的帶子裡等距排柱子：跨數 ⌈(面寬 − 柱寬) ÷ 柱心距上限⌉，兩端貼著帶子的兩頭
fn columns(row: Rect, side: Side) -> Vec<Rect> {
    let (lo, hi) = match side {
        Side::North | Side::South => (row.min.x, row.max.x),
        Side::West | Side::East => (row.min.y, row.max.y),
    };
    let spans = ((hi - lo - ARCADE_COLUMN) / ARCADE_MAX_SPAN)
        .ceil()
        .max(1.0);
    let step = (hi - lo - ARCADE_COLUMN) / spans;
    (0..=spans as u32)
        .map(|i| {
            let start = lo + step * i as f32;
            let end = start + ARCADE_COLUMN;
            match side {
                Side::North | Side::South => Rect {
                    min: Vec2::new(start, row.min.y),
                    max: Vec2::new(end, row.max.y),
                },
                Side::West | Side::East => Rect {
                    min: Vec2::new(row.min.x, start),
                    max: Vec2::new(row.max.x, end),
                },
            }
        })
        .collect()
}
