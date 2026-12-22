//! NPC 車輛相關組件

use bevy::prelude::*;

use crate::vehicle::Track;

/// NPC 車：沿車道網開。`npc_vehicle_ai` 每幀決定加速度與轉向，`npc_vehicle_motion_system` 照著移動
#[derive(Component, Debug, Clone)]
pub struct NpcVehicle {
    /// 現在沿著哪裡開
    pub track: Track,
    /// 照哪一條路線開（`MapLayout::routes` 的索引）；None 是哪裡走得通就往哪裡
    pub route: Option<usize>,
    /// 決定要停的那一條停止線（號誌點、方向的索引）：車頭滑過線一點時仍然管著車，綠燈才放掉
    pub held_line: Option<(usize, usize)>,
    /// 停在什麼東西後面、停了幾秒；前面的號誌還沒綠的時間不算
    pub blocked: Option<(Entity, f32)>,
    /// 和這幾台 NPC 車互相擋住，輪到自己先走：不理會它們，每一台直到不擋路或動起來
    pub going_past: Vec<Entity>,
    /// 這一幀的加速度（m/s²，煞車是負的）
    pub accel: f32,
    /// 這一幀的轉向角速度（rad/s，往右是正的）
    pub yaw_rate: f32,
}

impl NpcVehicle {
    /// 在第 strip 條車道段上、照第 route 條路線開
    pub fn new(strip: usize, route: Option<usize>) -> Self {
        Self {
            track: Track::Strip(strip),
            route,
            held_line: None,
            blocked: None,
            going_past: Vec::new(),
            accel: 0.0,
            yaw_rate: 0.0,
        }
    }
}
