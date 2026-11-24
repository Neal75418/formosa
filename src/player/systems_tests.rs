use bevy::ecs::system::RunSystemOnce;

use super::*;

#[test]
fn facing_is_the_forward_walk_direction() {
    // 往前走時角色轉向移動方向；小地圖箭頭、GPS 讀的 Player::facing 要和這裡一致
    for direction in [Vec3::NEG_Z, Vec3::X, Vec3::new(-0.6, 0.0, 0.8)] {
        let mut transform = Transform::default();
        update_character_rotation(&mut transform, direction, 0.0, false, true, 1.0, 100.0);
        let facing = Player::facing(&transform);
        assert!(
            facing.distance(direction) < 1e-4,
            "direction={direction} facing={facing}"
        );
    }
}

/// 真的跑 Rapier：玩家膠囊（和遊戲裡同尺寸）、汽車、可選的一道牆放在給的位置，碰撞體都開著；
/// 按下 F 跑一次上下車系統，回傳那台車、鎖定的車（沒動作是 None）和要走去的位置
fn press_f_at(
    player: Transform,
    vehicle: Transform,
    wall: Option<Vec3>,
    in_vehicle: bool,
) -> (Entity, Option<Entity>, Vec3) {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        AssetPlugin::default(),
        bevy::scene::ScenePlugin,
        TransformPlugin,
        RapierPhysicsPlugin::<NoUserData>::default(),
    ))
    .init_asset::<Mesh>();
    app.world_mut().spawn((
        Player::default(),
        player,
        RigidBody::KinematicPositionBased,
        Collider::capsule_y(0.45, 0.25),
    ));
    let vehicle = app
        .world_mut()
        .spawn((
            Vehicle::default(),
            vehicle,
            RigidBody::KinematicPositionBased,
            Collider::cuboid(1.0, 0.75, 2.0),
        ))
        .id();
    if let Some(wall) = wall {
        app.world_mut().spawn((
            Transform::from_translation(wall),
            RigidBody::Fixed,
            Collider::cuboid(0.1, 2.0, 3.0),
        ));
    }
    for _ in 0..3 {
        app.update();
    }
    app.insert_resource(PlayerConfig::default())
        .insert_resource(GameState {
            player_in_vehicle: in_vehicle,
            current_vehicle: in_vehicle.then_some(vehicle),
        })
        .insert_resource(VehicleTransitionState::default())
        .insert_resource(InteractionState {
            pressed: true,
            consumed: false,
        });
    app.world_mut()
        .run_system_once(enter_exit_vehicle)
        .expect("跑得起來");
    let transition = app.world().resource::<VehicleTransitionState>();
    (
        vehicle,
        transition.target_vehicle,
        transition.target_position,
    )
}

/// 走路時按 F：回傳鎖定的車（上不了是 None）和要走去的車門位置；牆在 X 1.2 m
fn press_f(player: Transform, vehicle: Transform, wall: bool) -> (Option<Entity>, Vec3) {
    let wall = wall.then_some(Vec3::new(1.2, 1.0, 0.0));
    let (vehicle, target, door) = press_f_at(player, vehicle, wall, false);
    assert!(target.is_none() || target == Some(vehicle), "{target:?}");
    (target, door)
}

/// 玩家站在原點，汽車在 X 3 m
fn boarding_target(wall: bool) -> Option<Entity> {
    press_f(
        Transform::from_xyz(0.0, 0.7, 0.0),
        Transform::from_xyz(3.0, 0.5, 0.0),
        wall,
    )
    .0
}

#[test]
fn boarding_ignores_the_player_itself() {
    // 上車前的路徑檢查從玩家膠囊裡面射出：不能先打到自己就判定被擋
    assert!(boarding_target(false).is_some(), "沒有牆要上得了車");
    // 中間有牆時仍然要擋
    assert_eq!(boarding_target(true), None);
}

#[test]
fn boarding_walks_to_the_door_on_the_players_side() {
    // 門在車子的左右兩側，玩家在哪一側就走那一側，不能穿過車身走到另一邊
    let player = Transform::from_xyz(0.0, 0.7, 0.0);
    for vehicle in [
        Transform::from_xyz(3.0, 0.5, 0.0),
        Transform::from_xyz(-3.0, 0.5, 0.0),
        // 車子轉 ±90°：車的左右變成世界的南北
        Transform::from_xyz(0.0, 0.5, -3.0)
            .with_rotation(Quat::from_rotation_y(std::f32::consts::FRAC_PI_2)),
        Transform::from_xyz(0.0, 0.5, -3.0)
            .with_rotation(Quat::from_rotation_y(-std::f32::consts::FRAC_PI_2)),
        // 玩家在車子左前方，不在車的左右軸上
        Transform::from_xyz(2.0, 0.5, 2.5),
    ] {
        let (target, door) = press_f(player, vehicle, false);
        assert!(target.is_some(), "{vehicle:?}");
        let door_side = door - vehicle.translation;
        let player_side = player.translation - vehicle.translation;
        assert!(
            door_side.cross(vehicle.right().as_vec3()).length() < 1e-4,
            "車在 {} 門不在左右軸上 {door}",
            vehicle.translation
        );
        assert!(
            door_side.dot(player_side) > 0.0,
            "車在 {} 門在 {door}",
            vehicle.translation
        );
    }
}

#[test]
fn boarding_at_the_vehicle_center_uses_the_side_the_player_came_from() {
    // 和車子中心重疊、看不出在哪一側：當作是面向車子走過來的，走背後那一側的門
    let vehicle = Transform::from_xyz(3.0, 0.5, 0.0);
    for facing in [Vec3::X, Vec3::NEG_X] {
        let player = vehicle.with_rotation(Player::rotation_facing(facing));
        let (target, door) = press_f(player, vehicle, false);
        assert!(target.is_some(), "facing={facing}");
        let door_side = door - vehicle.translation;
        assert!(door_side.dot(facing) < 0.0, "facing={facing} 門在 {door}");
    }
}

/// 開車時按 F：車在原點、車頭朝 −Z（右邊是 +X），玩家跟著車在車中心；
/// 可在車子右邊 1.8 m 加一道牆，回傳下車點
fn exit_position(wall_on_right: bool) -> Vec3 {
    let car = Transform::from_xyz(0.0, 0.5, 0.0);
    let wall = wall_on_right.then_some(Vec3::new(1.8, 1.0, 0.0));
    let (vehicle, target, exit) = press_f_at(car, car, wall, true);
    assert_eq!(target, Some(vehicle));
    exit
}

#[test]
fn exiting_ignores_the_player_itself() {
    // 下車射線從車中心射出，玩家也在車中心。開車時玩家碰撞體是關的、射線本來就打不到；
    // 這裡刻意開著，確認下車射線自己也排除玩家
    let exit = exit_position(false);
    assert!(
        exit.distance(Vec3::new(2.5, 0.5, 0.0)) < 1e-5,
        "右邊沒擋要從右邊下車，下車點 {exit}"
    );
    let exit = exit_position(true);
    assert!(
        exit.distance(Vec3::new(-2.5, 0.5, 0.0)) < 1e-5,
        "右邊有牆要從左邊下車，下車點 {exit}"
    );
}

/// 有物理的世界（每幀 1/60 秒）：平地（頂面在路面高度）、`walls`（中心, 半長）幾面只有碰撞體的牆，
/// 用真正的生成函式放一個玩家在 start，跑真正的輸入、移動、跳躍與「放回地面」系統；鏡頭朝 +X 略偏 +Z
fn player_world(walls: &[(Vec3, Vec3)], start: Vec3) -> (App, Entity) {
    use bevy::time::TimeUpdateStrategy;
    use bevy_rapier3d::prelude::{Collider, NoUserData, RapierPhysicsPlugin, RigidBody};
    use std::time::Duration;
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        AssetPlugin::default(),
        bevy::scene::ScenePlugin,
        TransformPlugin,
        RapierPhysicsPlugin::<NoUserData>::default(),
    ))
    .init_asset::<Mesh>()
    .init_asset::<StandardMaterial>()
    .init_resource::<ButtonInput<KeyCode>>()
    .init_resource::<ButtonInput<MouseButton>>()
    .init_resource::<crate::core::GameState>()
    .init_resource::<crate::combat::RespawnState>()
    .init_resource::<crate::combat::CombatState>()
    .init_resource::<crate::core::CameraSettings>()
    .init_resource::<PlayerConfig>()
    .init_resource::<CharacterSwitchAnimation>()
    .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f32(
        1.0 / 60.0,
    )))
    .add_systems(PreUpdate, crate::world::settle_grounded_characters)
    .add_systems(Update, (player_input, player_movement, player_jump).chain());
    // 地面：和遊戲一樣的那一塊（薄板，中心與大小取自地圖資料）
    let layout = crate::world::ximending_layout();
    let half = layout.ground_collider_half_extents;
    app.world_mut().spawn((
        Transform::from_translation(layout.ground_center),
        RigidBody::Fixed,
        Collider::cuboid(half.x, half.y, half.z),
    ));
    for (center, half) in walls {
        app.world_mut().spawn((
            Transform::from_translation(*center),
            Collider::cuboid(half.x, half.y, half.z),
        ));
    }
    let player = app
        .world_mut()
        .run_system_once(
            move |mut commands: Commands,
                  mut meshes: ResMut<Assets<Mesh>>,
                  mut materials: ResMut<Assets<StandardMaterial>>| {
                crate::world::spawn_player_character(
                    &mut commands,
                    &mut meshes,
                    &mut materials,
                    start.with_y(crate::world::ROAD_Y),
                    Player::default(),
                )
            },
        )
        .unwrap();
    app.world_mut()
        .resource_mut::<crate::core::CameraSettings>()
        .yaw = -std::f32::consts::FRAC_PI_2 - 0.0132;
    (app, player)
}

/// root 與它底下所有 mesh 的頂點裡，世界座標最低的高度
fn lowest_visible_point(world: &World, root: Entity) -> f32 {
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
    lowest
}

/// 兩面牆形成內角：牆 A x ∈ [0, 15]、z ∈ [−6, 0]；牆 B 的正面比牆 A 凸出 step_out，z ∈ [0, 10.3]
fn corner_walls(step_out: f32) -> Vec<(Vec3, Vec3)> {
    let half_b = f32::midpoint(12.0, step_out);
    vec![
        (Vec3::new(7.5, 2.0, -3.0), Vec3::new(7.5, 2.0, 3.0)),
        (
            Vec3::new(12.0 - half_b, 2.0, 5.15),
            Vec3::new(half_b, 2.0, 5.15),
        ),
    ]
}

/// 玩家從 start 按住前進（sprint 時加 Shift）往內角跑 15 秒，回傳身上看得到的最低點
fn player_running_into_a_corner(step_out: f32, start: Vec3, sprint: bool) -> f32 {
    let (mut app, player) = player_world(&corner_walls(step_out), start);
    let mut lowest = f32::INFINITY;
    for frame in 0..900 {
        if frame == 5 {
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.press(KeyCode::KeyW);
            if sprint {
                keys.press(KeyCode::ShiftLeft);
            }
        }
        app.update();
        lowest = lowest.min(lowest_visible_point(app.world(), player));
    }
    lowest
}

#[test]
fn the_player_running_into_a_corner_keeps_its_feet_on_the_ground() {
    // 按住前進跑進兩棟建築的內角（一面牆比另一面凸出 10 cm）：角色控制器的「貼地吸附」
    // 會在某一幀把玩家往下拉進地面，之後一直埋在路面下
    let ground = crate::world::ROAD_Y;
    let lowest = player_running_into_a_corner(0.1, Vec3::new(-0.6, 0.0, -0.4), false);
    assert!(lowest > ground - 0.03, "最低點 {lowest}（地面 {ground}）");
}

#[test]
fn the_player_pushing_a_wall_then_standing_still_stays_on_the_ground() {
    // 推著一面牆跑 20 秒、放開站 5 秒：牆會把玩家往上推一點；著地的判定有 5 cm 的寬容，
    // 只在「沒著地」時才往下掉的話，就一直浮在半空。放開之後腳底要回到地面上（±3 cm）
    let ground = crate::world::ROAD_Y;
    let (mut app, player) = player_world(
        &[(Vec3::new(7.5, 2.0, 0.0), Vec3::new(7.5, 2.0, 6.0))],
        Vec3::new(-1.5, 0.0, 0.3),
    );
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::KeyW);
    for _ in 0..1200 {
        app.update();
    }
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .release(KeyCode::KeyW);
    let (mut lowest, mut highest) = (f32::INFINITY, f32::NEG_INFINITY);
    for frame in 0..300 {
        app.update();
        // 放開後給 0.5 秒落地
        if frame >= 30 {
            let feet = lowest_visible_point(app.world(), player);
            lowest = lowest.min(feet);
            highest = highest.max(feet);
        }
    }
    assert!(
        lowest > ground - 0.03 && highest < ground + 0.03,
        "放開後腳底最低 {lowest}、最高 {highest}（地面 {ground}）"
    );
}

#[test]
fn the_player_lands_from_a_jump_on_top_of_the_ground() {
    // 邊走邊跳兩次（起跳的時機換幾種）：落地後腳底在地面上（±3 cm），不穿進地面。
    // 下落中離地面很近時，不能把玩家直接放到地面上：下落速度還在，下一幀會從貼著地面的地方穿進去
    let ground = crate::world::ROAD_Y;
    for (first, sprint) in [(30_u32, false), (39, false), (33, true)] {
        let (mut app, player) = player_world(&[], Vec3::ZERO);
        {
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.press(KeyCode::KeyW);
            if sprint {
                keys.press(KeyCode::ShiftLeft);
            }
        }
        let mut lowest = f32::INFINITY;
        for frame in 0..400 {
            {
                // 測試環境沒有輸入外掛，每幀自己清掉「剛按下」
                let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
                keys.clear();
                if frame == first || frame == first + 150 {
                    keys.press(KeyCode::Space);
                } else {
                    keys.release(KeyCode::Space);
                }
            }
            app.update();
            if frame > first + 10 {
                lowest = lowest.min(lowest_visible_point(app.world(), player));
            }
        }
        assert!(
            lowest > ground - 0.03,
            "第 {first} 幀起跳{}：腳底最低 {lowest}（地面 {ground}）",
            if sprint { "（衝刺）" } else { "" }
        );
    }
}
