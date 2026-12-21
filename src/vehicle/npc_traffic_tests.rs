//! NPC 車在整張西門町裡跑：建築、號誌、開場的車由遊戲的啟動系統生成，NPC 的 AI（含 Rapier 的避障射線）照正式的方式跑

use super::*;

/// 整張西門町、不開視窗：建築、號誌、開場的 NPC 車都由遊戲的啟動系統生成，
/// 每幀（1/60 秒）跑號誌、NPC 車的 AI（含 Rapier 的避障射線）和運動
fn traffic_app() -> App {
    traffic_app_at(60.0)
}

/// 同 `traffic_app`，每幀的時間是 1/fps 秒
fn traffic_app_at(fps: f32) -> App {
    use bevy::time::TimeUpdateStrategy;
    use bevy_rapier3d::prelude::{NoUserData, RapierPhysicsPlugin};
    use std::time::Duration;

    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        AssetPlugin::default(),
        bevy::scene::ScenePlugin,
        TransformPlugin,
        RapierPhysicsPlugin::<NoUserData>::default(),
    ));
    crate::world::install_map(&mut app);
    app.init_asset::<Mesh>()
        .init_asset::<StandardMaterial>()
        .init_asset::<Image>()
        .init_resource::<crate::world::FacadeTextures>()
        .init_resource::<WeatherState>()
        .init_resource::<VehicleConfig>()
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f32(
            1.0 / fps,
        )))
        .add_systems(
            Startup,
            (
                crate::world::setup_world,
                crate::vehicle::setup_traffic_lights,
                crate::vehicle::spawn_world_traffic_lights
                    .after(crate::vehicle::setup_traffic_lights),
                crate::vehicle::spawn_initial_traffic.after(crate::world::setup_world),
            ),
        )
        .add_systems(
            Update,
            (
                crate::vehicle::traffic_light_cycle_system,
                npc_vehicle_ai,
                npc_vehicle_motion_system,
            )
                .chain(),
        );
    app.update();
    app
}

/// 開場的每一台 NPC 車（順序同 `INITIAL_TRAFFIC`）
fn traffic_cars(app: &mut App, layout: &MapLayout) -> Vec<(&'static str, Entity)> {
    let world = app.world_mut();
    let spawned: Vec<(Entity, Vec<Vec3>)> = world
        .query::<(Entity, &NpcVehicle)>()
        .iter(world)
        .map(|(car, npc)| (car, npc.waypoints.to_vec()))
        .collect();
    assert_eq!(spawned.len(), crate::vehicle::INITIAL_TRAFFIC.len());
    crate::vehicle::INITIAL_TRAFFIC
        .iter()
        .map(|(name, ..)| {
            let points = &layout.route(name).points;
            let (car, _) = spawned
                .iter()
                .find(|(_, waypoints)| waypoints == points)
                .unwrap_or_else(|| panic!("{name} 沒有車"));
            (*name, *car)
        })
        .collect()
}

#[test]
fn npc_traffic_keeps_moving_and_stays_on_the_road_with_signals_and_other_cars() {
    // 幀率不同，車停下的位置就不同，所以跑兩種。停在轉角邊上再起步、轉彎時被煞住這類最壞情況，
    // 三分鐘內不一定遇得到，由 npc_car_pulling_away_near_a_corner_keeps_its_body_on_the_road 守
    for fps in [60.0, 120.0] {
        keeps_moving_and_stays_on_the_road(fps);
    }
}

/// 照 fps 跑三分鐘的車流，檢查每台車都有在走、沒有卡住、車身沒進街廓、沒開上分隔島
fn keeps_moving_and_stays_on_the_road(fps: f32) {
    let mut app = traffic_app_at(fps);
    let layout = crate::world::ximending_layout();
    let roads: Vec<Rect> = layout.segments.iter().map(segment_rect).collect();
    let islands = islands(&layout);
    let cars = traffic_cars(&mut app, &layout);
    let world = app.world();
    let halves: Vec<Vec3> = cars
        .iter()
        .map(|(_, car)| {
            let collider = world.get::<Collider>(*car).unwrap();
            collider
                .as_cuboid()
                .expect("車身碰撞體是長方體")
                .half_extents()
        })
        .collect();
    let position = |app: &App, car: Entity| app.world().get::<Transform>(car).unwrap().translation;
    let mut last: Vec<Vec3> = cars.iter().map(|(_, car)| position(&app, *car)).collect();
    let mut travelled = vec![0.0_f32; cars.len()];
    let mut outside = vec![(0.0_f32, Vec2::ZERO, 0_usize); cars.len()];
    let mut on_island = vec![false; cars.len()];
    let mut still = vec![0_usize; cars.len()];
    let mut longest_still = vec![0_usize; cars.len()];
    let mut frames_at_a_red_light = 0;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let per_second = fps as usize;
    // 三分鐘
    for frame in 0..per_second * 180 {
        app.update();
        for (i, (_, car)) in cars.iter().enumerate() {
            let transform = *app.world().get::<Transform>(*car).unwrap();
            let pos = transform.translation;
            let step = pos.distance(last[i]);
            travelled[i] += step;
            last[i] = pos;
            // 每秒不到 0.5 m 算停著
            still[i] = if step * fps < 0.5 { still[i] + 1 } else { 0 };
            longest_still[i] = longest_still[i].max(still[i]);
            let (distance, corner) = body_outside_roads(&roads, &transform, halves[i]);
            if distance > outside[i].0 {
                outside[i] = (distance, corner, frame);
            }
            on_island[i] |= islands
                .iter()
                .any(|rect| rect.contains(Vec2::new(pos.x, pos.z)));
            if app.world().get::<NpcVehicle>(*car).unwrap().state == NpcState::WaitingAtLight {
                frames_at_a_red_light += 1;
            }
        }
    }
    for (i, (name, _)) in cars.iter().enumerate() {
        assert!(
            travelled[i] > 450.0,
            "{fps} fps：{name} 的車三分鐘只走了 {} m",
            travelled[i]
        );
        // 一次紅燈是 10 秒；停超過 40 秒就是卡住了
        assert!(
            longest_still[i] < per_second * 40,
            "{fps} fps：{name} 的車連續停了 {} 秒",
            longest_still[i] / per_second
        );
        // 車身四個角都在路的範圍內（立面線之間，人行道也算），沒有開進街廓；也沒有開上分隔島
        let (distance, corner, frame) = outside[i];
        assert!(
            distance == 0.0,
            "{fps} fps：{name} 的車身開進街廓 {distance} m（車角 ({:.1}, {:.1})，第 {} 秒）",
            corner.x,
            corner.y,
            frame / per_second
        );
        assert!(!on_island[i], "{fps} fps：{name} 的車開上了分隔島");
    }
    assert!(frames_at_a_red_light > 0, "{fps} fps：沒有車等過紅燈");
}

/// 車身（長方體碰撞體，half 是半長寬高）的四個角離路的範圍最遠幾公尺，和那個角的位置；
/// roads 是所有路段的矩形（立面線到立面線），四個角都在某一塊裡面時是 0
pub(super) fn body_outside_roads(roads: &[Rect], transform: &Transform, half: Vec3) -> (f32, Vec2) {
    let right = transform.right().as_vec3() * half.x;
    let back = transform.back().as_vec3() * half.z;
    [right + back, right - back, back - right, -right - back]
        .into_iter()
        .map(|offset| {
            let p = transform.translation + offset;
            let p = Vec2::new(p.x, p.z);
            let distance = roads
                .iter()
                .map(|rect| p.distance(p.clamp(rect.min, rect.max)))
                .fold(f32::INFINITY, f32::min);
            (distance, p)
        })
        .fold((0.0, Vec2::ZERO), |worst, corner| {
            if corner.0 > worst.0 {
                corner
            } else {
                worst
            }
        })
}

/// 中華路那台從成都路口往北開（它的車道離號誌太遠，不會被紅燈攔下）；在它前面 100 m 橫一個 30 m 寬、
/// 繞不過去的方塊，另外掛上 extra。跑半分鐘，回傳車身中心離方塊（朝南那一面）最近幾公尺
fn closest_approach_to_a_block_across_the_road(top: f32, extra: impl Bundle) -> f32 {
    let mut app = traffic_app();
    let layout = crate::world::ximending_layout();
    let route = &layout.route("中華路").points;
    let car = traffic_cars(&mut app, &layout)
        .into_iter()
        .find(|(name, _)| *name == "中華路")
        .unwrap()
        .1;
    let block = route[0] + Vec3::NEG_Z * 100.0;
    app.world_mut().spawn((
        Transform::from_translation(block + Vec3::Y * (top / 2.0)),
        RigidBody::Fixed,
        Collider::cuboid(15.0, top / 2.0, 0.5),
        extra,
    ));
    let mut closest = f32::INFINITY;
    for _ in 0..60 * 30 {
        app.update();
        let pos = app.world().get::<Transform>(car).unwrap().translation;
        closest = closest.min(pos.z - (block.z + 0.5));
    }
    closest
}

#[test]
fn npc_car_stops_short_of_vehicles_across_its_road() {
    let closest = closest_approach_to_a_block_across_the_road(
        2.0,
        CollisionGroups::new(COLLISION_GROUP_VEHICLE, Group::ALL),
    );
    assert!(closest < 15.0, "車沒開到擋路的車前：最近 {closest} m");
    // 車頭在車身中心前面 2 m
    assert!(closest > 2.0, "車頭撞進擋路的車：車身中心最近 {closest} m");
}

#[test]
fn npc_car_stops_short_of_a_police_car_across_its_road() {
    // 警車有自己的碰撞設定：NPC 車的避障射線也要看得到它
    let closest =
        closest_approach_to_a_block_across_the_road(2.0, crate::core::POLICE_CAR_COLLISION_GROUPS);
    assert!(closest < 15.0, "車沒開到警車前：最近 {closest} m");
    assert!(closest > 2.0, "車頭撞進警車：車身中心最近 {closest} m");
}

#[test]
fn npc_car_does_not_brake_for_walls_and_buildings() {
    // 轉彎時避障射線會掃到路邊的牆，而 NPC 車的煞車狀態不會自己解除：靜態的東西和建築都不在射線的範圍裡。
    // 同樣橫在路上的方塊，換成靜態群組、或換成建築（建築沒設群組，預設屬於所有群組），車照樣開過去
    let closest = closest_approach_to_a_block_across_the_road(
        2.0,
        CollisionGroups::new(COLLISION_GROUP_STATIC, Group::ALL),
    );
    assert!(closest < 0.0, "車在靜態的東西前停住了：最近 {closest} m");
    let closest = closest_approach_to_a_block_across_the_road(
        2.0,
        crate::world::Building {
            name: String::new(),
            building_type: crate::world::BuildingType::Shop,
        },
    );
    assert!(closest < 0.0, "車在建築前停住了：最近 {closest} m");
}

#[test]
fn a_parked_car_handed_to_physics_stays_at_the_same_height() {
    use bevy_rapier3d::prelude::{LockedAxes, RigidBody, Velocity};
    // 玩家上車時車子改成動態剛體。碰撞體的底本來就貼著地面，所以高度不變：不會彈起、也不會下沉
    let mut app = traffic_app();
    app.update();
    let world = app.world_mut();
    let parked: Vec<(Entity, VehicleType, f32)> = world
        .query_filtered::<(Entity, &Vehicle, &Transform), Without<NpcVehicle>>()
        .iter(world)
        .map(|(entity, vehicle, transform)| (entity, vehicle.vehicle_type, transform.translation.y))
        .collect();
    assert!(parked.len() >= 2, "路邊只有 {} 台車", parked.len());
    for (car, ..) in &parked {
        world.entity_mut(*car).insert((
            VehiclePhysicsMode::Dynamic,
            RigidBody::Dynamic,
            Velocity::zero(),
            LockedAxes::ROTATION_LOCKED_X | LockedAxes::ROTATION_LOCKED_Z,
        ));
    }
    for _ in 0..120 {
        app.update();
    }
    for (car, kind, before) in parked {
        let after = app.world().get::<Transform>(car).unwrap().translation.y;
        assert!(
            (after - before).abs() < 0.03,
            "{kind:?} 停著時 {before}，交給物理兩秒後 {after}"
        );
    }
}

#[test]
fn updating_the_visuals_keeps_them_at_their_rest_height() {
    use bevy::ecs::system::RunSystemOnce;
    // 外觀每幀重設位置時要回到停放的高度，不是車身中心
    let mut world = World::new();
    let car = world.spawn(VehiclePreset::car().into_components()).id();
    let visual = world
        .spawn((
            VehicleVisualRoot { rest_y: -0.1 },
            Transform::from_xyz(0.3, 0.7, 0.2),
            ChildOf(car),
        ))
        .id();
    world
        .run_system_once(crate::vehicle::systems::update_vehicle_visuals)
        .unwrap();
    assert_eq!(
        world.get::<Transform>(visual).unwrap().translation,
        Vec3::new(0.0, -0.1, 0.0)
    );
}

#[test]
fn npc_car_stops_short_of_a_person_standing_in_its_road() {
    // 站著的人，碰撞體頂端離地面 1.3 m 左右：避障射線的高度要以地面為基準、低於這個高度，
    // 不能跟著車身中心的高度走
    let closest = closest_approach_to_a_block_across_the_road(
        1.4,
        CollisionGroups::new(crate::core::COLLISION_GROUP_CHARACTER, Group::ALL),
    );
    assert!(closest < 15.0, "車沒開到人前面：最近 {closest} m");
    assert!(closest > 2.0, "車頭撞到人：車身中心最近 {closest} m");
}
