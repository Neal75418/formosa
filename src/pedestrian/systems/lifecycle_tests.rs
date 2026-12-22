//! 行人生成、走路、路徑的測試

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
        let candidates = spawn_candidates(&paths, player, MIN_SPAWN_DISTANCE_SQ, radius * radius);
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
fn no_pedestrians_spawn_until_the_limit_is_raised() {
    use bevy::ecs::system::RunSystemOnce;
    // 玩家旁邊有路徑點，生成系統跑 80 秒：預設一個都不生；把上限調高，就生到上限為止
    let spawned = |config: PedestrianConfig| {
        let mut world = World::new();
        world.init_resource::<Assets<Mesh>>();
        world.init_resource::<Assets<StandardMaterial>>();
        world.init_resource::<Time>();
        world.insert_resource(config);
        let points = [Vec3::X * 20.0, Vec3::X * 30.0];
        world.insert_resource(PedestrianPaths {
            sidewalk_paths: vec![SidewalkPath::new("旁邊", points.to_vec(), true)],
        });
        world.spawn((Player::default(), Transform::default()));
        world
            .run_system_once(setup_pedestrian_visuals)
            .expect("建立外觀");
        for _ in 0..80 {
            world
                .resource_mut::<Time>()
                .advance_by(std::time::Duration::from_secs(1));
            world
                .run_system_once(pedestrian_spawn_system)
                .expect("跑生成系統");
        }
        world.query::<&Pedestrian>().iter(&world).count()
    };
    assert_eq!(spawned(PedestrianConfig::default()), 0);
    let raised = PedestrianConfig {
        max_count: 3,
        ..default()
    };
    assert_eq!(spawned(raised), 3);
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
    // NPC 車會讓路人
    assert!(crate::vehicle::seen_by_npc_cars(world).contains(&root));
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

/// 有物理的世界（每幀 1/60 秒）：平地（頂面在路面高度），一個行人沿三個路徑點來回走，
/// 跑真的行人移動與被車撞的系統。回傳 (App, 行人, 起點)
fn walking_world() -> (App, Entity, Vec3) {
    use bevy::ecs::system::RunSystemOnce;
    use bevy::time::TimeUpdateStrategy;
    use bevy_rapier3d::prelude::{NoUserData, RapierPhysicsPlugin, RigidBody};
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
    .init_resource::<PedestrianConfig>()
    .insert_resource(crate::world::ximending_layout())
    .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f32(
        1.0 / 60.0,
    )))
    .add_systems(PreUpdate, crate::world::settle_grounded_characters)
    .add_systems(
        Update,
        (
            pedestrian_movement_system,
            super::super::reactions::pedestrian_hit_response_system,
        ),
    );
    // 地面：和遊戲一樣的那一塊（薄板，中心與大小取自地圖資料）
    let ground_layout = crate::world::ximending_layout();
    let ground_half = ground_layout.ground_collider_half_extents;
    app.world_mut().spawn((
        Transform::from_translation(ground_layout.ground_center),
        RigidBody::Fixed,
        Collider::cuboid(ground_half.x, ground_half.y, ground_half.z),
    ));
    let start = Vec3::new(0.0, WAYPOINT_Y, 0.0);
    app.world_mut()
        .run_system_once(
            move |mut commands: Commands,
                  mut meshes: ResMut<Assets<Mesh>>,
                  mut materials: ResMut<Assets<StandardMaterial>>| {
                let visuals = PedestrianVisuals::new(&mut meshes, &mut materials);
                spawn_pedestrian(
                    &mut commands,
                    start,
                    vec![
                        start,
                        start + Vec3::X * 20.0,
                        start + Vec3::new(20.0, 0.0, 20.0),
                    ],
                    0,
                    true,
                    &PedestrianConfig::default(),
                    &visuals,
                );
            },
        )
        .unwrap();
    app.update();
    let ped = app
        .world_mut()
        .query_filtered::<Entity, With<Pedestrian>>()
        .single(app.world())
        .expect("有行人");
    (app, ped, start)
}

/// 平地上兩面牆形成內角（牆 B 的正面比牆 A 凸出 step_out，和遊戲的建築一樣只有碰撞體、底在 y 0），
/// 行人從 start 往內角逃跑 15 秒（幾乎垂直推向牆 A、略偏向內角）；回傳腳底最低的高度
fn pedestrian_fleeing_into_a_corner(step_out: f32, start: Vec3) -> f32 {
    use bevy::ecs::system::RunSystemOnce;
    use bevy::time::TimeUpdateStrategy;
    use bevy_rapier3d::prelude::{NoUserData, RapierPhysicsPlugin, RigidBody};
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
    .init_resource::<PedestrianConfig>()
    .insert_resource(crate::world::ximending_layout())
    .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f32(
        1.0 / 60.0,
    )))
    .add_systems(PreUpdate, crate::world::settle_grounded_characters)
    .add_systems(Update, pedestrian_movement_system);
    // 地面用一塊 200×1×200 的厚方塊，不是遊戲那一塊薄板：這組內角幾何是在厚方塊上找到的，
    // 「貼地吸附」打開時會穩定沉下去（換成薄板就重現不出來）。這是重現下沉用的場地
    app.world_mut().spawn((
        Transform::from_xyz(0.0, crate::world::ROAD_Y - 0.5, 0.0),
        RigidBody::Fixed,
        Collider::cuboid(200.0, 0.5, 200.0),
    ));
    // 牆 A：x ∈ [0, 15]、z ∈ [−6, 0]；牆 B：x ∈ [−step_out, 12]、z ∈ [0, 10.3]
    app.world_mut().spawn((
        Transform::from_xyz(7.5, 2.0, -3.0),
        Collider::cuboid(7.5, 2.0, 3.0),
    ));
    let half_b = f32::midpoint(12.0, step_out);
    app.world_mut().spawn((
        Transform::from_xyz(12.0 - half_b, 2.0, 5.15),
        Collider::cuboid(half_b, 2.0, 5.15),
    ));
    let start = start.with_y(WAYPOINT_Y);
    app.world_mut()
        .run_system_once(
            move |mut commands: Commands,
                  mut meshes: ResMut<Assets<Mesh>>,
                  mut materials: ResMut<Assets<StandardMaterial>>| {
                let visuals = PedestrianVisuals::new(&mut meshes, &mut materials);
                spawn_pedestrian(
                    &mut commands,
                    start,
                    vec![start, start + Vec3::X * 0.1],
                    0,
                    false,
                    &PedestrianConfig::default(),
                    &visuals,
                );
            },
        )
        .unwrap();
    app.update();
    let ped = app
        .world_mut()
        .query_filtered::<Entity, With<Pedestrian>>()
        .single(app.world())
        .unwrap();
    // 威脅在後方 20 m：往 +X 逃，略偏 +Z
    let dir = Vec3::new(0.083_121_985, 0.0, 0.001_097_181).normalize();
    {
        let pos = app.world().get::<Transform>(ped).unwrap().translation;
        let mut state = app.world_mut().get_mut::<PedestrianState>(ped).unwrap();
        state.state = PedState::Fleeing;
        state.fear_level = 1.0;
        state.flee_timer = 100.0;
        state.last_threat_pos = Some(pos - dir * 20.0);
    }
    let mut lowest = f32::INFINITY;
    for _ in 0..900 {
        app.update();
        lowest = lowest.min(feet_of(&app, ped).0);
    }
    lowest
}

#[test]
fn a_pedestrian_pushing_into_a_corner_keeps_its_feet_on_the_ground() {
    // 推著兩棟建築的內角跑（一面牆比另一面凸出 30 cm）：角色控制器的「貼地吸附」
    // 會在某一幀把行人往下拉進地面
    // 凸出 50 cm、從內角前 0.6 m 起跑的那一組，吸附還會讓物理函式庫的 assert 失敗、整個遊戲停掉
    let ground = crate::world::ROAD_Y;
    for (step_out, start) in [
        (0.3, Vec3::new(-2.0, 0.0, -0.15)),
        (0.5, Vec3::new(-0.6, 0.0, -0.15)),
    ] {
        let lowest = pedestrian_fleeing_into_a_corner(step_out, start);
        assert!(
            lowest > ground - 0.03,
            "凸出 {step_out} m、從 {start} 起跑：腳底最低 {lowest}（地面 {ground}）"
        );
    }
}

/// 行人碰撞體的底（腳底）與水平位置
fn feet_of(app: &App, ped: Entity) -> (f32, Vec3) {
    let transform = app.world().get::<Transform>(ped).unwrap();
    let collider = app.world().get::<Collider>(ped).unwrap();
    (
        transform.translation.y + collider.raw.compute_local_aabb().mins.y,
        transform.translation.with_y(0.0),
    )
}

#[test]
fn a_walking_pedestrian_keeps_its_feet_on_the_ground() {
    // 行人在平地上沿路線走 30 秒（含走到路徑點轉彎）：碰撞體的底（也就是腳底）一直貼著地面，
    // 不沉下去也不浮起來。踩在地上還每幀往下推的話，走到轉彎之後會沉下去
    let (mut app, ped, start) = walking_world();
    let ground = crate::world::ROAD_Y;
    let (mut lowest, mut highest) = (f32::INFINITY, f32::NEG_INFINITY);
    let mut walked = 0.0_f32;
    for _ in 0..1800 {
        app.update();
        let (bottom, pos) = feet_of(&app, ped);
        lowest = lowest.min(bottom);
        highest = highest.max(bottom);
        walked = walked.max(pos.distance(start.with_y(0.0)));
    }
    assert!(walked > 3.0, "行人只走了 {walked} m");
    assert!(
        lowest > ground - 0.03 && highest < ground + 0.03,
        "腳底最低 {lowest}、最高 {highest}（地面 {ground}）"
    );
}

#[test]
fn a_pedestrian_hit_by_a_car_lands_on_its_feet_and_runs_off() {
    use crate::pedestrian::HitByVehicle;
    // 走著的行人被車撞飛、落地後逃跑：飛行結束後腳底回到地面上、跑開時一直貼著地面。
    // 飛行中移動系統照樣在推它，結束那一刻沒放回站立的高度的話，膠囊會插進地面幾公分，
    // 之後踩在地上就不再往下推，只能很慢地被推出來。插進去多深看結束那一刻翻轉到什麼角度，
    // 所以撞擊的時間點與方向各換幾種
    let ground = crate::world::ROAD_Y;
    let directions = [
        Vec3::X,
        Vec3::new(1.0, 0.2, 0.0).normalize(),
        Vec3::new(1.0, 0.05, 1.0).normalize(),
    ];
    for phase in 0..4_u8 {
        for direction in directions {
            let (mut app, ped, _) = walking_world();
            for _ in 0..(120 + u32::from(phase) * 7) {
                app.update();
            }
            let now = app.world().resource::<Time>().elapsed_secs() - f32::from(phase) * 0.004;
            let car = app.world().get::<Transform>(ped).unwrap().translation - direction * 2.0;
            app.world_mut().entity_mut(ped).insert(HitByVehicle {
                impact_direction: direction,
                impact_force: 250.0,
                hit_time: now,
            });
            {
                let mut state = app.world_mut().get_mut::<PedestrianState>(ped).unwrap();
                state.state = PedState::Fleeing;
                state.fear_level = 1.0;
                state.flee_timer = 10.0;
                state.last_threat_pos = Some(car);
            }
            let (mut lowest, mut highest) = (f32::INFINITY, f32::NEG_INFINITY);
            let mut landed_frames = 0;
            for _ in 0..900 {
                app.update();
                if app.world().get::<HitByVehicle>(ped).is_some() {
                    continue;
                }
                landed_frames += 1;
                let (bottom, _) = feet_of(&app, ped);
                lowest = lowest.min(bottom);
                highest = highest.max(bottom);
            }
            assert!(landed_frames > 600, "落地後只跑了 {landed_frames} 幀");
            assert!(
                lowest > ground - 0.015 && highest < ground + 0.03,
                "時間點 {phase}、方向 {direction}：落地後腳底最低 {lowest}、最高 {highest}（地面 {ground}）"
            );
        }
    }
}

#[test]
fn a_bullet_in_a_pedestrians_head_is_a_headshot_and_one_just_below_it_is_not() {
    use bevy::ecs::system::RunSystemOnce;
    // 射擊用這個判定決定爆頭（2.5 倍傷害、命中標記）：打在畫出來的頭上要算，頭的下緣往下 5 mm 不算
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
    let (ped, center) = world
        .query_filtered::<(Entity, &Transform), With<Pedestrian>>()
        .single(world)
        .map(|(entity, transform)| (entity, transform.translation))
        .unwrap();
    let head = world
        .get::<Children>(ped)
        .unwrap()
        .iter()
        .find(|child| {
            world
                .get::<BodyPart>(*child)
                .is_some_and(|part| part.part_type == crate::combat::BodyPartType::Head)
        })
        .expect("行人有頭");
    let mesh = world.get::<Mesh3d>(head).unwrap().0.clone();
    let global = *world.get::<GlobalTransform>(head).unwrap();
    let head_bottom = world
        .resource::<Assets<Mesh>>()
        .get(&mesh)
        .and_then(|m| m.attribute(Mesh::ATTRIBUTE_POSITION))
        .and_then(bevy::mesh::VertexAttributeValues::as_float3)
        .unwrap()
        .iter()
        .map(|p| global.transform_point(Vec3::from(*p)).y)
        .fold(f32::INFINITY, f32::min);
    let mut headshot_at = |y: f32| {
        world
            .run_system_once(move |heads: crate::combat::HeadTargets| {
                let hit = Vec3::new(center.x, y, center.z);
                crate::combat::hit_is_headshot(ped, hit, &heads)
            })
            .unwrap()
    };
    assert!(
        headshot_at(head_bottom + 0.005),
        "頭的下緣在中心上方 {}，打在頭上不算爆頭",
        head_bottom - center.y
    );
    assert!(
        !headshot_at(head_bottom - 0.005),
        "打在頭的下緣下面算成爆頭"
    );
}
