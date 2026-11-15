//! 行人核心生命週期（設置、生成、移動、銷毀）

#![allow(
    clippy::needless_pass_by_value,
    clippy::similar_names,
    clippy::items_after_statements
)]

use bevy::prelude::*;
use bevy_rapier3d::prelude::*;
use rand::Rng;

use crate::ai::{AiMovement, PatrolPath};
use crate::combat::{BodyPart, Damageable, Health, HitReaction};
use crate::core::math::look_rotation_y_flat;
use crate::core::PEDESTRIAN_COLLISION_GROUPS;
use crate::pedestrian::behavior::{DailyBehavior, ShelterSeeker};
use crate::pedestrian::components::{
    GunshotTracker, PedState, Pedestrian, PedestrianArm, PedestrianConfig, PedestrianLeg,
    PedestrianPaths, PedestrianState, PedestrianVisuals, SidewalkPath, WalkingAnimation,
    WitnessState,
};
use crate::pedestrian::panic::PanicState;
use crate::pedestrian::pathfinding::AStarPath;
use crate::player::Player;
use crate::world::{sidewalk_lines, MapLayout};

/// 最小生成距離平方 (15.0²)
const MIN_SPAWN_DISTANCE_SQ: f32 = 225.0;

// ============================================================================
// 設置系統
// ============================================================================

/// 初始化行人視覺資源
pub fn setup_pedestrian_visuals(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    commands.insert_resource(PedestrianVisuals::new(&mut meshes, &mut materials));
}

/// 行人路線上相鄰路徑點的間距
const WAYPOINT_SPACING: f32 = 20.0;
/// 行人路徑點的高度：在路面上
const WAYPOINT_Y: f32 = crate::world::ROAD_Y;
/// 行人身體中心到腳底的距離；碰撞體的底也在這裡
const FEET_BELOW_CENTER: f32 = 0.75;
/// 行人碰撞體的半徑
const BODY_RADIUS: f32 = 0.25;

/// 行人路徑：每段路的兩側各一條（往返），由路網推算
pub(crate) fn pedestrian_paths(layout: &MapLayout) -> PedestrianPaths {
    PedestrianPaths {
        sidewalk_paths: sidewalk_lines(&layout.segments, WAYPOINT_SPACING)
            .into_iter()
            .map(|line| {
                let waypoints = line
                    .points
                    .iter()
                    .map(|p| Vec3::new(p.x, WAYPOINT_Y, p.y))
                    .collect();
                SidewalkPath::new(&line.name, waypoints, true)
            })
            .collect(),
    }
}

/// 初始化行人路徑
pub fn setup_pedestrian_paths(mut commands: Commands, layout: Res<MapLayout>) {
    commands.insert_resource(pedestrian_paths(&layout));
    commands.insert_resource(GunshotTracker::default());
}

/// 可以生成行人的路徑點 (路徑編號, 點編號)：離玩家的距離平方大於 min_sq、不超過 max_sq
pub(crate) fn spawn_candidates(
    paths: &PedestrianPaths,
    player_pos: Vec3,
    min_sq: f32,
    max_sq: f32,
) -> Vec<(usize, usize)> {
    paths
        .sidewalk_paths
        .iter()
        .enumerate()
        .flat_map(|(path_idx, path)| {
            path.waypoints
                .iter()
                .enumerate()
                .filter(move |(_, waypoint)| {
                    let dist_sq = waypoint.distance_squared(player_pos);
                    dist_sq > min_sq && dist_sq <= max_sq
                })
                .map(move |(waypoint_idx, _)| (path_idx, waypoint_idx))
        })
        .collect()
}

// ============================================================================
// 生成系統
// ============================================================================

/// 行人生成系統
pub fn pedestrian_spawn_system(
    mut commands: Commands,
    time: Res<Time>,
    mut config: ResMut<PedestrianConfig>,
    paths: Res<PedestrianPaths>,
    visuals: Option<Res<PedestrianVisuals>>,
    player_query: Query<&Transform, With<Player>>,
    ped_query: Query<Entity, With<Pedestrian>>,
) {
    // 等待視覺資源初始化
    let Some(visuals) = visuals else { return };

    // 更新計時器
    config.spawn_timer += time.delta_secs();
    if config.spawn_timer < config.spawn_interval {
        return;
    }
    config.spawn_timer = 0.0;

    // 檢查數量上限
    let current_count = ped_query.iter().count();
    if current_count >= config.max_count {
        return;
    }

    // 取得玩家位置
    let Ok(player_transform) = player_query.single() else {
        return;
    };
    let player_pos = player_transform.translation;

    // 從離玩家不太近也不太遠的路徑點裡隨機挑一個當生成點
    // （整張地圖的路徑點很多，先隨機挑再檢查距離的話幾乎都挑不到附近的）
    let spawn_radius_sq = config.spawn_radius * config.spawn_radius;
    let candidates = spawn_candidates(&paths, player_pos, MIN_SPAWN_DISTANCE_SQ, spawn_radius_sq);
    if candidates.is_empty() {
        return;
    }
    let mut rng = rand::rng();
    let (path_idx, start_idx) = candidates[rng.random_range(0..candidates.len())];
    let path = &paths.sidewalk_paths[path_idx];
    let spawn_pos = path.waypoints[start_idx];

    // 生成行人
    spawn_pedestrian(
        &mut commands,
        spawn_pos,
        path.waypoints.clone(),
        start_idx,
        path.ping_pong,
        &config,
        &visuals,
    );
}

/// 生成單個行人
#[allow(clippy::too_many_lines)]
fn spawn_pedestrian(
    commands: &mut Commands,
    position: Vec3,
    waypoints: Vec<Vec3>,
    start_index: usize,
    ping_pong: bool,
    config: &PedestrianConfig,
    visuals: &PedestrianVisuals,
) {
    // 使用預創建的材質（隨機選擇索引）
    let indices = visuals.random_indices();

    // 人體尺寸常數
    let head_radius = 0.12;
    let torso_height = 0.5;
    let leg_height = 0.45;

    // 計算朝向
    let look_dir = if start_index + 1 < waypoints.len() {
        (waypoints[start_index + 1] - position).normalize_or_zero()
    } else if start_index > 0 {
        (position - waypoints[start_index - 1]).normalize_or_zero()
    } else {
        Vec3::NEG_Z
    };
    let rotation = look_rotation_y_flat(look_dir);

    // 生成行人實體（使用單一 spawn 搭配 with_children 避免 B0004 警告）
    // 注意：Bevy Bundle 限制為 15 個組件，因此分成多個 insert 調用
    commands
        .spawn((
            // 根實體 Transform 組件
            Transform::from_translation(position + Vec3::Y * FEET_BELOW_CENTER)
                .with_rotation(rotation),
            GlobalTransform::default(),
            Visibility::default(),
            InheritedVisibility::default(),
            ViewVisibility::default(),
            // 行人組件
            Pedestrian,
            PedestrianState::default(),
            WalkingAnimation::default(),
            WitnessState::default(),  // 目擊者狀態（GTA 5 風格報警系統）
            ShelterSeeker::default(), // 躲雨行為追蹤
            PanicState::default(),    // 恐慌狀態（GTA 5 風格群體恐慌）
            // 可受傷組件
            Health::default(),
            Damageable,
            HitReaction::default(), // 受傷反應（畏縮、踉蹌、擊退）
        ))
        .insert((
            // 移動組件（分開 insert 以符合 Bundle 大小限制）
            AiMovement {
                walk_speed: config.walk_speed,
                run_speed: config.flee_speed,
                is_running: false,
                arrival_threshold: 0.8,
                move_target: None,
            },
            PatrolPath {
                waypoints: waypoints.clone(),
                // 目標是下一個 waypoint（不是當前位置）
                current_index: if start_index + 1 < waypoints.len() {
                    start_index + 1
                } else {
                    0
                },
                ping_pong,
                forward: true,
                wait_time: 0.0,
                wait_timer: 0.0,
            },
        ))
        .insert((
            // 物理組件（分開 insert 以符合 Bundle 大小限制）
            RigidBody::KinematicPositionBased,
            Collider::capsule_y(FEET_BELOW_CENTER - BODY_RADIUS, BODY_RADIUS),
            PEDESTRIAN_COLLISION_GROUPS,
            KinematicCharacterController {
                offset: CharacterLength::Absolute(0.01),
                ..default()
            },
        ))
        .with_children(|parent| {
            // 頭部（含布娃娃標記）
            parent.spawn((
                Mesh3d(visuals.head_mesh.clone()),
                MeshMaterial3d(visuals.skin_materials[indices.skin].clone()),
                Transform::from_xyz(0.0, torso_height / 2.0 + head_radius + 0.05, 0.0),
                BodyPart::head(),
            ));
            // 頭髮（不需要物理，跟隨頭部）
            parent.spawn((
                Mesh3d(visuals.hair_mesh.clone()),
                MeshMaterial3d(visuals.hair_materials[indices.hair].clone()),
                Transform::from_xyz(0.0, torso_height / 2.0 + head_radius + 0.08, -0.02)
                    .with_scale(Vec3::new(1.0, 0.8, 1.0)),
            ));
            // 軀幹（布娃娃核心）
            parent.spawn((
                Mesh3d(visuals.torso_mesh.clone()),
                MeshMaterial3d(visuals.shirt_materials[indices.shirt].clone()),
                Transform::from_xyz(0.0, 0.0, 0.0),
                BodyPart::torso(),
            ));
            // 左腿（加標記用於動畫和布娃娃）
            parent.spawn((
                Mesh3d(visuals.leg_mesh.clone()),
                MeshMaterial3d(visuals.pants_materials[indices.pants].clone()),
                Transform::from_xyz(-0.08, -torso_height / 2.0 - leg_height / 2.0, 0.0),
                PedestrianLeg { is_left: true },
                BodyPart::left_leg(),
            ));
            // 右腿（加標記用於動畫和布娃娃）
            parent.spawn((
                Mesh3d(visuals.leg_mesh.clone()),
                MeshMaterial3d(visuals.pants_materials[indices.pants].clone()),
                Transform::from_xyz(0.08, -torso_height / 2.0 - leg_height / 2.0, 0.0),
                PedestrianLeg { is_left: false },
                BodyPart::right_leg(),
            ));
            // 左腳（布娃娃標記）
            parent.spawn((
                Mesh3d(visuals.shoe_mesh.clone()),
                MeshMaterial3d(visuals.shoe_materials[indices.shoe].clone()),
                Transform::from_xyz(-0.08, -torso_height / 2.0 - leg_height - 0.025, 0.03),
                BodyPart::left_foot(),
            ));
            // 右腳（布娃娃標記）
            parent.spawn((
                Mesh3d(visuals.shoe_mesh.clone()),
                MeshMaterial3d(visuals.shoe_materials[indices.shoe].clone()),
                Transform::from_xyz(0.08, -torso_height / 2.0 - leg_height - 0.025, 0.03),
                BodyPart::right_foot(),
            ));
            // 左手臂（加標記用於動畫和布娃娃）
            parent.spawn((
                Mesh3d(visuals.arm_mesh.clone()),
                MeshMaterial3d(visuals.shirt_materials[indices.shirt].clone()),
                Transform::from_xyz(-0.22, torso_height / 4.0, 0.0)
                    .with_rotation(Quat::from_rotation_z(0.15)),
                PedestrianArm { is_left: true },
                BodyPart::left_arm(),
            ));
            // 右手臂（加標記用於動畫和布娃娃）
            parent.spawn((
                Mesh3d(visuals.arm_mesh.clone()),
                MeshMaterial3d(visuals.shirt_materials[indices.shirt].clone()),
                Transform::from_xyz(0.22, torso_height / 4.0, 0.0)
                    .with_rotation(Quat::from_rotation_z(-0.15)),
                PedestrianArm { is_left: false },
                BodyPart::right_arm(),
            ));
        });
}

// ============================================================================
// 移動系統
// ============================================================================

// ============================================================================
// 移動輔助函數
// ============================================================================
/// 根據狀態獲取移動速度
fn get_pedestrian_speed(state: PedState, config: &PedestrianConfig) -> f32 {
    match state {
        PedState::Fleeing => config.flee_speed,
        PedState::Walking => config.walk_speed,
        PedState::Idle | PedState::CallingPolice => 0.0,
    }
}

/// 根據狀態獲取移動目標
fn get_movement_target(
    state: &PedestrianState,
    current_pos: Vec3,
    patrol: &PatrolPath,
    flee: Rect,
) -> Option<Vec3> {
    if state.state == PedState::Fleeing {
        if let Some(threat_pos) = state.last_threat_pos {
            let away_dir = (current_pos - threat_pos).normalize_or_zero();
            let flee_target = current_pos + away_dir * 20.0;
            // 逃跑目標限制在越界線內縮 5 m 的範圍
            let clamped = Vec3::new(
                flee_target.x.clamp(flee.min.x, flee.max.x),
                flee_target.y,
                flee_target.z.clamp(flee.min.y, flee.max.y),
            );
            return Some(clamped);
        }
    }
    patrol.current_waypoint()
}

/// 行人移動系統
///
/// 只處理沒有 `AStarPath` 的行人（有 `AStarPath` 的由 `astar_movement_system` 處理）。
/// 當行人有 `DailyBehavior` 時，尊重其 `speed_multiplier()`（看手機、休息等行為速度為 0）。
pub fn pedestrian_movement_system(
    time: Res<Time>,
    config: Res<PedestrianConfig>,
    mut ped_query: Query<
        (
            &Pedestrian,
            &PedestrianState,
            &mut Transform,
            &mut PatrolPath,
            &mut AiMovement,
            &mut KinematicCharacterController,
            Option<&DailyBehavior>,
        ),
        Without<AStarPath>,
    >,
    layout: Res<MapLayout>,
) {
    let dt = time.delta_secs();
    let flee = layout.flee_area();

    for (_ped, state, mut transform, mut patrol, movement, mut controller, daily_behavior) in
        &mut ped_query
    {
        let mut speed = get_pedestrian_speed(state.state, &config);

        // 非逃跑狀態下，尊重 DailyBehavior 的速度倍率
        if state.state != PedState::Fleeing {
            if let Some(behavior) = daily_behavior {
                speed *= behavior.behavior.speed_multiplier();
            }
        }

        if speed <= 0.0 {
            continue;
        }

        let current_pos = transform.translation;
        let Some(target_pos) = get_movement_target(state, current_pos, &patrol, flee) else {
            continue;
        };

        let direction = (target_pos - current_pos).normalize_or_zero();
        let flat_direction = Vec3::new(direction.x, 0.0, direction.z).normalize_or_zero();

        if flat_direction.length_squared() < 0.001 {
            continue;
        }

        // 更新朝向
        let target_rotation = Quat::from_rotation_y((-flat_direction.x).atan2(-flat_direction.z));
        transform.rotation = transform.rotation.slerp(target_rotation, dt * 5.0);

        // 移動（加重力）
        let velocity = flat_direction * speed;
        controller.translation = Some(velocity * dt + Vec3::new(0.0, -9.8 * dt, 0.0));

        // 檢查是否到達目標
        let flat_dist_sq =
            (target_pos.x - current_pos.x).powi(2) + (target_pos.z - current_pos.z).powi(2);
        if flat_dist_sq < movement.arrival_threshold.powi(2) && state.state != PedState::Fleeing {
            patrol.advance();
        }
    }
}

// ============================================================================
// 清理系統
// ============================================================================

/// 卡住判定的移動閾值（小於此距離視為沒有移動）
const STUCK_MOVEMENT_THRESHOLD_SQ: f32 = 0.25; // 0.5² 公尺
/// 卡住超時時間（秒）
const STUCK_TIMEOUT: f32 = 5.0;

/// 行人消失系統（距離玩家太遠或卡住時移除）
pub fn pedestrian_despawn_system(
    mut commands: Commands,
    time: Res<Time>,
    config: Res<PedestrianConfig>,
    player_query: Query<&Transform, With<Player>>,
    mut ped_query: Query<(Entity, &Transform, &mut PedestrianState), With<Pedestrian>>,
    layout: Res<MapLayout>,
) {
    let Ok(player_transform) = player_query.single() else {
        return;
    };
    let player_pos = player_transform.translation;
    let dt = time.delta_secs();

    // 越界即移除的範圍：地圖邊界
    let area = layout.pedestrian_area();

    // 使用 distance_squared 避免 sqrt
    let despawn_radius_sq = config.despawn_radius * config.despawn_radius;
    for (entity, transform, mut state) in &mut ped_query {
        let current_pos = transform.translation;

        // 超出地圖邊界，立即移除
        if current_pos.x < area.min.x
            || current_pos.x > area.max.x
            || current_pos.z < area.min.y
            || current_pos.z > area.max.y
        {
            commands.entity(entity).despawn();
            continue;
        }

        let dist_sq = current_pos.distance_squared(player_pos);

        // 距離太遠，移除
        if dist_sq > despawn_radius_sq {
            commands.entity(entity).despawn();
            continue;
        }

        // 卡住檢測：檢查是否在同一位置停留太久
        let movement_sq = current_pos.distance_squared(state.last_recorded_pos);
        if movement_sq < STUCK_MOVEMENT_THRESHOLD_SQ {
            state.stuck_timer += dt;
            if state.stuck_timer > STUCK_TIMEOUT {
                // 卡住太久，移除
                commands.entity(entity).despawn();
            }
        } else {
            // 有移動，重置計時器並更新位置
            state.stuck_timer = 0.0;
            state.last_recorded_pos = current_pos;
        }
    }
}

/// 逃跑範圍四邊各一組往外逃的行人 (位置, 威脅位置)：依序是東、西、南、北，
/// 每邊先是離邊線 offset 的那個（offset 是正的在界外），再是另一側對稱的那個
#[cfg(test)]
pub(crate) fn outward_fleers(flee: Rect, offset: f32) -> Vec<(Vec3, Vec3)> {
    let x = |x: f32| Vec3::new(x, 0.0, 0.0);
    let z = |z: f32| Vec3::new(0.0, 0.0, z);
    [offset, -offset]
        .map(|d| {
            [
                (x(flee.max.x + d), x(flee.max.x + d - 10.0)),
                (x(flee.min.x - d), x(flee.min.x - d + 10.0)),
                (z(flee.max.y + d), z(flee.max.y + d - 10.0)),
                (z(flee.min.y - d), z(flee.min.y - d + 10.0)),
            ]
        })
        .concat()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 只跑行人消失系統：玩家站在 player，回傳每個行人跑完一次後還在不在
    fn despawn_survivors(player: Vec3, peds: &[Vec3]) -> Vec<bool> {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        crate::world::install_map(&mut app);
        app.init_resource::<PedestrianConfig>()
            .add_systems(Update, pedestrian_despawn_system);
        app.world_mut()
            .spawn((Player::default(), Transform::from_translation(player)));
        let ids: Vec<Entity> = peds
            .iter()
            .map(|p| {
                app.world_mut()
                    .spawn((
                        Pedestrian,
                        PedestrianState::default(),
                        Transform::from_translation(*p),
                    ))
                    .id()
            })
            .collect();
        app.update();
        ids.iter()
            .map(|e| app.world().get_entity(*e).is_ok())
            .collect()
    }

    #[test]
    fn spawn_candidates_are_the_waypoints_at_a_middle_distance() {
        // 玩家在原點；路徑點離玩家 10、15、20、40、41 m：太近（≤ 15）和太遠（> 40）的不要
        let at = |x: f32| Vec3::new(x, 0.0, 0.0);
        let paths = PedestrianPaths {
            sidewalk_paths: vec![
                SidewalkPath::new("近", vec![at(10.0), at(15.0), at(20.0)], true),
                SidewalkPath::new("遠", vec![at(-40.0), at(-41.0)], true),
            ],
        };
        assert_eq!(
            spawn_candidates(&paths, Vec3::ZERO, MIN_SPAWN_DISTANCE_SQ, 40.0 * 40.0),
            [(0, 2), (1, 0)]
        );
    }

    #[test]
    fn pedestrian_paths_cover_both_sides_of_every_segment() {
        let layout = crate::world::ximending_layout();
        let paths = pedestrian_paths(&layout);
        assert_eq!(paths.sidewalk_paths.len(), layout.segments.len() * 2);
        for path in &paths.sidewalk_paths {
            assert!(path.ping_pong && path.waypoints.len() >= 2);
            assert!(path.waypoints.iter().all(|p| p.y == WAYPOINT_Y));
        }
    }

    #[test]
    fn pedestrians_can_spawn_near_the_player_anywhere_on_the_map() {
        // 路徑點要涵蓋整張地圖：站在任何一個號誌路口或出生點，附近都挑得到生成點
        let layout = crate::world::ximending_layout();
        let paths = pedestrian_paths(&layout);
        let radius = PedestrianConfig::default().spawn_radius;
        let spawn = Vec3::new(layout.spawn.x, 0.7, layout.spawn.y);
        let places = layout
            .signals
            .iter()
            .map(|junction| junction.center + Vec3::Y * 0.7)
            .chain([spawn]);
        for player in places {
            let candidates =
                spawn_candidates(&paths, player, MIN_SPAWN_DISTANCE_SQ, radius * radius);
            assert!(!candidates.is_empty(), "{player} 附近挑不到生成點");
        }
    }

    #[test]
    fn pedestrians_beyond_map_bounds_are_removed() {
        // 越界線是地圖邊界：界線內 0.5 m 留下、界線外 0.5 m 移除；玩家站在界線上，兩個行人都在 60 m 的消失半徑內
        let b = crate::world::ximending_layout().bounds;
        // 四邊各一例：(界線上的點, 往界內的方向)
        let edges = [
            (Vec3::new(b.min_x, 0.0, 0.0), Vec3::X),
            (Vec3::new(b.max_x, 0.0, 0.0), Vec3::NEG_X),
            (Vec3::new(0.0, 0.0, b.min_z), Vec3::Z),
            (Vec3::new(0.0, 0.0, b.max_z), Vec3::NEG_Z),
        ];
        for (edge, inward) in edges {
            assert_eq!(
                despawn_survivors(edge, &[edge + inward * 0.5, edge - inward * 0.5]),
                [true, false],
                "{edge}"
            );
        }
    }

    fn fleeing_from(threat: Vec3) -> PedestrianState {
        PedestrianState {
            state: PedState::Fleeing,
            last_threat_pos: Some(threat),
            ..default()
        }
    }

    #[test]
    fn flee_target_stays_5m_inside_map_bounds() {
        // 背對威脅逃 20 m 的目標，超出範圍時被夾回；沒超出範圍的照原值
        let patrol = PatrolPath::new(Vec::new());
        let layout = crate::world::ximending_layout();
        let flee = layout.flee_area();
        let b = &layout.bounds;
        assert_eq!(
            (flee.min.x, flee.max.x, flee.min.y, flee.max.y),
            (b.min_x + 5.0, b.max_x - 5.0, b.min_z + 5.0, b.max_z - 5.0)
        );
        let target = |pos: Vec3, threat: Vec3| {
            get_movement_target(&fleeing_from(threat), pos, &patrol, flee).expect("逃跑一定有目標")
        };
        // 四邊各一個離邊線 1 m、往外逃的行人：目標剛好夾在邊線上
        let fleers = outward_fleers(flee, -1.0);
        assert_eq!(target(fleers[0].0, fleers[0].1).x, flee.max.x);
        assert_eq!(target(fleers[1].0, fleers[1].1).x, flee.min.x);
        assert_eq!(target(fleers[2].0, fleers[2].1).z, flee.max.y);
        assert_eq!(target(fleers[3].0, fleers[3].1).z, flee.min.y);
        assert_eq!(
            target(Vec3::new(50.0, 0.0, 0.0), Vec3::new(40.0, 0.0, 0.0)).x,
            70.0
        );
    }

    /// 沒有 A* 路徑的逃跑行人（位置, 威脅位置）跑兩次 update（第一次的 dt 是 0），回傳控制器這一幀的水平位移
    fn patrol_flee_steps(peds: &[(Vec3, Vec3)]) -> Vec<Vec3> {
        use bevy::time::TimeUpdateStrategy;
        use std::time::Duration;

        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        crate::world::install_map(&mut app);
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f32(
            1.0 / 60.0,
        )))
        .init_resource::<PedestrianConfig>()
        .add_systems(Update, pedestrian_movement_system);
        let ids: Vec<Entity> = peds
            .iter()
            .map(|&(pos, threat)| {
                app.world_mut()
                    .spawn((
                        Pedestrian,
                        fleeing_from(threat),
                        Transform::from_translation(pos),
                        PatrolPath::new(Vec::new()),
                        AiMovement::default(),
                        KinematicCharacterController::default(),
                    ))
                    .id()
            })
            .collect();
        app.update();
        app.update();
        ids.iter()
            .map(|e| {
                let t = app
                    .world()
                    .get::<KinematicCharacterController>(*e)
                    .and_then(|c| c.translation)
                    .unwrap_or(Vec3::ZERO);
                Vec3::new(t.x, 0.0, t.z)
            })
            .collect()
    }

    #[test]
    fn patrol_flee_direction_clamped_5m_inside_map_bounds() {
        // 移動系統把逃跑範圍傳給 get_movement_target：每邊兩個往外逃的行人，界外 0.5 m 的被夾回、方向反轉，界內 0.5 m 的照樣往外
        let flee = crate::world::ximending_layout().flee_area();
        let s = patrol_flee_steps(&outward_fleers(flee, 0.5));
        assert!(s[0].x < 0.0 && s[4].x > 0.0, "東：{s:?}");
        assert!(s[1].x > 0.0 && s[5].x < 0.0, "西：{s:?}");
        assert!(s[2].z < 0.0 && s[6].z > 0.0, "南：{s:?}");
        assert!(s[3].z > 0.0 && s[7].z < 0.0, "北：{s:?}");
    }

    #[test]
    fn a_pedestrian_spawns_with_feet_and_collider_on_the_ground() {
        use bevy::ecs::system::RunSystemOnce;
        // 行人生成在路徑點上：碰撞體的底和看得到的腳底都要貼著路面，不浮著也不陷進去
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, TransformPlugin))
            .init_resource::<Assets<Mesh>>()
            .init_resource::<Assets<StandardMaterial>>();
        let point = Vec3::new(3.0, WAYPOINT_Y, 4.0);
        app.world_mut()
            .run_system_once(
                move |mut commands: Commands,
                      mut meshes: ResMut<Assets<Mesh>>,
                      mut materials: ResMut<Assets<StandardMaterial>>| {
                    let visuals = PedestrianVisuals::new(&mut meshes, &mut materials);
                    spawn_pedestrian(
                        &mut commands,
                        point,
                        vec![point, point + Vec3::X * 10.0],
                        0,
                        false,
                        &PedestrianConfig::default(),
                        &visuals,
                    );
                },
            )
            .unwrap();
        app.update();
        let world = app.world_mut();
        let (root, bottom) = world
            .query::<(Entity, &Transform, &Collider)>()
            .iter(world)
            .map(|(entity, transform, collider)| {
                (
                    entity,
                    transform.translation.y + collider.raw.compute_local_aabb().mins.y,
                )
            })
            .next()
            .expect("有行人");
        // 腳底：行人身上所有 mesh 的最低點
        let meshes = world.resource::<Assets<Mesh>>();
        let mut lowest = f32::INFINITY;
        let mut stack = vec![root];
        while let Some(entity) = stack.pop() {
            if let Some(children) = world.get::<Children>(entity) {
                stack.extend(children.iter());
            }
            let (Some(mesh), Some(global)) = (
                world.get::<Mesh3d>(entity),
                world.get::<GlobalTransform>(entity),
            ) else {
                continue;
            };
            if let Some(positions) = meshes
                .get(&mesh.0)
                .and_then(|m| m.attribute(Mesh::ATTRIBUTE_POSITION))
                .and_then(bevy::mesh::VertexAttributeValues::as_float3)
            {
                for p in positions {
                    lowest = lowest.min(global.transform_point(Vec3::from(*p)).y);
                }
            }
        }
        let ground = crate::world::ROAD_Y;
        assert!((bottom - ground).abs() < 0.03, "碰撞體底在 {bottom}");
        assert!((lowest - ground).abs() < 0.03, "腳底在 {lowest}");
    }
}
