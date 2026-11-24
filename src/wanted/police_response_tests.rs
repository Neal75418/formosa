//! 警察對玩家投降、通緝清掉的反應：停火、走過去逮捕、收隊

use bevy::ecs::system::RunSystemOnce;
use bevy::prelude::*;
use bevy_rapier3d::prelude::KinematicCharacterController;

use super::config::OFFICER_WALK_SPEED;
use super::test_support::*;
use super::*;

/// 警察看得到玩家時跑一次警察 AI，回傳 (狀態, 這一幀的水平移動)
fn officer_step(app: &mut App, officer: Entity) -> (PoliceState, Vec3) {
    officer_step_seeing(app, officer, true)
}

/// 指定警察看不看得到玩家，跑一次警察 AI，回傳 (狀態, 這一幀的水平移動)
fn officer_step_seeing(app: &mut App, officer: Entity, can_see: bool) -> (PoliceState, Vec3) {
    settle(app);
    app.world_mut()
        .get_mut::<PoliceOfficer>(officer)
        .expect("警察還在")
        .can_see_player = can_see;
    app.world_mut()
        .run_system_once(police_ai_system)
        .expect("跑得起來");
    let state = app
        .world()
        .get::<PoliceOfficer>(officer)
        .expect("警察還在")
        .state;
    let step = app
        .world()
        .get::<KinematicCharacterController>(officer)
        .expect("有角色控制器")
        .translation
        .unwrap_or(Vec3::ZERO)
        .with_y(0.0);
    (state, step)
}

#[test]
fn police_fire_at_a_wanted_player() {
    // 對照：有通緝、沒投降時會開槍（證明下面的「不開槍」不是場景打不出槍）
    let mut app = police_app(2);
    spawn_player_on_foot(&mut app, Vec3::ZERO);
    let officer = spawn_officer(&mut app, Vec3::new(0.0, 0.0, -10.0), PoliceState::Engaging);
    assert!(officer_fires(&mut app, officer));
}

#[test]
fn police_hold_fire_at_a_surrendered_player() {
    let mut app = police_app(2);
    let player = spawn_player_on_foot(&mut app, Vec3::ZERO);
    surrender(&mut app, player);
    let officer = spawn_officer(&mut app, Vec3::new(0.0, 0.0, -10.0), PoliceState::Engaging);
    assert!(!officer_fires(&mut app, officer));
}

#[test]
fn police_walk_up_to_a_surrendered_player() {
    // 交戰或追捕中、在開槍距離內：改成朝玩家走過去（走路速度，一幀 0.05 秒），不進入交戰
    for state in [PoliceState::Engaging, PoliceState::Pursuing] {
        let mut app = police_app(2);
        let player = spawn_player_on_foot(&mut app, Vec3::ZERO);
        surrender(&mut app, player);
        let officer = spawn_officer(&mut app, Vec3::new(0.0, 0.0, -10.0), state);
        let (state_after, step) = officer_step(&mut app, officer);
        assert_eq!(state_after, PoliceState::Pursuing, "原本 {state:?}");
        assert!(
            step.normalize_or_zero().dot(Vec3::Z) > 0.99,
            "原本 {state:?}：這一幀移動 {step}"
        );
        assert!(
            (step.length() - OFFICER_WALK_SPEED * 0.05).abs() < 1e-4,
            "原本 {state:?}：這一幀移動 {step}"
        );
    }
}

#[test]
fn police_keep_walking_until_well_inside_the_arrest_distance() {
    // 1.7 m 已在逮捕距離（2 m）內，但還沒到停下的 1.5 m：繼續走近，不停在逮捕距離邊緣
    let mut app = police_app(2);
    let player = spawn_player_on_foot(&mut app, Vec3::ZERO);
    surrender(&mut app, player);
    let officer = spawn_officer(&mut app, Vec3::new(0.0, 0.0, -1.7), PoliceState::Pursuing);
    let (_, step) = officer_step(&mut app, officer);
    assert!(
        step.normalize_or_zero().dot(Vec3::Z) > 0.99,
        "這一幀移動 {step}"
    );
}

#[test]
fn police_stop_next_to_a_surrendered_player() {
    // 走到逮捕距離內就停下，等逮捕系統接手
    let mut app = police_app(2);
    let player = spawn_player_on_foot(&mut app, Vec3::ZERO);
    surrender(&mut app, player);
    let officer = spawn_officer(&mut app, Vec3::new(0.0, 0.0, -1.0), PoliceState::Pursuing);
    let (state_after, step) = officer_step(&mut app, officer);
    assert_eq!(state_after, PoliceState::Pursuing);
    assert_eq!(step, Vec3::ZERO);
}

#[test]
fn police_search_once_they_lose_sight_of_the_player() {
    // 交戰中看不到玩家（例如躲到牆後）：改成搜索，不留在原地
    let mut app = police_app(2);
    spawn_player_on_foot(&mut app, Vec3::ZERO);
    let officer = spawn_officer(&mut app, Vec3::new(0.0, 0.0, -10.0), PoliceState::Engaging);
    // 上一次搜索留下的計時要歸零（通緝清掉時，搜索計時到了才收隊）
    app.world_mut()
        .get_mut::<PoliceOfficer>(officer)
        .expect("警察還在")
        .search_timer = 25.0;
    let (state_after, _) = officer_step_seeing(&mut app, officer, false);
    assert_eq!(state_after, PoliceState::Searching);
    assert_eq!(
        app.world()
            .get::<PoliceOfficer>(officer)
            .expect("警察還在")
            .search_timer,
        0.0
    );
}

#[test]
fn police_keep_engaging_while_they_see_the_player() {
    // 對照：看得到就留在交戰
    let mut app = police_app(2);
    spawn_player_on_foot(&mut app, Vec3::ZERO);
    let officer = spawn_officer(&mut app, Vec3::new(0.0, 0.0, -10.0), PoliceState::Engaging);
    let (state_after, _) = officer_step(&mut app, officer);
    assert_eq!(state_after, PoliceState::Engaging);
}

#[test]
fn police_hold_fire_once_the_wanted_level_clears() {
    let mut app = police_app(0);
    spawn_player_on_foot(&mut app, Vec3::ZERO);
    let officer = spawn_officer(&mut app, Vec3::new(0.0, 0.0, -10.0), PoliceState::Engaging);
    assert!(!officer_fires(&mut app, officer));
}

#[test]
fn police_stand_down_once_the_wanted_level_clears() {
    // 警戒、追捕、交戰中的警察收隊回巡邏
    for state in [
        PoliceState::Alerted,
        PoliceState::Pursuing,
        PoliceState::Engaging,
    ] {
        let mut app = police_app(0);
        spawn_player_on_foot(&mut app, Vec3::ZERO);
        let officer = spawn_officer(&mut app, Vec3::new(0.0, 0.0, -10.0), state);
        let (state_after, _) = officer_step(&mut app, officer);
        assert_eq!(state_after, PoliceState::Patrolling, "原本 {state:?}");
    }
}

#[test]
fn police_walk_up_and_arrest_a_surrendered_player_without_firing() {
    // 交戰中的警察在 6 m 外，玩家投降：一路走過去開始逮捕；逮捕完成後到逮捕被處理之前
    // （BUSTED 畫面播完才處理，這裡不跑處理系統）也維持投降、警察停火。全程不開槍、逮捕事件只送一次
    // （視線由視線系統負責，這裡每幀直接給「看得到」，只測 AI、開槍、逮捕）
    let mut app = police_app(2);
    let player = spawn_player_on_foot(&mut app, Vec3::ZERO);
    surrender(&mut app, player);
    let officer = spawn_officer(&mut app, Vec3::new(0.0, 0.0, -6.0), PoliceState::Engaging);
    settle(&mut app);
    let mut arrest_events = 0;
    let mut fired = false;
    // 10 秒：走過去約 1.5 秒、逮捕 3 秒，之後還有比 BUSTED 畫面（4.5 秒）長的時間
    for _ in 0..200 {
        app.world_mut()
            .get_mut::<PoliceOfficer>(officer)
            .expect("警察還在")
            .can_see_player = true;
        let world = app.world_mut();
        world.run_system_once(police_ai_system).expect("跑得起來");
        world
            .run_system_once(police_combat_system)
            .expect("跑得起來");
        world
            .run_system_once(police_arrest_system)
            .expect("跑得起來");
        fired |= world
            .get::<PoliceOfficer>(officer)
            .expect("警察還在")
            .attack_cooldown
            > 0.0;
        arrest_events += world
            .resource_mut::<Messages<ArrestEvent>>()
            .drain()
            .count();
        app.update();
    }
    assert_eq!(arrest_events, 1, "逮捕事件數");
    assert!(!fired, "警察開過槍");
    assert!(
        app.world()
            .get::<PlayerSurrenderState>(player)
            .expect("玩家還在")
            .has_surrendered,
        "逮捕還沒處理就放下手"
    );
}

/// 站著不動的警察挨一下 40 的傷害（擊退）要真的被推開：擊退照遊戲用 character_knockback_plugin 註冊，
/// 警察 AI 刻意排在擊退系統之後（沒通緝、沒巡邏路線時，警察 AI 每幀把角色控制器的位移覆寫成零）。
/// 擊退在 PostUpdate 時這條排序不起作用；擊退被改回 Update 時，它保證警察 AI 排在後面、蓋掉擊退
#[test]
fn a_standing_officer_is_knocked_back() {
    let mut app = police_app(0);
    app.add_plugins((
        bevy::state::app::StatesPlugin,
        crate::combat::character_knockback_plugin,
    ))
    .insert_state(crate::core::AppState::InGame)
    .add_systems(
        Update,
        (
            crate::combat::hit_reaction_update_system,
            police_ai_system.after(crate::combat::hit_reaction_knockback_system),
        ),
    );
    spawn_player_on_foot(&mut app, Vec3::new(0.0, 0.0, -20.0));
    let officer = spawn_officer(&mut app, Vec3::ZERO, PoliceState::Patrolling);
    app.world_mut()
        .entity_mut(officer)
        .insert(crate::combat::HitReaction::default());
    settle(&mut app);
    let start = app
        .world()
        .get::<Transform>(officer)
        .expect("警察還在")
        .translation;
    app.world_mut()
        .get_mut::<crate::combat::HitReaction>(officer)
        .expect("有受傷反應")
        .trigger(40.0, Vec3::X, false);
    for _ in 0..20 {
        app.update();
    }
    let pushed = app
        .world()
        .get::<Transform>(officer)
        .expect("警察還在")
        .translation
        .x
        - start.x;
    assert!(pushed > 1.0, "只被推開 {pushed} m");
}

/// 和遊戲一樣每幀 1/60 秒的物理世界：平地（頂面在路面高度）、站在原點的玩家、
/// 用真正的生成函式生出的四個警察。回傳 (App, 玩家, 警察們)
fn officers_on_flat_ground() -> (App, Entity, Vec<Entity>) {
    use bevy::time::TimeUpdateStrategy;
    use bevy_rapier3d::prelude::{Collider, NoUserData, RapierPhysicsPlugin, RigidBody};
    use std::time::Duration;

    use super::systems::{setup_police_visuals, spawn_police_officer};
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
    .init_resource::<PoliceConfig>()
    .insert_resource(WantedLevel {
        stars: 2,
        ..default()
    })
    .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f32(
        1.0 / 60.0,
    )))
    .add_systems(PreUpdate, crate::world::settle_grounded_characters)
    .add_systems(Startup, setup_police_visuals);
    // 地面：和遊戲一樣的那一塊（薄板，中心與大小取自地圖資料）
    let ground_layout = crate::world::ximending_layout();
    let ground_half = ground_layout.ground_collider_half_extents;
    app.world_mut().spawn((
        Transform::from_translation(ground_layout.ground_center),
        RigidBody::Fixed,
        Collider::cuboid(ground_half.x, ground_half.y, ground_half.z),
    ));
    let player = app
        .world_mut()
        .spawn((
            crate::player::Player::default(),
            Transform::from_xyz(0.0, crate::world::PLAYER_RESPAWN_Y, 0.0),
        ))
        .id();
    app.update();
    app.world_mut()
        .run_system_once(|mut commands: Commands, visuals: Res<PoliceVisuals>| {
            for spot in [
                Vec3::new(20.0, 0.0, 0.0),
                Vec3::new(-15.0, 0.0, 10.0),
                Vec3::new(5.0, 0.0, -25.0),
                Vec3::new(-25.0, 0.0, -20.0),
            ] {
                spawn_police_officer(&mut commands, spot, &visuals, 2);
            }
        })
        .expect("跑得起來");
    app.update();
    let officers: Vec<Entity> = app
        .world_mut()
        .query_filtered::<Entity, With<PoliceOfficer>>()
        .iter(app.world())
        .collect();
    assert_eq!(officers.len(), 4);
    (app, player, officers)
}

/// root 底下各部位 mesh 頂點裡，世界座標最低的高度
fn lowest_visible_point(world: &World, root: Entity) -> f32 {
    let meshes = world.resource::<Assets<Mesh>>();
    let mut lowest = f32::INFINITY;
    for child in world.get::<Children>(root).expect("有外觀").iter() {
        let (Some(mesh), Some(global)) = (
            world.get::<Mesh3d>(child),
            world.get::<GlobalTransform>(child),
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

#[test]
fn officers_keep_their_feet_on_the_ground_standing_and_chasing() {
    // 每幀跑一次警察 AI：生成的警察先站著兩秒，再追著來回跑的玩家一分鐘。
    // 每個警察看得到的最低點（腿底）一直貼著路面（±3 cm），不陷下去也不浮著
    let (mut app, player, officers) = officers_on_flat_ground();
    let ground = crate::world::ROAD_Y;
    let starts: Vec<Vec3> = officers
        .iter()
        .map(|o| app.world().get::<Transform>(*o).unwrap().translation)
        .collect();
    let (mut lowest, mut highest) = (f32::INFINITY, f32::NEG_INFINITY);
    for frame in 0..(60 * 62) {
        // 前兩秒站著；之後追著玩家（玩家沿 X 軸來回跑）
        if frame >= 120 {
            #[allow(clippy::cast_precision_loss)]
            let t = (frame - 120) as f32 / 60.0;
            app.world_mut()
                .get_mut::<Transform>(player)
                .unwrap()
                .translation
                .x = 20.0 * (t * 0.2).sin();
            for officer in &officers {
                let mut police = app.world_mut().get_mut::<PoliceOfficer>(*officer).unwrap();
                if frame == 120 {
                    police.state = PoliceState::Pursuing;
                }
                police.can_see_player = true;
            }
        }
        app.world_mut()
            .run_system_once(police_ai_system)
            .expect("跑得起來");
        app.update();
        for officer in &officers {
            let feet = lowest_visible_point(app.world(), *officer);
            lowest = lowest.min(feet);
            highest = highest.max(feet);
        }
    }
    let moved = officers
        .iter()
        .zip(&starts)
        .map(|(o, start)| {
            let pos = app.world().get::<Transform>(*o).unwrap().translation;
            pos.with_y(0.0).distance(start.with_y(0.0))
        })
        .fold(0.0_f32, f32::max);
    assert!(moved > 5.0, "警察最多只移動了 {moved} m");
    assert!(
        lowest > ground - 0.03 && highest < ground + 0.03,
        "腿底最低 {lowest}、最高 {highest}（地面 {ground}）"
    );
}

#[test]
fn an_officer_above_the_ground_falls_onto_it() {
    // 站著不動的警察，腳下是空的時會往下掉，一秒內落到路面上
    let (mut app, _, officers) = officers_on_flat_ground();
    for officer in &officers {
        app.world_mut()
            .get_mut::<Transform>(*officer)
            .unwrap()
            .translation
            .y += 0.5;
    }
    for _ in 0..60 {
        app.world_mut()
            .run_system_once(police_ai_system)
            .expect("跑得起來");
        app.update();
    }
    let ground = crate::world::ROAD_Y;
    for officer in &officers {
        let feet = lowest_visible_point(app.world(), *officer);
        assert!((feet - ground).abs() < 0.03, "腿底在 {feet}");
    }
}

/// 平地上兩面牆形成內角（牆 B 的正面比牆 A 凸出 step_out）；警察從 start 往牆後 40 m 的玩家追 15 秒，
/// 回傳腿底（看得到的最低點）最低的高度
fn officer_chasing_into_a_corner(step_out: f32, start: Vec3) -> f32 {
    use bevy::time::TimeUpdateStrategy;
    use bevy_rapier3d::prelude::{Collider, NoUserData, RapierPhysicsPlugin, RigidBody};
    use std::time::Duration;

    use super::systems::{setup_police_visuals, spawn_police_officer};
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
    .init_resource::<PoliceConfig>()
    .insert_resource(WantedLevel {
        stars: 2,
        ..default()
    })
    .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f32(
        1.0 / 60.0,
    )))
    .add_systems(PreUpdate, crate::world::settle_grounded_characters)
    .add_systems(Startup, setup_police_visuals);
    // 地面：和遊戲一樣的那一塊（薄板，中心與大小取自地圖資料）
    let ground_layout = crate::world::ximending_layout();
    let ground_half = ground_layout.ground_collider_half_extents;
    app.world_mut().spawn((
        Transform::from_translation(ground_layout.ground_center),
        RigidBody::Fixed,
        Collider::cuboid(ground_half.x, ground_half.y, ground_half.z),
    ));
    app.world_mut().spawn((
        Transform::from_xyz(7.5, 2.0, -3.0),
        Collider::cuboid(7.5, 2.0, 3.0),
    ));
    let half_b = f32::midpoint(12.0, step_out);
    app.world_mut().spawn((
        Transform::from_xyz(12.0 - half_b, 2.0, 5.15),
        Collider::cuboid(half_b, 2.0, 5.15),
    ));
    let dir = Vec3::new(0.083_121_985, 0.0, 0.001_097_181).normalize();
    let target = start + dir * 40.0;
    app.world_mut().spawn((
        crate::player::Player::default(),
        Transform::from_xyz(target.x, crate::world::PLAYER_RESPAWN_Y, target.z),
    ));
    app.update();
    app.world_mut()
        .run_system_once(move |mut commands: Commands, visuals: Res<PoliceVisuals>| {
            spawn_police_officer(&mut commands, start.with_y(0.0), &visuals, 2);
        })
        .expect("跑得起來");
    app.update();
    let officer = app
        .world_mut()
        .query_filtered::<Entity, With<PoliceOfficer>>()
        .single(app.world())
        .expect("有警察");
    let mut lowest = f32::INFINITY;
    for _ in 0..900 {
        {
            let mut police = app.world_mut().get_mut::<PoliceOfficer>(officer).unwrap();
            police.state = PoliceState::Pursuing;
            police.can_see_player = true;
        }
        app.world_mut()
            .run_system_once(police_ai_system)
            .expect("跑得起來");
        app.update();
        lowest = lowest.min(lowest_visible_point(app.world(), officer));
    }
    lowest
}

#[test]
fn an_officer_chasing_into_a_corner_keeps_its_feet_on_the_ground() {
    // 追人時撞進兩棟建築的內角（一面牆比另一面凸出一點）：角色控制器的「貼地吸附」
    // 會在某一幀把警察往下拉進地面
    let ground = crate::world::ROAD_Y;
    for (step_out, start) in [
        (0.1, Vec3::new(-0.6, 0.0, -0.4)),
        (0.4, Vec3::new(-0.3, 0.0, -0.3)),
    ] {
        let lowest = officer_chasing_into_a_corner(step_out, start);
        assert!(
            lowest > ground - 0.03,
            "凸出 {step_out} m、從 {start} 起跑：腿底最低 {lowest}（地面 {ground}）"
        );
    }
}

#[test]
fn a_bullet_in_an_officers_head_is_a_headshot_and_one_just_below_it_is_not() {
    // 射擊用這個判定決定爆頭（2.5 倍傷害、擊退）：打在畫出來的頭上要算，頭的下緣往下 5 mm 不算

    use super::systems::{setup_police_visuals, spawn_police_officer};
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, TransformPlugin))
        .init_resource::<Assets<Mesh>>()
        .init_resource::<Assets<StandardMaterial>>()
        .add_systems(Startup, setup_police_visuals);
    app.update();
    app.world_mut()
        .run_system_once(|mut commands: Commands, visuals: Res<PoliceVisuals>| {
            spawn_police_officer(&mut commands, Vec3::ZERO, &visuals, 2);
        })
        .unwrap();
    app.update();
    let world = app.world_mut();
    let head_mesh = world.resource::<PoliceVisuals>().head_mesh.clone();
    let (officer, center) = world
        .query_filtered::<(Entity, &Transform), With<PoliceOfficer>>()
        .single(world)
        .map(|(entity, transform)| (entity, transform.translation))
        .unwrap();
    let head = world
        .get::<Children>(officer)
        .unwrap()
        .iter()
        .find(|child| {
            world
                .get::<Mesh3d>(*child)
                .is_some_and(|m| m.0 == head_mesh)
        })
        .expect("警察有頭");
    let global = *world.get::<GlobalTransform>(head).unwrap();
    let head_bottom = world
        .resource::<Assets<Mesh>>()
        .get(&head_mesh)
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
                crate::combat::hit_is_headshot(officer, hit, &heads)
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
