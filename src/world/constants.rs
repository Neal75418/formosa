//! 世界常數：路面高度與標線偏移、重生高度、地圖邊界型別
//!
//! 道路位置、寬度、邊界與出生點在 `assets/levels/` 的地圖資料檔

use bevy::prelude::*;

/// 車行道路面的高度：貼著物理地面的頂面，車輪和玩家的碰撞體底都落在這個高度
pub const ROAD_Y: f32 = super::map_data::GROUND_HALF_THICKNESS;

/// 人行道比車行道高的距離：只用來決定誰蓋住誰（蓋過車道標線），不是路緣的高度
pub const SIDEWALK_LIFT: f32 = 0.025;

/// 徒步區鋪面比車行道高的距離：只用來決定誰蓋住誰（鋪面蓋在人行道上面）
pub const PAVING_LIFT: f32 = 0.03;

// 玩家重生（出生點在地圖資料檔）
/// 玩家站在地面上時身體中心的高度：碰撞體的底（中心下方 0.7 m）貼著地面。重生、下車時放回這個高度
pub const PLAYER_RESPAWN_Y: f32 = ROAD_Y + 0.7;

// 路面上各層比車行道高多少。由下往上：車道標線、斑馬線、積水、人行道、徒步區鋪面，
// 上面那一層蓋住下面的；相鄰兩層的間距都大於 1 mm
/// 車道標線與斑馬線的厚度
pub const MARKING_THICKNESS: f32 = 0.006;
/// 車道標線的頂面
pub const LANE_LINE_TOP: f32 = 0.010;
/// 斑馬線的頂面（蓋在車道標線上面、被人行道與鋪面蓋住）
pub const ZEBRA_TOP: f32 = 0.018;
/// 下雨時積水的厚度
pub const PUDDLE_THICKNESS: f32 = 0.002;
/// 積水頂面比它所在的路面高多少：車行道上的積水蓋過標線、斑馬線、胎痕，被人行道蓋住
pub const PUDDLE_TOP: f32 = 0.023;
// 各層由下往上的順序在編譯時就檢查
const _: () = assert!(
    LANE_LINE_TOP + 0.001 < ZEBRA_TOP - MARKING_THICKNESS
        && ZEBRA_TOP + 0.001 < PUDDLE_TOP - PUDDLE_THICKNESS
        && PUDDLE_TOP + 0.001 < SIDEWALK_LIFT
        && SIDEWALK_LIFT + 0.002 < PAVING_LIFT
);
/// 斑馬線條紋的中心比車行道高多少
pub const ROAD_MARKING_Y_OFFSET: f32 = ZEBRA_TOP - MARKING_THICKNESS / 2.0;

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
