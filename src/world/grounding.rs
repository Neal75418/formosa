//! 站在地上的角色浮在地面上方幾公分時放回地面
//!
//! 角色控制器在離地「間隙＋5 cm」內就回報著地，而玩家、行人、敵人、警察都只在沒著地時才往下掉；
//! 被牆或別的角色往上推一點、或是落地時剛好停在那一層裡，就會一直浮著。
//! 這裡在每一幀開始時往正下方打一條射線，回報著地、但浮起超過 1.5 cm 的放回離地剛好一個間隙的高度。
//! 不用角色控制器的「貼地吸附」：它推著建築的內角時會把角色拉進地面

use bevy::prelude::*;
use bevy_rapier3d::prelude::*;

/// 浮起超過這個距離（加上間隙）才放回：控制器自己停在地面上時也會在間隙上下一兩公分，
/// 放得更貼的話，控制器下一幀常會把它往上推回去，變成上下抖
const SETTLE_THRESHOLD: f32 = 0.015;
/// 只處理離地這麼近的：比這遠的交給各自的重力
const SETTLE_RANGE: f32 = 0.08;
/// 射線從碰撞體的底往上這麼多開始打，避免起點剛好在地面裡
const RAY_LIFT: f32 = 0.02;

/// 角色控制器的間隙換算成公尺（相對的那種是乘上角色的高度）
fn offset_in_metres(offset: CharacterLength, height: f32) -> f32 {
    match offset {
        CharacterLength::Absolute(value) => value,
        CharacterLength::Relative(ratio) => ratio * height,
    }
}

/// 上一幀角色控制器回報著地、但浮在地面上方 1.5～8 cm（扣掉間隙）的角色，放回離地剛好一個間隙的高度。
/// 沒回報著地的不動：還在掉的（跳躍落下、剛生成）直接放到地面上的話，
/// 下一幀照樣有往下的位移，會從貼著地面的地方穿進去
pub fn settle_grounded_characters(
    rapier: ReadRapierContext,
    mut characters: Query<(
        Entity,
        &mut Transform,
        &Collider,
        &KinematicCharacterController,
        &KinematicCharacterControllerOutput,
    )>,
) {
    let Ok(rapier) = rapier.single() else {
        return;
    };
    for (entity, mut transform, collider, controller, output) in &mut characters {
        if !output.grounded {
            continue;
        }
        let aabb = collider.raw.compute_local_aabb();
        let bottom = transform.translation.y + aabb.mins.y;
        let offset = offset_in_metres(controller.offset, aabb.maxs.y - aabb.mins.y);
        let origin = Vec3::new(
            transform.translation.x,
            bottom + RAY_LIFT,
            transform.translation.z,
        );
        let filter = QueryFilter::default()
            .exclude_collider(entity)
            .exclude_sensors();
        let Some((_, toi)) =
            rapier.cast_ray(origin, Vec3::NEG_Y, SETTLE_RANGE + RAY_LIFT, true, filter)
        else {
            continue;
        };
        let gap = toi - RAY_LIFT;
        if gap > offset + SETTLE_THRESHOLD {
            transform.translation.y -= gap - offset;
        }
    }
}

#[cfg(test)]
mod tests {
    use bevy::state::app::StatesPlugin;

    use super::*;
    use crate::core::AppState;

    #[test]
    fn the_world_plugin_runs_the_settling_before_each_frame() {
        // 遊戲裡由世界外掛排在 PreUpdate：各角色的測試是自己加上這個系統，這裡確認遊戲真的有排
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default(), StatesPlugin))
            .init_state::<AppState>()
            .init_asset::<Image>()
            .init_asset::<Mesh>()
            .init_asset::<StandardMaterial>()
            .add_plugins(crate::world::WorldPlugin);
        let names: Vec<String> = app
            .world_mut()
            .schedule_scope(PreUpdate, |world, schedule| {
                schedule.initialize(world).expect("排程建得起來");
                schedule
                    .systems()
                    .expect("已初始化")
                    .map(|(_, system)| system.name().to_string())
                    .collect()
            });
        assert!(
            names
                .iter()
                .any(|name| name.ends_with("settle_grounded_characters")),
            "{names:?}"
        );
    }
}
