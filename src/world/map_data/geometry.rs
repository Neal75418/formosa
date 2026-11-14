//! 從路網推算位置的規則與常數（純函式，換地圖時直接沿用）

use bevy::prelude::*;

use super::file::{RoadAxis, RoadSegmentSpec};
use super::layout::Junction;
use crate::world::MapBounds;

/// 車行道兩側人行道的寬度（全路網共用一個值）
pub const SIDEWALK_WIDTH: f32 = 4.0;

/// 行人逃跑目標離越界線（地圖邊界）的距離
pub const FLEE_INSET: f32 = 5.0;

/// 斑馬線中心離交會路路緣的距離
pub const ZEBRA_CROSSING_OFFSET: f32 = 2.5;

/// 判斷交會、重疊時的浮點容差（公尺）
pub const JUNCTION_EPSILON: f32 = 0.01;

/// 地面碰撞體比可活動範圍多出的距離：邊界牆外也要有地
pub const GROUND_MARGIN: f32 = 100.0;

/// 地面碰撞體的半厚
pub const GROUND_HALF_THICKNESS: f32 = 0.1;

/// 隱形邊界牆的中心離邊界的距離
pub const WALL_OFFSET: f32 = 1.0;

/// 隱形邊界牆的半厚
pub const WALL_HALF_THICKNESS: f32 = 0.5;

/// 隱形邊界牆的半高
pub const WALL_HALF_HEIGHT: f32 = 20.0;

/// 隱形邊界牆的中心高度
pub const WALL_CENTER_Y: f32 = 10.0;

/// 邊界牆沿牆方向比邊界多出的長度：四面牆在轉角互相蓋住，不留縫
pub const WALL_OVERHANG: f32 = 20.0;

/// 行人 A* 網格每格的邊長
pub const GRID_CELL_SIZE: f32 = 2.0;

/// 建築裁掉壓到路的部分後，每一邊至少要這麼長
pub const MIN_BUILDING_SIDE: f32 = 3.0;

/// 一面邊界牆的碰撞盒
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WallBox {
    pub center: Vec3,
    pub half_extents: Vec3,
}

/// 行人 A* 網格：原點 (x, z)、格數、每格大小
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GridSpec {
    pub origin: (f32, f32),
    pub width: usize,
    pub height: usize,
    pub cell_size: f32,
}

/// 可活動範圍的中心 (x, z)
fn bounds_center(bounds: &MapBounds) -> (f32, f32) {
    (
        f32::midpoint(bounds.min_x, bounds.max_x),
        f32::midpoint(bounds.min_z, bounds.max_z),
    )
}

/// 地面平板：中心在可活動範圍中央，碰撞體往四周多出 `GROUND_MARGIN`；回傳 (中心, 碰撞體半長)
pub fn ground_for(bounds: &MapBounds) -> (Vec3, Vec3) {
    let (x, z) = bounds_center(bounds);
    let half = Vec3::new(
        (bounds.max_x - bounds.min_x) / 2.0 + GROUND_MARGIN,
        GROUND_HALF_THICKNESS,
        (bounds.max_z - bounds.min_z) / 2.0 + GROUND_MARGIN,
    );
    (Vec3::new(x, 0.0, z), half)
}

/// 隱形邊界牆（東、西、南、北）：中心在邊界外 `WALL_OFFSET`，沿牆方向以可活動範圍中央為中心
pub fn walls_for(bounds: &MapBounds) -> [WallBox; 4] {
    let (x, z) = bounds_center(bounds);
    let along_z = Vec3::new(
        WALL_HALF_THICKNESS,
        WALL_HALF_HEIGHT,
        (bounds.max_z - bounds.min_z) / 2.0 + WALL_OVERHANG,
    );
    let along_x = Vec3::new(
        (bounds.max_x - bounds.min_x) / 2.0 + WALL_OVERHANG,
        WALL_HALF_HEIGHT,
        WALL_HALF_THICKNESS,
    );
    let wall = |center_x: f32, center_z: f32, half_extents: Vec3| WallBox {
        center: Vec3::new(center_x, WALL_CENTER_Y, center_z),
        half_extents,
    };
    [
        wall(bounds.max_x + WALL_OFFSET, z, along_z),
        wall(bounds.min_x - WALL_OFFSET, z, along_z),
        wall(x, bounds.max_z + WALL_OFFSET, along_x),
        wall(x, bounds.min_z - WALL_OFFSET, along_x),
    ]
}

/// 行人 A* 網格：從邊界的西北角起算、蓋滿整個可活動範圍，邊界內的每一點都落在某一格裡
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
pub fn grid_for(bounds: &MapBounds) -> GridSpec {
    let cells = |extent: f32| (extent / GRID_CELL_SIZE).ceil() as usize;
    GridSpec {
        origin: (bounds.min_x, bounds.min_z),
        width: cells(bounds.max_x - bounds.min_x),
        height: cells(bounds.max_z - bounds.min_z),
        cell_size: GRID_CELL_SIZE,
    }
}

/// 路段的路面矩形（x 是世界 X、y 是世界 Z）
pub fn segment_rect(seg: &RoadSegmentSpec) -> Rect {
    let half = seg.width / 2.0;
    match seg.axis {
        RoadAxis::NorthSouth => Rect::new(seg.at - half, seg.from, seg.at + half, seg.to),
        RoadAxis::EastWest => Rect::new(seg.from, seg.at - half, seg.to, seg.at + half),
    }
}

/// 兩個矩形有沒有實際疊在一起（只碰到邊不算）
pub fn rects_overlap(a: Rect, b: Rect) -> bool {
    let overlap = a.intersect(b);
    overlap.width() > JUNCTION_EPSILON && overlap.height() > JUNCTION_EPSILON
}

/// 把建築輪廓裁到不壓路：對每一段壓到的路，從西、東、北、南四邊裡選讓出面積最小的那一邊，
/// 整邊退到路緣。臨街的輪廓因此只切掉伸進路面的那一條；頂到路段盡頭的輪廓則從盡頭那一邊退。
/// 整個被路蓋住的輪廓會裁成寬或深不大於 0 的矩形，由呼叫端檢查
pub fn clip_to_roads(mut rect: Rect, segments: &[RoadSegmentSpec]) -> Rect {
    for seg in segments {
        let road = segment_rect(seg);
        if !rects_overlap(rect, road) {
            continue;
        }
        // (讓出的面積, 裁完的矩形)：保留路以西、以東、以北、以南的部分。
        // 不用 Rect::new：它會把兩個角重新排成 min／max，整個被路蓋住時裁出來的負寬度會變回正的
        let keep = |min: Vec2, max: Vec2| Rect { min, max };
        let cuts = [
            (
                (rect.max.x - road.min.x) * rect.height(),
                keep(rect.min, Vec2::new(road.min.x, rect.max.y)),
            ),
            (
                (road.max.x - rect.min.x) * rect.height(),
                keep(Vec2::new(road.max.x, rect.min.y), rect.max),
            ),
            (
                (rect.max.y - road.min.y) * rect.width(),
                keep(rect.min, Vec2::new(rect.max.x, road.min.y)),
            ),
            (
                (road.max.y - rect.min.y) * rect.width(),
                keep(Vec2::new(rect.min.x, road.max.y), rect.max),
            ),
        ];
        // 面積相同時取排在前面的，結果每次都一樣
        let mut best = cuts[0];
        for cut in &cuts[1..] {
            if cut.0 < best.0 {
                best = *cut;
            }
        }
        rect = best.1;
    }
    rect
}

/// 路段 [from, to] 是否涵蓋 t；兩端各容許 slack。呼叫端傳另一條路的半寬：
/// 等同兩條路的路面矩形相接（含剛好碰到路緣）
pub fn segment_reaches(from: f32, to: f32, t: f32, slack: f32) -> bool {
    t >= from - slack - JUNCTION_EPSILON && t <= to + slack + JUNCTION_EPSILON
}

/// 一個路口有路的那幾邊的斑馬線：(中心, 長度, 是否東西向)，順序北、南、西、東
pub fn zebra_crossings(junction: &Junction, y: f32) -> Vec<(Vec3, f32, bool)> {
    let c = junction.center;
    let (ns, ew) = (junction.ns_width, junction.ew_width);
    [
        (
            Vec3::new(c.x, y, c.z - ew / 2.0 - ZEBRA_CROSSING_OFFSET),
            ns,
            true,
        ),
        (
            Vec3::new(c.x, y, c.z + ew / 2.0 + ZEBRA_CROSSING_OFFSET),
            ns,
            true,
        ),
        (
            Vec3::new(c.x - ns / 2.0 - ZEBRA_CROSSING_OFFSET, y, c.z),
            ew,
            false,
        ),
        (
            Vec3::new(c.x + ns / 2.0 + ZEBRA_CROSSING_OFFSET, y, c.z),
            ew,
            false,
        ),
    ]
    .into_iter()
    .zip(junction.arms)
    .filter_map(|(crossing, has_road)| has_road.then_some(crossing))
    .collect()
}

/// 雙向車道的中心離道路中線的距離：扣掉兩側人行道後車行道寬的 1/4
pub fn lane_offset(total_width: f32) -> f32 {
    let drive_width = (total_width - SIDEWALK_WIDTH * 2.0).max(0.0);
    drive_width * 0.25
}
