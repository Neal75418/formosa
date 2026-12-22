//! 敵人生成與站立高度的測試

use bevy::ecs::system::RunSystemOnce;

use super::*;

#[test]
fn no_enemies_spawn_until_the_limit_is_raised() {
    // 生成系統跑 100 秒：預設一個都不生；把上限調高，就生到上限為止
    let spawned = |timer: EnemySpawnTimer| {
        let mut world = World::new();
        world.init_resource::<Assets<Mesh>>();
        world.init_resource::<Assets<StandardMaterial>>();
        world.init_resource::<Time>();
        world.init_resource::<AiConfig>();
        world.insert_resource(timer);
        world.spawn((Player::default(), Transform::default()));
        world
            .run_system_once(setup_enemy_visuals)
            .expect("建立外觀");
        for _ in 0..100 {
            world
                .resource_mut::<Time>()
                .advance_by(std::time::Duration::from_secs(1));
            world
                .run_system_once(enemy_spawn_system)
                .expect("跑生成系統");
        }
        world.query::<&Enemy>().iter(&world).count()
    };
    assert_eq!(spawned(EnemySpawnTimer::default()), 0);
    let raised = EnemySpawnTimer {
        max_enemies: 3,
        ..default()
    };
    assert_eq!(spawned(raised), 3);
}

#[test]
fn enemies_spawn_with_their_collider_resting_on_the_ground() {
    // 每種敵人生成時碰撞體的底和鞋底都貼著地面：碰撞體插在地面裡的話角色控制器不會把它推出來，
    // 模型比碰撞體短的話腳會懸空
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, TransformPlugin))
        .init_resource::<Assets<Mesh>>()
        .init_resource::<Assets<StandardMaterial>>()
        .add_systems(Startup, setup_enemy_visuals);
    app.update();
    let kinds = [
        EnemyType::Gangster,
        EnemyType::Thug,
        EnemyType::Military,
        EnemyType::Boss,
    ];
    for enemy_type in kinds {
        app.world_mut()
            .run_system_once(move |mut commands: Commands, visuals: Res<EnemyVisuals>| {
                let mut rng = rand::rng();
                spawn_enemy(
                    &AiConfig::default(),
                    &mut commands,
                    &visuals,
                    Vec3::new(0.0, spawn_height(enemy_type), 0.0),
                    enemy_type,
                    &mut rng,
                );
            })
            .unwrap();
    }
    app.update();
    let world = app.world_mut();
    let roots: Vec<(Entity, f32)> = world
        .query::<(Entity, &Transform, &Collider)>()
        .iter(world)
        .map(|(entity, transform, collider)| {
            (
                entity,
                transform.translation.y + collider.raw.compute_local_aabb().mins.y,
            )
        })
        .collect();
    assert_eq!(roots.len(), kinds.len());
    let ground = crate::world::ROAD_Y;
    let meshes = world.resource::<Assets<Mesh>>();
    for (root, bottom) in roots {
        assert!((bottom - ground).abs() < 0.03, "碰撞體底在 {bottom}");
        // 模型看得到的最低點（鞋底）也要在地面上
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
        assert!((lowest - ground).abs() < 0.03, "腳底在 {lowest}");
    }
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

/// 平地上放幾面牆（中心, 半長），一個敵人從 start 往牆後 40 m 的點跑 run_frames 幀，再站著 stop_frames 幀；
/// 回傳 (身上看得到的最低點, 停下來之後的最高點)。stop_frames 是 0 時兩個都是跑的時候的最低點。
/// repro_arena：地面用重現內角下沉用的厚方塊，否則用遊戲那一塊薄板
fn enemy_running_at_walls(
    enemy_type: EnemyType,
    walls: &[(Vec3, Vec3)],
    start: Vec3,
    run_frames: u32,
    stop_frames: u32,
    repro_arena: bool,
) -> (f32, f32) {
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
    .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f32(
        1.0 / 60.0,
    )))
    .add_systems(Startup, setup_enemy_visuals)
    .add_systems(PreUpdate, crate::world::settle_grounded_characters)
    .add_systems(Update, crate::ai::ai_movement_system);
    if repro_arena {
        // 200×1×200 的厚方塊：內角幾何是在它上面找到的，「貼地吸附」打開時會穩定沉下去
        // （換成遊戲那一塊薄板就重現不出來）。這是重現下沉用的場地
        app.world_mut().spawn((
            Transform::from_xyz(0.0, crate::world::ROAD_Y - 0.5, 0.0),
            RigidBody::Fixed,
            Collider::cuboid(200.0, 0.5, 200.0),
        ));
    } else {
        // 和遊戲一樣的那一塊地面（薄板，中心與大小取自地圖資料）
        let ground_layout = crate::world::ximending_layout();
        let ground_half = ground_layout.ground_collider_half_extents;
        app.world_mut().spawn((
            Transform::from_translation(ground_layout.ground_center),
            RigidBody::Fixed,
            Collider::cuboid(ground_half.x, ground_half.y, ground_half.z),
        ));
    }
    for (center, half) in walls {
        app.world_mut().spawn((
            Transform::from_translation(*center),
            Collider::cuboid(half.x, half.y, half.z),
        ));
    }
    app.update();
    app.world_mut()
        .run_system_once(move |mut commands: Commands, visuals: Res<EnemyVisuals>| {
            let mut rng = rand::rng();
            spawn_enemy(
                &AiConfig::default(),
                &mut commands,
                &visuals,
                start.with_y(spawn_height(enemy_type)),
                enemy_type,
                &mut rng,
            );
        })
        .unwrap();
    app.update();
    let enemy = app
        .world_mut()
        .query_filtered::<Entity, With<crate::combat::Enemy>>()
        .single(app.world())
        .unwrap();
    let dir = Vec3::new(0.083_121_985, 0.0, 0.001_097_181).normalize();
    let target = start + dir * 40.0;
    // 跑的時候：最低點；停下來之後（給 0.5 秒落地）：最低與最高點
    let mut lowest_running = f32::INFINITY;
    let (mut lowest_stopped, mut highest_stopped) = (f32::INFINITY, f32::NEG_INFINITY);
    for frame in 0..run_frames + stop_frames {
        let running = frame < run_frames;
        app.world_mut().get_mut::<AiBehavior>(enemy).unwrap().state = if running {
            crate::ai::AiState::Chase
        } else {
            crate::ai::AiState::Idle
        };
        {
            let mut movement = app.world_mut().get_mut::<AiMovement>(enemy).unwrap();
            movement.move_target = running.then_some(target);
            movement.is_running = running;
        }
        app.update();
        let lowest = lowest_visible_point(app.world(), enemy);
        if running {
            lowest_running = lowest_running.min(lowest);
        } else if frame >= run_frames + 30 {
            lowest_stopped = lowest_stopped.min(lowest);
            highest_stopped = highest_stopped.max(lowest);
        }
    }
    if stop_frames == 0 {
        (lowest_running, lowest_running)
    } else {
        (lowest_stopped.min(lowest_running), highest_stopped)
    }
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

#[test]
fn enemies_running_into_a_corner_keep_their_feet_on_the_ground() {
    // 跑進兩棟建築的內角（一面牆比另一面凸出一點）：角色控制器的「貼地吸附」會在某一幀
    // 把敵人往下拉進地面。三種體型各取一組會沉的幾何
    let ground = crate::world::ROAD_Y;
    for (enemy_type, step_out, start) in [
        (EnemyType::Gangster, 0.3, Vec3::new(-1.0, 0.0, -0.3)),
        (EnemyType::Thug, 0.3, Vec3::new(-2.0, 0.0, -0.15)),
        (EnemyType::Boss, 0.5, Vec3::new(-0.6, 0.0, -0.4)),
    ] {
        let (lowest, _) =
            enemy_running_at_walls(enemy_type, &corner_walls(step_out), start, 900, 0, true);
        assert!(
            lowest > ground - 0.03,
            "{enemy_type:?}（凸出 {step_out} m、從 {start} 起跑）：最低點 {lowest}（地面 {ground}）"
        );
    }
}

#[test]
fn an_enemy_that_ran_into_a_wall_stands_back_on_the_ground() {
    // 推著一面牆跑 20 秒、停下來站 5 秒：牆會把敵人往上推一點；著地的判定有 5 cm 的寬容，
    // 只在「沒著地」時才往下掉的話，就一直浮在半空。停下來之後腳底要回到地面上（±3 cm）
    let ground = crate::world::ROAD_Y;
    let wall = [(Vec3::new(7.5, 2.0, 0.0), Vec3::new(7.5, 2.0, 6.0))];
    for enemy_type in [EnemyType::Gangster, EnemyType::Thug, EnemyType::Boss] {
        let (lowest, highest) = enemy_running_at_walls(
            enemy_type,
            &wall,
            Vec3::new(-1.5, 0.0, 0.3),
            1200,
            300,
            false,
        );
        assert!(
            lowest > ground - 0.03 && highest < ground + 0.03,
            "{enemy_type:?}：最低 {lowest}、停下來之後最高 {highest}（地面 {ground}）"
        );
    }
}

const ENEMY_TYPES: [EnemyType; 4] = [
    EnemyType::Gangster,
    EnemyType::Thug,
    EnemyType::Military,
    EnemyType::Boss,
];

/// 沒有物理的世界裡用真正的生成函式生一個敵人，回傳 (App, 敵人)
fn spawned_enemy(enemy_type: EnemyType) -> (App, Entity) {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, TransformPlugin))
        .init_resource::<Assets<Mesh>>()
        .init_resource::<Assets<StandardMaterial>>()
        .add_systems(Startup, setup_enemy_visuals);
    app.update();
    app.world_mut()
        .run_system_once(move |mut commands: Commands, visuals: Res<EnemyVisuals>| {
            spawn_enemy(
                &AiConfig::default(),
                &mut commands,
                &visuals,
                Vec3::new(0.0, spawn_height(enemy_type), 0.0),
                enemy_type,
                &mut rand::rng(),
            );
        })
        .unwrap();
    app.update();
    let world = app.world_mut();
    let enemy = world
        .query_filtered::<Entity, With<Enemy>>()
        .single(world)
        .unwrap();
    (app, enemy)
}

/// 敵人身上用 mesh 這個網格畫的那一塊，在世界座標裡的（最低, 最高）高度
fn part_extent(world: &World, enemy: Entity, mesh: &Handle<Mesh>) -> (f32, f32) {
    let part = world
        .get::<Children>(enemy)
        .unwrap()
        .iter()
        .find(|child| world.get::<Mesh3d>(*child).is_some_and(|m| m.0 == *mesh))
        .expect("敵人身上有這一塊");
    let global = *world.get::<GlobalTransform>(part).unwrap();
    world
        .resource::<Assets<Mesh>>()
        .get(mesh)
        .and_then(|m| m.attribute(Mesh::ATTRIBUTE_POSITION))
        .and_then(bevy::mesh::VertexAttributeValues::as_float3)
        .unwrap()
        .iter()
        .map(|p| global.transform_point(Vec3::from(*p)).y)
        .fold((f32::INFINITY, f32::NEG_INFINITY), |(low, high), y| {
            (low.min(y), high.max(y))
        })
}

/// 子彈打在敵人正中間、高度 y 的地方算不算爆頭（走射擊用的判定）
fn headshot_at(app: &mut App, enemy: Entity, y: f32) -> bool {
    let center = app.world().get::<Transform>(enemy).unwrap().translation;
    app.world_mut()
        .run_system_once(move |heads: crate::combat::HeadTargets| {
            let hit = Vec3::new(center.x, y, center.z);
            crate::combat::hit_is_headshot(enemy, hit, &heads)
        })
        .unwrap()
}

#[test]
fn a_bullet_in_an_enemys_head_is_a_headshot_and_one_just_below_it_is_not() {
    // 射擊用這個判定決定爆頭（2.5 倍傷害、命中標記、爆頭擊殺鏡頭）：打在畫出來的頭上要算，
    // 頭的下緣往下 5 mm 不算
    for enemy_type in ENEMY_TYPES {
        let (mut app, enemy) = spawned_enemy(enemy_type);
        let head_mesh = app.world().resource::<EnemyVisuals>().head.clone();
        let (head_bottom, _) = part_extent(app.world(), enemy, &head_mesh);
        let center_y = app.world().get::<Transform>(enemy).unwrap().translation.y;
        assert!(
            headshot_at(&mut app, enemy, head_bottom + 0.005),
            "{enemy_type:?} 頭的下緣在中心上方 {}，打在頭上不算爆頭",
            head_bottom - center_y
        );
        assert!(
            !headshot_at(&mut app, enemy, head_bottom - 0.005),
            "{enemy_type:?} 打在頭的下緣下面算成爆頭"
        );
    }
}

#[test]
fn locking_on_pulls_the_aim_to_an_enemys_chest_not_its_head() {
    // 右鍵鎖定時，瞄準點被拉向鎖定的敵人：瞄著它的正中間時，拉過去的點要在畫出來的胸口上；
    // 瞄著它頭頂時也只拉到身上，不會變成爆頭
    for enemy_type in ENEMY_TYPES {
        let (mut app, enemy) = spawned_enemy(enemy_type);
        let chest_mesh = app.world().resource::<EnemyVisuals>().chest.clone();
        let (chest_low, chest_high) = part_extent(app.world(), enemy, &chest_mesh);
        let center = app.world().get::<Transform>(enemy).unwrap().translation;
        let top = center.y
            + app
                .world()
                .get::<Collider>(enemy)
                .unwrap()
                .raw
                .compute_local_aabb()
                .maxs
                .y;
        let mut locked_aim = |aim_y: f32| {
            app.world_mut()
                .run_system_once(move |transforms: Query<&Transform>| {
                    let lock_on = crate::combat::LockOnState {
                        locked_target: Some(enemy),
                        ..default()
                    };
                    crate::combat::apply_lock_on_aim_assist(
                        center.with_y(aim_y),
                        &lock_on,
                        &transforms,
                    )
                })
                .unwrap()
        };
        let at_center = locked_aim(center.y);
        assert!(
            (chest_low..=chest_high).contains(&at_center.y),
            "{enemy_type:?} 瞄著正中間，鎖定後瞄在中心上方 {}，胸口在 {}～{}",
            at_center.y - center.y,
            chest_low - center.y,
            chest_high - center.y
        );
        let at_top = locked_aim(top);
        assert!(
            !headshot_at(&mut app, enemy, at_top.y),
            "{enemy_type:?} 瞄著頭頂，鎖定後瞄在中心上方 {}，算成爆頭",
            at_top.y - center.y
        );
    }
}
