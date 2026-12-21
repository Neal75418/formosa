//! 角色生成系統
//!
//! 玩家角色和 AI 掩體點的生成

use crate::ai::CoverPoint;
use crate::combat::{
    Armor, Damageable, Health, HitReaction, PlayerArm, PlayerHand, Weapon, WeaponInventory,
    WeaponStats,
};
use crate::core::PLAYER_COLLISION_GROUPS;
use crate::player::{DodgeState, Player};
use crate::world::{
    parked_car_position, parked_scooter_position, trash_can_points, vending_machine_points,
    CurbPoint, MapLayout, PlayerInteriorState,
};
use bevy::prelude::*;
use bevy_rapier3d::prelude::*;

/// 生成程序化人形角色（台灣年輕人風格）
/// 完整關節系統：肩關節、肘關節、髖關節、膝關節、腳踝
/// 身高約 1.7 公尺（遊戲單位）
#[allow(clippy::too_many_lines)]
pub fn spawn_player_character(
    commands: &mut Commands,
    meshes: &mut ResMut<Assets<Mesh>>,
    materials: &mut ResMut<Assets<StandardMaterial>>,
    position: Vec3,
    player: Player,
) -> Entity {
    // 碰撞體參數
    const COLLIDER_HALF_HEIGHT: f32 = 0.45;
    const COLLIDER_RADIUS: f32 = 0.25;

    // 身體比例常數（相對於碰撞體中心）
    const HEAD_Y: f32 = 0.58;
    const NECK_Y: f32 = 0.42;
    const CHEST_Y: f32 = 0.18;
    const WAIST_Y: f32 = -0.02;
    const HIP_Y: f32 = -0.10;

    // === 材質定義 ===
    let skin_color = Color::srgb(0.96, 0.80, 0.69); // 亞洲膚色
    let hair_color = Color::srgb(0.1, 0.08, 0.05); // 深黑髮
    let shirt_color = Color::srgb(0.2, 0.5, 0.9); // 藍色 T 恤
    let pants_color = Color::srgb(0.2, 0.2, 0.25); // 深色牛仔褲
    let shoe_color = Color::srgb(0.95, 0.95, 0.95); // 白色球鞋

    let skin_mat = materials.add(StandardMaterial {
        base_color: skin_color,
        perceptual_roughness: 0.6,
        ..default()
    });
    let hair_mat = materials.add(StandardMaterial {
        base_color: hair_color,
        perceptual_roughness: 0.9,
        ..default()
    });
    let shirt_mat = materials.add(StandardMaterial {
        base_color: shirt_color,
        perceptual_roughness: 0.8,
        ..default()
    });
    let pants_mat = materials.add(StandardMaterial {
        base_color: pants_color,
        perceptual_roughness: 0.7,
        ..default()
    });
    let shoe_mat = materials.add(StandardMaterial {
        base_color: shoe_color,
        perceptual_roughness: 0.5,
        ..default()
    });
    let eye_white_mat = materials.add(StandardMaterial {
        base_color: Color::srgb(0.95, 0.95, 0.95),
        ..default()
    });
    let eye_iris_mat = materials.add(StandardMaterial {
        base_color: Color::srgb(0.15, 0.1, 0.05),
        ..default()
    });
    let lip_mat = materials.add(StandardMaterial {
        base_color: Color::srgb(0.85, 0.55, 0.55),
        perceptual_roughness: 0.4,
        ..default()
    });

    // 生成主體
    let collider_center_y = COLLIDER_HALF_HEIGHT + COLLIDER_RADIUS;
    let spawn_pos = position + Vec3::new(0.0, collider_center_y, 0.0);

    // 初始化玩家武器庫存
    let mut weapon_inventory = WeaponInventory::default();
    weapon_inventory.add_weapon(Weapon::new(WeaponStats::pistol()));
    weapon_inventory.add_weapon(Weapon::new(WeaponStats::smg()));
    weapon_inventory.add_weapon(Weapon::new(WeaponStats::shotgun()));
    weapon_inventory.add_weapon(Weapon::new(WeaponStats::rifle()));

    let player_entity = commands
        .spawn((
            Transform::from_translation(spawn_pos),
            GlobalTransform::default(),
            Visibility::default(),
            InheritedVisibility::default(),
            ViewVisibility::default(),
            RigidBody::KinematicPositionBased,
            Collider::capsule_y(COLLIDER_HALF_HEIGHT, COLLIDER_RADIUS),
            KinematicCharacterController {
                slide: true,
                // 地圖是平的，不需要往下吸附；跑進建築的內角時，吸附會在某一幀把玩家拉進地面
                snap_to_ground: None,
                ..default()
            },
            player,
            crate::core::ThirdPersonCameraTarget,
            Name::new("Player"),
            weapon_inventory,
            Health::new(100.0),
            Armor::default(),
            Damageable,
        ))
        .insert(DodgeState::default())
        .insert(crate::player::ClimbState::default())
        .insert(HitReaction::default())
        .insert(PlayerInteriorState::default())
        .insert(crate::combat::PlayerCoverState::default())
        .insert(crate::combat::ExplosiveInventory {
            grenades: 3,
            molotovs: 2,
            sticky_bombs: 1,
            selected: Some(crate::combat::ExplosiveType::Grenade),
            throw_cooldown: 0.0,
        })
        .insert(crate::wanted::PlayerSurrenderState::default())
        .insert(crate::vehicle::PlayerTheftState::default())
        .insert(crate::player::PlayerSprintState::default())
        .insert(crate::player::Stamina::default())
        .insert(PLAYER_COLLISION_GROUPS)
        .with_children(|parent| {
            // === 頭部 ===
            let head_radius = 0.12;
            parent.spawn((
                Mesh3d(meshes.add(Sphere::new(head_radius))),
                MeshMaterial3d(skin_mat.clone()),
                Transform::from_xyz(0.0, HEAD_Y, 0.0).with_scale(Vec3::new(0.95, 1.0, 0.9)),
            ));

            // 眼白
            let eye_y = HEAD_Y + 0.015;
            let eye_z = head_radius * 0.85;
            let eye_spacing = 0.038;
            parent.spawn((
                Mesh3d(meshes.add(Sphere::new(0.02))),
                MeshMaterial3d(eye_white_mat.clone()),
                Transform::from_xyz(eye_spacing, eye_y, eye_z).with_scale(Vec3::new(1.2, 0.8, 0.5)),
            ));
            parent.spawn((
                Mesh3d(meshes.add(Sphere::new(0.02))),
                MeshMaterial3d(eye_white_mat.clone()),
                Transform::from_xyz(-eye_spacing, eye_y, eye_z)
                    .with_scale(Vec3::new(1.2, 0.8, 0.5)),
            ));

            // 瞳孔
            parent.spawn((
                Mesh3d(meshes.add(Sphere::new(0.009))),
                MeshMaterial3d(eye_iris_mat.clone()),
                Transform::from_xyz(eye_spacing, eye_y, eye_z + 0.01),
            ));
            parent.spawn((
                Mesh3d(meshes.add(Sphere::new(0.009))),
                MeshMaterial3d(eye_iris_mat.clone()),
                Transform::from_xyz(-eye_spacing, eye_y, eye_z + 0.01),
            ));

            // 眉毛
            parent.spawn((
                Mesh3d(meshes.add(Cuboid::new(0.035, 0.008, 0.012))),
                MeshMaterial3d(hair_mat.clone()),
                Transform::from_xyz(eye_spacing, eye_y + 0.028, eye_z - 0.005),
            ));
            parent.spawn((
                Mesh3d(meshes.add(Cuboid::new(0.035, 0.008, 0.012))),
                MeshMaterial3d(hair_mat.clone()),
                Transform::from_xyz(-eye_spacing, eye_y + 0.028, eye_z - 0.005),
            ));

            // 鼻子
            parent.spawn((
                Mesh3d(meshes.add(Cuboid::new(0.022, 0.04, 0.028))),
                MeshMaterial3d(skin_mat.clone()),
                Transform::from_xyz(0.0, HEAD_Y - 0.01, eye_z + 0.012),
            ));

            // 嘴巴
            parent.spawn((
                Mesh3d(meshes.add(Cuboid::new(0.045, 0.014, 0.016))),
                MeshMaterial3d(lip_mat.clone()),
                Transform::from_xyz(0.0, HEAD_Y - 0.048, eye_z - 0.01),
            ));

            // 耳朵
            let ear_x = head_radius * 0.92;
            parent.spawn((
                Mesh3d(meshes.add(Sphere::new(0.028))),
                MeshMaterial3d(skin_mat.clone()),
                Transform::from_xyz(ear_x, HEAD_Y, 0.0).with_scale(Vec3::new(0.4, 1.0, 0.7)),
            ));
            parent.spawn((
                Mesh3d(meshes.add(Sphere::new(0.028))),
                MeshMaterial3d(skin_mat.clone()),
                Transform::from_xyz(-ear_x, HEAD_Y, 0.0).with_scale(Vec3::new(0.4, 1.0, 0.7)),
            ));

            // 頭髮
            parent.spawn((
                Mesh3d(meshes.add(Sphere::new(head_radius * 1.12))),
                MeshMaterial3d(hair_mat.clone()),
                Transform::from_xyz(0.0, HEAD_Y + 0.05, -0.02)
                    .with_scale(Vec3::new(1.05, 0.5, 1.15)),
            ));
            parent.spawn((
                Mesh3d(meshes.add(Sphere::new(head_radius * 0.9))),
                MeshMaterial3d(hair_mat.clone()),
                Transform::from_xyz(0.0, HEAD_Y + 0.02, -0.08).with_scale(Vec3::new(0.9, 0.8, 0.6)),
            ));
            parent.spawn((
                Mesh3d(meshes.add(Cuboid::new(0.2, 0.035, 0.05))),
                MeshMaterial3d(hair_mat.clone()),
                Transform::from_xyz(0.0, HEAD_Y + head_radius * 0.85, 0.08),
            ));

            // === 脖子 ===
            parent.spawn((
                Mesh3d(meshes.add(Cylinder::new(0.045, 0.1))),
                MeshMaterial3d(skin_mat.clone()),
                Transform::from_xyz(0.0, NECK_Y, 0.0),
            ));

            // === 軀幹 ===
            parent.spawn((
                Mesh3d(meshes.add(Cuboid::new(0.3, 0.22, 0.15))),
                MeshMaterial3d(shirt_mat.clone()),
                Transform::from_xyz(0.0, CHEST_Y, 0.0),
            ));
            parent.spawn((
                Mesh3d(meshes.add(Cuboid::new(0.24, 0.1, 0.13))),
                MeshMaterial3d(shirt_mat.clone()),
                Transform::from_xyz(0.0, WAIST_Y, 0.0),
            ));
            parent.spawn((
                Mesh3d(meshes.add(Cuboid::new(0.28, 0.1, 0.15))),
                MeshMaterial3d(pants_mat.clone()),
                Transform::from_xyz(0.0, HIP_Y, 0.0),
            ));

            // === 左手臂 ===
            spawn_arm(parent, meshes, &skin_mat, &shirt_mat, CHEST_Y, true);

            // === 右手臂 ===
            spawn_arm(parent, meshes, &skin_mat, &shirt_mat, CHEST_Y, false);

            // === 左腿 ===
            spawn_leg(parent, meshes, &pants_mat, &shoe_mat, HIP_Y, true);

            // === 右腿 ===
            spawn_leg(parent, meshes, &pants_mat, &shoe_mat, HIP_Y, false);

            // === 外送背包 ===
            let backpack_color = Color::srgb(0.1, 0.7, 0.4);
            let backpack_mat = materials.add(StandardMaterial {
                base_color: backpack_color,
                perceptual_roughness: 0.6,
                ..default()
            });
            parent.spawn((
                Mesh3d(meshes.add(Cuboid::new(0.28, 0.32, 0.18))),
                MeshMaterial3d(backpack_mat.clone()),
                Transform::from_xyz(0.0, CHEST_Y - 0.02, -0.22),
            ));
            parent.spawn((
                Mesh3d(meshes.add(Cuboid::new(0.26, 0.05, 0.16))),
                MeshMaterial3d(backpack_mat),
                Transform::from_xyz(0.0, CHEST_Y + 0.15, -0.22),
            ));
        })
        .id();

    player_entity
}

/// 生成手臂（簡化版，完整版保留在原始 setup.rs 中）
fn spawn_arm(
    parent: &mut ChildSpawnerCommands,
    meshes: &mut ResMut<Assets<Mesh>>,
    skin_mat: &Handle<StandardMaterial>,
    shirt_mat: &Handle<StandardMaterial>,
    chest_y: f32,
    is_left: bool,
) {
    let side = if is_left { 1.0 } else { -1.0 };
    let shoulder_pos = Vec3::new(side * 0.18, chest_y + 0.06, 0.0);
    let arm_offset = Vec3::new(side * 0.03, -0.08, 0.0);
    let arm_pos = shoulder_pos + arm_offset;
    let arm_rot = Quat::from_rotation_z(-side * 0.15);

    // 肩關節
    parent.spawn((
        Mesh3d(meshes.add(Sphere::new(0.045))),
        MeshMaterial3d(shirt_mat.clone()),
        Transform::from_translation(shoulder_pos),
    ));

    // 上臂
    parent
        .spawn((
            Mesh3d(meshes.add(Capsule3d::new(0.035, 0.10))),
            MeshMaterial3d(shirt_mat.clone()),
            Transform::from_translation(arm_pos).with_rotation(arm_rot),
            GlobalTransform::default(),
            Visibility::default(),
            InheritedVisibility::default(),
            ViewVisibility::default(),
            if is_left {
                PlayerArm::left(arm_pos, arm_rot)
            } else {
                PlayerArm::right(arm_pos, arm_rot)
            },
            Name::new(if is_left { "LeftArm" } else { "RightArm" }),
        ))
        .with_children(|arm| {
            // 肘關節
            arm.spawn((
                Mesh3d(meshes.add(Sphere::new(0.03))),
                MeshMaterial3d(skin_mat.clone()),
                Transform::from_xyz(0.0, -0.12, 0.0),
                GlobalTransform::default(),
            ));
            // 前臂
            arm.spawn((
                Mesh3d(meshes.add(Capsule3d::new(0.028, 0.08))),
                MeshMaterial3d(skin_mat.clone()),
                Transform::from_xyz(0.0, -0.22, 0.0),
                GlobalTransform::default(),
            ));
            // 手腕
            arm.spawn((
                Mesh3d(meshes.add(Sphere::new(0.022))),
                MeshMaterial3d(skin_mat.clone()),
                Transform::from_xyz(0.0, -0.32, 0.0),
                GlobalTransform::default(),
            ));
            // 手掌
            arm.spawn((
                Mesh3d(meshes.add(Cuboid::new(0.045, 0.055, 0.022))),
                MeshMaterial3d(skin_mat.clone()),
                Transform::from_xyz(0.0, -0.36, 0.0),
                GlobalTransform::default(),
                InheritedVisibility::default(),
                ViewVisibility::default(),
                PlayerHand { is_right: !is_left },
                Name::new(if is_left { "LeftHand" } else { "RightHand" }),
            ));
            // 手指
            arm.spawn((
                Mesh3d(meshes.add(Cuboid::new(0.04, 0.035, 0.018))),
                MeshMaterial3d(skin_mat.clone()),
                Transform::from_xyz(0.0, -0.40, 0.0),
                GlobalTransform::default(),
            ));
        });
}

/// 生成腿部
fn spawn_leg(
    parent: &mut ChildSpawnerCommands,
    meshes: &mut ResMut<Assets<Mesh>>,
    pants_mat: &Handle<StandardMaterial>,
    shoe_mat: &Handle<StandardMaterial>,
    hip_y: f32,
    is_left: bool,
) {
    let hip_x = if is_left { 0.08 } else { -0.08 };

    // 髖關節
    parent.spawn((
        Mesh3d(meshes.add(Sphere::new(0.050))),
        MeshMaterial3d(pants_mat.clone()),
        Transform::from_xyz(hip_x, hip_y - 0.04, 0.0),
    ));
    // 大腿
    parent.spawn((
        Mesh3d(meshes.add(Capsule3d::new(0.050, 0.12))),
        MeshMaterial3d(pants_mat.clone()),
        Transform::from_xyz(hip_x, hip_y - 0.16, 0.0),
    ));
    // 膝關節
    parent.spawn((
        Mesh3d(meshes.add(Sphere::new(0.042))),
        MeshMaterial3d(pants_mat.clone()),
        Transform::from_xyz(hip_x, hip_y - 0.30, 0.0),
    ));
    // 小腿
    parent.spawn((
        Mesh3d(meshes.add(Capsule3d::new(0.038, 0.11))),
        MeshMaterial3d(pants_mat.clone()),
        Transform::from_xyz(hip_x, hip_y - 0.42, 0.0),
    ));
    // 腳踝
    parent.spawn((
        Mesh3d(meshes.add(Sphere::new(0.030))),
        MeshMaterial3d(shoe_mat.clone()),
        Transform::from_xyz(hip_x, hip_y - 0.54, 0.0),
    ));
    // 腳掌
    parent.spawn((
        Mesh3d(meshes.add(Cuboid::new(0.06, 0.04, 0.12))),
        MeshMaterial3d(shoe_mat.clone()),
        Transform::from_xyz(hip_x, hip_y - 0.57, 0.025),
    ));
    // 鞋頭
    parent.spawn((
        Mesh3d(meshes.add(Sphere::new(0.032))),
        MeshMaterial3d(shoe_mat.clone()),
        Transform::from_xyz(hip_x, hip_y - 0.57, 0.075).with_scale(Vec3::new(1.0, 0.7, 1.2)),
    ));
}

// ============================================================================
// AI 掩體點生成系統
// ============================================================================
/// 掩體點 Y 座標常數
const COVER_POINT_Y: f32 = 0.5;

/// 掩體類型枚舉
#[derive(Clone, Copy)]
enum CoverKind {
    Low,
    High,
    Full,
}

/// 批量生成掩體點
fn spawn_cover_batch(
    commands: &mut Commands,
    positions: &[(f32, f32, Vec3)],
    kind: CoverKind,
    label: &'static str,
) -> u32 {
    let mut count = 0;
    for (i, &(x, z, direction)) in positions.iter().enumerate() {
        let pos = Vec3::new(x, COVER_POINT_Y, z);
        let cover = match kind {
            CoverKind::Low => CoverPoint::low(direction),
            CoverKind::High => CoverPoint::high(direction),
            CoverKind::Full => CoverPoint::full(direction),
        };
        commands.spawn((
            Transform::from_translation(pos),
            GlobalTransform::default(),
            cover,
            Name::new(format!("{label}_{i}")),
        ));
        count += 1;
    }
    count
}

/// 掩體點離牆角、路邊物件的距離
const COVER_OFFSET: f32 = 1.0;
/// 掩體點離別的建築的牆線不到這個距離，就算貼著它
const COVER_TOUCH: f32 = 0.05;
/// 路口轉角的掩體點離兩側立面線的距離
const CORNER_COVER_INSET: f32 = 1.0;
/// 有轉角掩體點的路口：徒步區的兩個主要路口
const CORNER_COVER_JUNCTIONS: [(&str, &str); 2] = [("漢中街", "峨嵋街"), ("漢中街", "武昌街")];

/// 地標正面牆角旁的掩體點 (x, z, 掩護方向)：站在牆角外側，朝街上。
/// 那個位置落在別的建築範圍裡（含貼著它的牆線，容差 `COVER_TOUCH`）時，牆角被接住了、沒有地方可躲，不設
pub(crate) fn building_corner_covers(layout: &MapLayout) -> Vec<(f32, f32, Vec3)> {
    layout
        .buildings
        .iter()
        .flat_map(|building| {
            let outward = building.facing.outward();
            let along = Vec2::new(-outward.y, outward.x);
            // 正面沿牆方向的半長
            let half = (building.rect().half_size() * along).length();
            let front = building.front_point(0.0);
            [-1.0, 1.0].map(|k: f32| front + along * (k * (half + COVER_OFFSET)))
        })
        .zip(
            layout
                .buildings
                .iter()
                .flat_map(|building| [building.facing.outward(); 2]),
        )
        .filter(|(p, _)| {
            !layout
                .solid_buildings()
                .any(|b| b.rect().inflate(COVER_TOUCH).contains(*p))
        })
        .map(|(p, outward)| (p.x, p.y, Vec3::new(outward.x, 0.0, outward.y)))
        .collect()
}

/// 路邊物件（販賣機、垃圾桶）旁的掩體點：站在物件靠路中間的那一側
pub(crate) fn curb_covers(points: &[CurbPoint]) -> Vec<(f32, f32, Vec3)> {
    points
        .iter()
        .map(|point| {
            let p = point.pos + point.inward * COVER_OFFSET;
            (p.x, p.y, Vec3::new(point.inward.x, 0.0, point.inward.y))
        })
        .collect()
}

/// 路口四個轉角的掩體點：在路口裡、離兩側立面線各 `CORNER_COVER_INSET`，朝路口中心
pub(crate) fn junction_corner_covers(layout: &MapLayout) -> Vec<(f32, f32, Vec3)> {
    let mut covers = Vec::new();
    for (ns, ew) in CORNER_COVER_JUNCTIONS {
        let junction = layout
            .junction(ns, ew)
            .unwrap_or_else(|reason| panic!("掩體點的路口 {ns}×{ew}：{reason}"));
        let half =
            Vec2::new(junction.ns_width, junction.ew_width) / 2.0 - Vec2::splat(CORNER_COVER_INSET);
        for (sx, sz) in [(1.0, -1.0), (-1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
            covers.push((
                junction.center.x + sx * half.x,
                junction.center.z + sz * half.y,
                Vec3::new(-sx, 0.0, -sz).normalize(),
            ));
        }
    }
    covers
}

/// 在世界中策略位置生成 `CoverPoint` 實體：位置都從地圖資料推算
pub fn spawn_cover_points(commands: &mut Commands, layout: &MapLayout) {
    let mut cover_count = 0;

    // === 建築牆角掩體點 (High Cover) ===
    cover_count += spawn_cover_batch(
        commands,
        &building_corner_covers(layout),
        CoverKind::High,
        "Cover_Building",
    );

    // === 販賣機旁掩體點 (Low Cover) ===
    cover_count += spawn_cover_batch(
        commands,
        &curb_covers(&vending_machine_points(layout)),
        CoverKind::Low,
        "Cover_Vending",
    );

    // === 垃圾桶旁掩體點 (Low Cover) ===
    cover_count += spawn_cover_batch(
        commands,
        &curb_covers(&trash_can_points(layout)),
        CoverKind::Low,
        "Cover_Trash",
    );

    // === 停放車輛旁掩體點 (Low Cover)：出生點旁的機車與汽車 ===
    let vehicle_covers: Vec<(f32, f32, Vec3)> =
        [parked_scooter_position(layout), parked_car_position(layout)]
            .into_iter()
            .flat_map(|vehicle| {
                [0.0, 3.0].map(|dz| (vehicle.x + COVER_OFFSET, vehicle.z + dz, Vec3::NEG_X))
            })
            .collect();
    cover_count += spawn_cover_batch(commands, &vehicle_covers, CoverKind::Low, "Cover_Vehicle");

    // === 街道轉角掩體點 (Full Cover) ===
    cover_count += spawn_cover_batch(
        commands,
        &junction_corner_covers(layout),
        CoverKind::Full,
        "Cover_Corner",
    );

    info!("🛡️ 已生成 {} 個 AI 掩體點", cover_count);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::ximending_layout;

    fn close(a: (f32, f32, Vec3), b: (f32, f32, Vec3)) -> bool {
        (a.0 - b.0).abs() < 1e-3 && (a.1 - b.1).abs() < 1e-3 && a.2.distance(b.2) < 1e-3
    }

    #[test]
    fn a_corner_with_a_wall_right_beside_it_gets_no_cover() {
        // 萬年大樓北端的掩體點在東牆的延長線上、牆角往北 1 m。在它西邊蓋一棟建築：
        // 東牆離掩體點只有 2 cm 時算貼著，牆角被接住、不設；離 10 cm 就還有地方躲
        let (x, z, _) = *building_corner_covers(&ximending_layout())
            .iter()
            .find(|cover| close(**cover, (-76.8, 6.2, Vec3::X)))
            .expect("萬年大樓北端有掩體點");
        for (gap, kept) in [(0.02, false), (0.1, true)] {
            let mut layout = ximending_layout();
            let size = Vec3::new(6.0, 14.0, 4.0);
            layout.street_buildings.push(crate::world::PlacedBuilding {
                name: "隔壁".to_string(),
                pos: Vec3::new(x - gap - size.x / 2.0, size.y / 2.0, z - 1.0),
                size,
                facing: crate::world::Side::North,
                front_road: None,
            });
            let covers = building_corner_covers(&layout);
            assert_eq!(
                covers.iter().any(|cover| close(*cover, (x, z, Vec3::X))),
                kept,
                "隔壁的牆離 {gap} m"
            );
        }
    }

    #[test]
    fn building_covers_flank_the_front_wall_where_the_corner_is_exposed() {
        // 地標正面那面牆的兩端再往外 1 m、朝街上；牆角旁邊被別的建築接住的那一端沒有
        let layout = ximending_layout();
        let covers = building_corner_covers(&layout);
        // 8 棟地標 16 個牆角裡，被接住的有 4 個：in87 影城兩端、派出所兩端
        //（紅樓西端外面原本是西寧南路的街屋，現在是紅樓四周的廣場，牆角露在外面）
        assert_eq!(covers.len(), 12, "{covers:?}");
        // 萬年大樓朝東：東牆 X −76.8，牆從 Z 7.2 到 27.9。北端外面是峨嵋街，牆角露在外面
        assert!(
            covers
                .iter()
                .any(|cover| close(*cover, (-76.8, 6.2, Vec3::X))),
            "{covers:?}"
        );
        for (x, z, _) in &covers {
            // 掩體點不能落在任何建築的範圍裡：是的話那個牆角被接住了
            let neighbour = layout
                .solid_buildings()
                .find(|b| b.rect().contains(Vec2::new(*x, *z)))
                .map(|b| b.name.as_str());
            assert_eq!(neighbour, None, "({x}, {z}) 的牆角被擋住了");
        }
        // 西門紅樓朝北（北牆 Z 92.9，牆從 X −50 到 9.6）：西端外面是紅樓四周的廣場、東端本來就露在外面，兩端都有
        assert!(
            covers
                .iter()
                .any(|cover| close(*cover, (-51.0, 92.9, Vec3::NEG_Z))),
            "{covers:?}"
        );
        assert!(
            covers
                .iter()
                .any(|cover| close(*cover, (10.6, 92.9, Vec3::NEG_Z))),
            "{covers:?}"
        );
    }

    #[test]
    fn curb_covers_stand_on_the_street_side_of_the_object() {
        let point = CurbPoint {
            pos: Vec2::new(10.0, -4.0),
            inward: Vec2::new(0.0, 1.0),
        };
        assert_eq!(curb_covers(&[point]), [(10.0, -3.0, Vec3::Z)]);
    }

    #[test]
    fn junction_covers_sit_in_the_four_corners_facing_the_middle() {
        // 漢中街（寬 11.5）× 峨嵋街（寬 13）：路口中心在原點，轉角離兩側立面線各 1 m
        let covers = junction_corner_covers(&ximending_layout());
        assert_eq!(covers.len(), 8);
        let toward = |x: f32, z: f32| Vec3::new(x, 0.0, z).normalize();
        let expected = [
            (4.75, -5.5, toward(-1.0, 1.0)),
            (-4.75, -5.5, toward(1.0, 1.0)),
            (4.75, 5.5, toward(-1.0, -1.0)),
            (-4.75, 5.5, toward(1.0, -1.0)),
        ];
        for (cover, want) in covers[..4].iter().zip(expected) {
            assert!(close(*cover, want), "{cover:?} ≠ {want:?}");
        }
        // 第二個路口在武昌街（Z −82.2）
        assert!(covers[4..].iter().all(|c| (c.1 + 82.2).abs() < 6.0));
    }
}
