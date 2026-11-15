//! NPC 車 AI 的測試：轉向、巡航速度上限、開場的每台車繞自己的路線

use super::*;
use crate::core::COLLISION_GROUP_STATIC;
use crate::vehicle::{NpcVehicle, VehiclePreset};
use crate::world::{segment_rect, MapLayout, NpcRoute, RoadAxis, RoadKind, Street, SIDEWALK_WIDTH};
use std::f32::consts::PI;
use std::sync::Arc;

/// 車停在原點、車頭朝北（−Z），目標在 target：導航一次後的轉向輸入
fn steer_towards(target: Vec3) -> f32 {
    let mut npc = NpcVehicle {
        waypoints: Arc::new(vec![target]),
        ..default()
    };
    let mut input = VehicleInput::default();
    navigate_to_waypoint(
        &mut npc,
        &Transform::IDENTITY,
        &mut input,
        &NpcDrivingConfig::default(),
    );
    input.steer_input
}

#[test]
fn npc_steers_towards_the_side_the_waypoint_is_on() {
    // 轉向輸入和玩家開車同一套：正的往左（A 鍵）、負的往右（D 鍵）
    assert!(
        steer_towards(Vec3::new(30.0, 0.0, -30.0)) < 0.0,
        "目標在右前方要右轉"
    );
    assert!(
        steer_towards(Vec3::new(-30.0, 0.0, -30.0)) > 0.0,
        "目標在左前方要左轉"
    );
    assert_eq!(
        steer_towards(Vec3::new(0.0, 0.0, -30.0)),
        0.0,
        "目標在正前方不轉"
    );
}

/// 車速是極速的 speed_ratio 倍、目標在正前方：巡航一次後的油門
fn cruising_throttle(speed_ratio: f32, config: &NpcDrivingConfig) -> f32 {
    let mut vehicle = Vehicle::default();
    vehicle.current_speed = vehicle.max_speed * speed_ratio;
    let mut npc = NpcVehicle {
        waypoints: Arc::new(vec![Vec3::new(0.0, 0.0, -100.0)]),
        ..default()
    };
    let mut input = VehicleInput::default();
    handle_cruising_state(
        &mut npc,
        &mut Transform::IDENTITY.clone(),
        &mut input,
        &vehicle,
        0.0,
        config,
    );
    input.throttle_input
}

#[test]
fn cruising_npc_lets_off_the_throttle_above_its_cruising_speed() {
    let config = NpcDrivingConfig::default();
    let ratio = config.cruising_speed_ratio;
    assert_eq!(
        cruising_throttle(ratio - 0.05, &config),
        0.7,
        "還沒到巡航速度：油門踩七成"
    );
    assert_eq!(
        cruising_throttle(ratio + 0.05, &config),
        0.0,
        "超過巡航速度要鬆油門"
    );
    // 門檻跟著設定走
    let slow = NpcDrivingConfig {
        cruising_speed_ratio: 0.3,
        ..default()
    };
    assert!(cruising_throttle(0.25, &slow) > 0.0);
    assert_eq!(cruising_throttle(0.35, &slow), 0.0);
}

/// 測試用的駕駛：正式的 `npc_vehicle_ai` 要有 Rapier 才跑，這裡只照車目前的狀態行動。
/// 狀態由測試自己設：不看障礙物，也不會因為紅燈進入等紅燈（已經在等的車照樣看號誌決定何時走）
fn act(
    time: Res<Time>,
    config: Res<VehicleConfig>,
    lights: Query<(&Transform, &TrafficLight), Without<NpcVehicle>>,
    mut query: Query<(&mut NpcVehicle, &mut Transform, &Vehicle, &mut VehicleInput)>,
) {
    for (mut npc, mut transform, vehicle, mut input) in &mut query {
        act_on_state(
            &mut npc,
            &mut transform,
            vehicle,
            &mut input,
            &lights,
            time.delta_secs(),
            &config,
        );
    }
}

/// 一台上路的 NPC 車：每呼叫一次 `step` 跑一幀（1/60 秒）。
/// 只有「照狀態行動」和運動兩個系統、單執行緒跑，一圈幾千幀才跑得快
struct TestDrive {
    world: World,
    schedule: Schedule,
    car: Entity,
}

impl TestDrive {
    /// 車從 start 出發、依序開往 waypoints（先去第 first 個）
    fn new(start: Transform, preset: VehiclePreset, waypoints: Vec<Vec3>, first: usize) -> Self {
        use bevy::ecs::schedule::ExecutorKind;

        let mut world = World::new();
        world.insert_resource(crate::world::ximending_layout().bounds);
        world.init_resource::<Time>();
        world.init_resource::<WeatherState>();
        world.init_resource::<VehicleConfig>();
        let mut schedule = Schedule::default();
        schedule
            .set_executor_kind(ExecutorKind::SingleThreaded)
            .add_systems((act, npc_vehicle_motion_system).chain());
        let car = world
            .spawn((
                start,
                preset.into_components(),
                NpcVehicle {
                    waypoints: Arc::new(waypoints),
                    current_wp_index: first,
                    ..default()
                },
            ))
            .id();
        Self {
            world,
            schedule,
            car,
        }
    }

    /// 跑一幀：回傳 (位置, 正要去第幾個點)
    fn step(&mut self) -> (Vec3, usize) {
        self.world
            .resource_mut::<Time>()
            .advance_by(std::time::Duration::from_secs_f32(1.0 / 60.0));
        self.schedule.run(&mut self.world);
        (
            self.world.get::<Transform>(self.car).unwrap().translation,
            self.world
                .get::<NpcVehicle>(self.car)
                .unwrap()
                .current_wp_index,
        )
    }
}

#[test]
fn npc_car_turns_towards_a_waypoint_on_either_side_and_reaches_it() {
    // 車頭朝北，目標在前方 40 m、右邊或左邊 40 m：要轉過去（8 秒內到 5 m 以內），不是背對它開走
    for side in [1.0, -1.0] {
        let target = Vec3::new(40.0 * side, 0.5, -40.0);
        let start = Transform::from_xyz(0.0, 0.5, 0.0);
        let mut drive = TestDrive::new(start, VehiclePreset::car(), vec![target], 0);
        let closest = (0..480)
            .map(|_| drive.step().0.distance(target))
            .fold(f32::INFINITY, f32::min);
        assert!(closest < 5.0, "目標 {target}：最近只到 {closest} m");
    }
}

/// 車以每秒 10 m 往北開，接著 10 秒都處在 state 這個狀態（前方 15 m 有一盞對著它的紅燈）：
/// 回傳 (往北最遠開到幾公尺, 最後停在往北幾公尺, 最後的車速)
fn hold_state_for_ten_seconds(state: NpcState) -> (f32, f32, f32) {
    let far_north = Vec3::new(0.0, 0.5, -500.0);
    let mut drive = TestDrive::new(
        Transform::from_xyz(0.0, 0.5, 0.0),
        VehiclePreset::car(),
        vec![far_north],
        0,
    );
    drive.world.spawn((
        Transform::from_xyz(0.0, 0.5, -15.0).with_rotation(Quat::from_rotation_y(PI)),
        TrafficLight {
            state: TrafficLightState::Red,
            timer: Timer::from_seconds(1000.0, TimerMode::Once),
            ..default()
        },
    ));
    drive
        .world
        .get_mut::<Vehicle>(drive.car)
        .unwrap()
        .current_speed = 10.0;
    drive.world.get_mut::<NpcVehicle>(drive.car).unwrap().state = state;
    let mut furthest = 0.0_f32;
    let mut north = 0.0;
    for _ in 0..600 {
        north = -drive.step().0.z;
        furthest = furthest.max(north);
        assert_eq!(
            drive.world.get::<NpcVehicle>(drive.car).unwrap().state,
            state,
            "狀態中途變了"
        );
    }
    let speed = drive.world.get::<Vehicle>(drive.car).unwrap().current_speed;
    (furthest, north, speed)
}

#[test]
fn npc_car_told_to_stop_brakes_to_a_halt_and_stays_there() {
    for state in [
        NpcState::Braking,
        NpcState::Stopped,
        NpcState::WaitingAtLight,
    ] {
        let (furthest, north, speed) = hold_state_for_ten_seconds(state);
        // 踩煞車約 2.6 m 停住；不踩、只靠滑行要 6 m
        assert!(furthest < 4.0, "{state:?}：滑了 {furthest} m 才停");
        assert!(
            furthest - north < 0.05,
            "{state:?}：停下後又倒退了 {} m",
            furthest - north
        );
        assert_eq!(speed, 0.0, "{state:?}：最後還在動");
    }
}

#[test]
fn stopping_npc_releases_the_brake_once_it_would_mean_reverse() {
    // 回傳 (油門, 煞車)
    let inputs_at = |speed: f32| {
        let vehicle = Vehicle {
            current_speed: speed,
            ..default()
        };
        let mut input = VehicleInput {
            throttle_input: 0.7,
            ..default()
        };
        brake_to_a_stop(&vehicle, &mut input);
        (input.throttle_input, input.brake_input)
    };
    assert_eq!(inputs_at(10.0), (0.0, 1.0));
    assert_eq!(inputs_at(BRAKE_TO_REVERSE_SPEED + 0.01), (0.0, 1.0));
    // 車輛物理從這個速度起把煞車當成倒車
    assert_eq!(inputs_at(BRAKE_TO_REVERSE_SPEED), (0.0, 0.0));
    assert_eq!(inputs_at(0.0), (0.0, 0.0));
    // 正在倒退的車也是放開，讓它自己滑停
    assert_eq!(inputs_at(-2.0), (0.0, 0.0));
}

#[test]
fn reversing_npc_car_backs_up() {
    let (_, north, speed) = hold_state_for_ten_seconds(NpcState::Reversing);
    assert!(north < -1.0 && speed < 0.0, "往北 {north} m、車速 {speed}");
}

/// 車在原點、車頭朝 heading（x 是東、y 是南）；正前方 10 m 立著兩支號誌，一支正對往北的車（管南北向）、
/// 一支正對往東的車（管東西向），燈號分別是 ns、ew：這台車要不要停
fn held_by_lights(heading: Vec2, ns: TrafficLightState, ew: TrafficLightState) -> bool {
    use bevy::ecs::system::RunSystemOnce;

    let forward = Vec3::new(heading.x, 0.0, heading.y).normalize();
    let ahead = forward * 10.0;
    let light = |state| TrafficLight { state, ..default() };
    let mut world = World::new();
    // 號誌的正面（本地 −Z）朝南：正對往北開的車
    world.spawn((
        Transform::from_translation(ahead).with_rotation(Quat::from_rotation_y(PI)),
        light(ns),
    ));
    // 號誌的正面朝西：正對往東開的車
    world.spawn((
        Transform::from_translation(ahead).with_rotation(Quat::from_rotation_y(PI / 2.0)),
        light(ew),
    ));
    world
        .run_system_once(
            move |lights: Query<(&Transform, &TrafficLight), Without<NpcVehicle>>| {
                should_stop_for_traffic_light(
                    Vec3::ZERO,
                    forward,
                    &lights,
                    &NpcDrivingConfig::default(),
                )
            },
        )
        .unwrap()
}

#[test]
fn npc_car_obeys_the_light_that_faces_it() {
    use TrafficLightState::{Green, Red, Yellow};
    let north = Vec2::NEG_Y;
    assert!(held_by_lights(north, Red, Green));
    assert!(held_by_lights(north, Yellow, Green));
    assert!(!held_by_lights(north, Green, Red), "橫向的紅燈不關它的事");
    assert!(held_by_lights(Vec2::X, Green, Red));
    assert!(!held_by_lights(Vec2::X, Red, Green));
    // 車頭偏了 20° 還是要看它那一向的號誌
    let off_north = Vec2::from_angle(20.0_f32.to_radians()).rotate(north);
    assert!(held_by_lights(off_north, Red, Green));
}

#[test]
fn npc_car_at_any_heading_is_never_held_by_both_signal_phases() {
    // 南北向和東西向的紅燈時段互補：兩組都擋得住同一台車的話，它永遠等不到綠燈
    use TrafficLightState::{Green, Red};
    for degrees in (0..360).step_by(5) {
        let heading = Vec2::from_angle((degrees as f32).to_radians());
        assert!(
            !(held_by_lights(heading, Red, Green) && held_by_lights(heading, Green, Red)),
            "車頭朝 {degrees}° 時兩組號誌都擋得住它"
        );
    }
}

/// 車行道的範圍：車行路段扣掉兩側人行道；路口方塊裡，一條路的車行道從它有車行路段接進來的
/// 那一側穿過去（對面是徒步街或沒有路的話，只到橫向那條路的車行道邊緣；四個角落仍是人行道）
fn carriageway(layout: &MapLayout) -> Vec<Rect> {
    let asphalt = || {
        layout
            .segments
            .iter()
            .filter(|seg| seg.kind == RoadKind::Asphalt)
    };
    let mut rects: Vec<Rect> = asphalt()
        .map(|seg| {
            let road = segment_rect(seg);
            let inset = match seg.axis {
                RoadAxis::NorthSouth => Vec2::new(SIDEWALK_WIDTH, 0.0),
                RoadAxis::EastWest => Vec2::new(0.0, SIDEWALK_WIDTH),
            };
            Rect {
                min: road.min + inset,
                max: road.max - inset,
            }
        })
        .collect();
    // street 這條路在路口（沿著它的方向座標是 at，橫向那條路半寬 half）的 (前一側, 後一側)
    // 有沒有車行路段接進來
    let arms = |street: &Street, at: f32, half: f32| {
        let before = asphalt().any(|seg| {
            seg.street == street.name && seg.from < at - half && seg.to >= at - half - 0.01
        });
        let after = asphalt().any(|seg| {
            seg.street == street.name && seg.to > at + half && seg.from <= at + half + 0.01
        });
        (before, after)
    };
    // 沿著路的方向，車行道在路口方塊裡的範圍：有路段接進來的那一側到路緣，沒有的那一側退一個人行道寬
    let span = |at: f32, half: f32, (before, after): (bool, bool)| {
        let from = at - half + if before { 0.0 } else { SIDEWALK_WIDTH };
        let to = at + half - if after { 0.0 } else { SIDEWALK_WIDTH };
        (from, to)
    };
    let streets = layout.streets();
    for ns in streets.iter().filter(|s| s.axis == RoadAxis::NorthSouth) {
        for ew in streets.iter().filter(|s| s.axis == RoadAxis::EastWest) {
            let Ok(junction) = layout.junction(&ns.name, &ew.name) else {
                continue;
            };
            let (x, z) = (junction.center.x, junction.center.z);
            let (half_ns, half_ew) = (junction.ns_width / 2.0, junction.ew_width / 2.0);
            let ns_arms = arms(ns, z, half_ew);
            if ns_arms.0 || ns_arms.1 {
                let (from, to) = span(z, half_ew, ns_arms);
                rects.push(Rect::new(
                    x - half_ns + SIDEWALK_WIDTH,
                    from,
                    x + half_ns - SIDEWALK_WIDTH,
                    to,
                ));
            }
            let ew_arms = arms(ew, x, half_ns);
            if ew_arms.0 || ew_arms.1 {
                let (from, to) = span(x, half_ns, ew_arms);
                rects.push(Rect::new(
                    from,
                    z - half_ew + SIDEWALK_WIDTH,
                    to,
                    z + half_ew - SIDEWALK_WIDTH,
                ));
            }
        }
    }
    rects
}

/// 一台 NPC 車照正式生成的方式上路（停在路線第一個轉角、車頭朝第二個），繞滿 laps 圈
/// 或跑滿 max_frames 幀為止：回傳 (繞完幾圈, 車身中心離開車行道最遠幾公尺)
fn drive_route(
    layout: &MapLayout,
    route: &NpcRoute,
    preset: VehiclePreset,
    laps: usize,
    max_frames: usize,
) -> (usize, f32) {
    let points = &route.points;
    let heading = (points[1] - points[0]).normalize();
    let start = Transform::from_translation(points[0] + Vec3::Y * 0.5)
        .with_rotation(crate::core::math::look_rotation_y_flat(heading));
    let mut drive = TestDrive::new(start, preset, points.clone(), 1);
    let carriageway = carriageway(layout);
    let (mut done, mut worst, mut heading_for) = (0, 0.0_f32, 1);
    for _ in 0..max_frames {
        let (pos, target) = drive.step();
        let pos = Vec2::new(pos.x, pos.z);
        let off = carriageway
            .iter()
            .map(|rect| pos.distance(pos.clamp(rect.min, rect.max)))
            .fold(f32::INFINITY, f32::min);
        worst = worst.max(off);
        // 目標從第一個點換成第二個點＝又回到出發的轉角
        if heading_for == 0 && target == 1 {
            done += 1;
            if done == laps {
                break;
            }
        }
        heading_for = target;
    }
    (done, worst)
}

/// 車身中心最多可以離開車行道多遠（公尺）：轉彎時壓到路緣不算，開上人行道才算
const CARRIAGEWAY_TOLERANCE: f32 = 0.5;

#[test]
fn every_npc_car_laps_its_route_on_the_carriageway() {
    // 開場的每一台車各繞自己的路線兩圈（沒有避障、號誌和其他車），6 分鐘內要繞完
    let layout = crate::world::ximending_layout();
    for (name, vehicle_type, _) in crate::vehicle::INITIAL_TRAFFIC {
        let (laps, worst) = drive_route(
            &layout,
            layout.route(name),
            VehiclePreset::for_type(vehicle_type),
            2,
            60 * 360,
        );
        assert_eq!(laps, 2, "{name} 的{vehicle_type:?}繞不完兩圈");
        assert!(
            worst <= CARRIAGEWAY_TOLERANCE,
            "{name} 的{vehicle_type:?}離開車行道最遠 {worst} m"
        );
    }
}

#[test]
fn npc_cars_start_well_apart() {
    // 每台車停在自己路線的第一個轉角：兩台走同一條路線、或兩條路線從同一個轉角出發，車會疊在一起
    let layout = crate::world::ximending_layout();
    let starts: Vec<(&str, Vec3)> = crate::vehicle::INITIAL_TRAFFIC
        .iter()
        .map(|(name, ..)| (*name, layout.route(name).points[0]))
        .collect();
    for (i, (a, pos_a)) in starts.iter().enumerate() {
        for (b, pos_b) in &starts[i + 1..] {
            let gap = pos_a.distance(*pos_b);
            assert!(gap > 30.0, "{a} 和 {b} 的出發點只隔 {gap} m");
        }
    }
}

#[test]
fn npc_vehicles_clamped_to_map_bounds() {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    crate::world::install_map(&mut app);
    app.init_resource::<WeatherState>()
        .init_resource::<VehicleConfig>()
        .add_systems(Update, npc_vehicle_motion_system);
    // 四邊各一台在邊界外 0.5 m 的車
    let b = app.world().resource::<crate::world::MapBounds>().clone();
    let starts = [
        Vec3::new(b.max_x + 0.5, 0.5, 0.0),
        Vec3::new(b.min_x - 0.5, 0.5, 0.0),
        Vec3::new(0.0, 0.5, b.max_z + 0.5),
        Vec3::new(0.0, 0.5, b.min_z - 0.5),
    ];
    let ids: Vec<Entity> = starts
        .iter()
        .map(|p| {
            app.world_mut()
                .spawn((
                    Transform::from_translation(*p),
                    VehiclePreset::car().into_components(),
                    NpcVehicle::default(),
                ))
                .id()
        })
        .collect();
    app.update();
    let pos = |e: Entity| app.world().get::<Transform>(e).unwrap().translation;
    assert_eq!(pos(ids[0]).x, b.max_x);
    assert_eq!(pos(ids[1]).x, b.min_x);
    assert_eq!(pos(ids[2]).z, b.max_z);
    assert_eq!(pos(ids[3]).z, b.min_z);
}

/// 整張西門町、不開視窗：建築、號誌、開場的 NPC 車都由遊戲的啟動系統生成，
/// 每幀（1/60 秒）跑號誌、NPC 車的 AI（含 Rapier 的避障射線）和運動
fn traffic_app() -> App {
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
            1.0 / 60.0,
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
    let mut app = traffic_app();
    let layout = crate::world::ximending_layout();
    let carriageway = carriageway(&layout);
    let cars = traffic_cars(&mut app, &layout);
    let position = |app: &App, car: Entity| app.world().get::<Transform>(car).unwrap().translation;
    let mut last: Vec<Vec3> = cars.iter().map(|(_, car)| position(&app, *car)).collect();
    let mut travelled = vec![0.0_f32; cars.len()];
    let mut worst = vec![0.0_f32; cars.len()];
    let mut still = vec![0_usize; cars.len()];
    let mut longest_still = vec![0_usize; cars.len()];
    let mut frames_at_a_red_light = 0;
    // 三分鐘
    for _ in 0..60 * 180 {
        app.update();
        for (i, (_, car)) in cars.iter().enumerate() {
            let pos = position(&app, *car);
            let step = pos.distance(last[i]);
            travelled[i] += step;
            last[i] = pos;
            // 每秒不到 0.5 m 算停著
            still[i] = if step * 60.0 < 0.5 { still[i] + 1 } else { 0 };
            longest_still[i] = longest_still[i].max(still[i]);
            let pos = Vec2::new(pos.x, pos.z);
            let off = carriageway
                .iter()
                .map(|rect| pos.distance(pos.clamp(rect.min, rect.max)))
                .fold(f32::INFINITY, f32::min);
            worst[i] = worst[i].max(off);
            if app.world().get::<NpcVehicle>(*car).unwrap().state == NpcState::WaitingAtLight {
                frames_at_a_red_light += 1;
            }
        }
    }
    for (i, (name, _)) in cars.iter().enumerate() {
        assert!(
            travelled[i] > 450.0,
            "{name} 的車三分鐘只走了 {} m",
            travelled[i]
        );
        // 一次紅燈是 10 秒；停超過 40 秒就是卡住了
        assert!(
            longest_still[i] < 60 * 40,
            "{name} 的車連續停了 {} 秒",
            longest_still[i] / 60
        );
        // 車身中心沒有越過人行道、開到路的範圍外
        assert!(
            worst[i] < SIDEWALK_WIDTH,
            "{name} 的車離開車行道最遠 {} m",
            worst[i]
        );
    }
    assert!(frames_at_a_red_light > 0, "沒有車等過紅燈");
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
