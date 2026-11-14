//! 世界常數：路面高度與標線偏移、重生高度、地圖邊界型別
//!
//! 道路位置、寬度、邊界與出生點在 `assets/levels/` 的地圖資料檔

use bevy::prelude::*;

/// 道路 Y 軸高度
pub const ROAD_Y: f32 = 0.05;

/// 徒步區鋪面比車行道高的距離
pub const PAVING_LIFT: f32 = 0.15;

// 玩家重生（出生點在地圖資料檔）
/// 重生時角色 Y 軸高度（含角色自身高度偏移）
pub const PLAYER_RESPAWN_Y: f32 = 0.7;

// 路面標線
/// 路面標線 Y 軸偏移（避免 Z-fighting）
pub const ROAD_MARKING_Y_OFFSET: f32 = 0.01;

/// 地圖邊界（XZ 平面），由地圖資料檔決定；用於限制 NPC／車輛不駛出地圖
/// 值略小於邊界牆位置，確保實體在可見區域內
#[derive(Resource, Clone, Debug)]
pub struct MapBounds {
    pub min_x: f32,
    pub max_x: f32,
    pub min_z: f32,
    pub max_z: f32,
}

impl MapBounds {
    /// 將座標夾持在邊界內
    pub fn clamp_position(&self, x: f32, z: f32) -> (f32, f32) {
        (
            x.clamp(self.min_x, self.max_x),
            z.clamp(self.min_z, self.max_z),
        )
    }
}
