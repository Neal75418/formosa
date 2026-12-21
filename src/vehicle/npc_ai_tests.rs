//! NPC 車 AI 的測試：轉向、巡航速度上限、開場的每台車繞自己的路線

use super::*;
use crate::core::COLLISION_GROUP_STATIC;
use crate::vehicle::{NpcVehicle, VehiclePreset};
use crate::world::{segment_rect, MapLayout, NpcRoute, SurfaceKind, CURB_WIDTH};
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

/// 車行道的範圍：拼路面函式產出的車行道（路口裡交會路接進來、補上人行道與分隔島斷口的部分也在內）
fn carriageway(layout: &MapLayout) -> Vec<Rect> {
    layout
        .road_surfaces()
        .into_iter()
        .filter(|s| s.kind == SurfaceKind::Carriageway)
        .map(|s| s.rect)
        .collect()
}

/// 分隔島的範圍：綠色的部分加上圍著它的路緣石
fn islands(layout: &MapLayout) -> Vec<Rect> {
    layout
        .road_surfaces()
        .into_iter()
        .filter(|s| s.kind == SurfaceKind::Island)
        .map(|s| s.rect.inflate(CURB_WIDTH))
        .collect()
}

/// 車身中心在分隔島上的紀錄：壓進最深幾公尺（離島邊最近的那一邊；沒上島是 None）、
/// 在島上走了多遠（離島再上島，中間那段不算）
#[derive(Default)]
struct IslandVisit {
    depth: Option<f32>,
    path: f32,
    last: Option<Vec2>,
}

impl IslandVisit {
    fn record(&mut self, islands: &[Rect], p: Vec2) {
        let mut on_island = false;
        for rect in islands.iter().filter(|rect| rect.contains(p)) {
            let depth = (p - rect.min).min(rect.max - p).min_element();
            self.depth = Some(self.depth.map_or(depth, |d| d.max(depth)));
            on_island = true;
        }
        if on_island {
            self.path += self.last.map_or(0.0, |last| last.distance(p));
            self.last = Some(p);
        } else {
            self.last = None;
        }
    }

    fn exceeds(&self, depth_allowed: f32, path_allowed: f32) -> bool {
        self.depth
            .is_some_and(|d| d > depth_allowed || self.path > path_allowed)
    }
}

#[test]
fn island_visit_catches_a_shallow_crossing_and_skips_the_gap_between_visits() {
    // 寬 4.5 m 的島（和中央分隔島連路緣石一樣寬），點每 0.1 m 一個
    let island = [Rect::new(0.0, 0.0, 4.5, 20.0)];
    let at = |x: i16, z: i16| Vec2::new(f32::from(x) * 0.1, f32::from(z) * 0.1);
    // 貼著島端 0.5 m 橫越整個島：只壓進 0.5 m，但在島上走了 4 m 多
    let mut across = IslandVisit::default();
    for x in -10..=55 {
        across.record(&island, at(x, 5));
    }
    assert!(
        across.exceeds(1.0, 3.0),
        "壓進 {:?} m、走了 {} m",
        across.depth,
        across.path
    );
    assert!(
        !across.exceeds(1.0, f32::INFINITY),
        "只看深度就抓到：壓進 {:?} m",
        across.depth
    );
    // 從島端直直壓進 1.5 m 再停住：只走 1.5 m，要靠深度抓
    let mut deep = IslandVisit::default();
    for z in -5..=15 {
        deep.record(&island, at(22, z));
    }
    assert!(
        deep.exceeds(1.0, 3.0),
        "壓進 {:?} m、走了 {} m",
        deep.depth,
        deep.path
    );
    // 沿著島邊上島 1 m、下島走 3 m、再上島 1 m：中間在島外那段不算
    let mut twice = IslandVisit::default();
    for (x, zs) in [(2, 10..=20), (-2, 21..=49), (2, 50..=60)] {
        for z in zs {
            twice.record(&island, at(x, z));
        }
    }
    assert!((twice.path - 2.0).abs() < 1e-3, "走了 {} m", twice.path);
    assert!(!twice.exceeds(1.0, 3.0));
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
fn npc_car_pulling_away_near_a_corner_keeps_its_body_on_the_road() {
    // 車離轉角不到 waypoint_arrival_distance_sq 開根號的距離就換成下一個轉角當目標；停在這個範圍邊上的車
    // （等紅燈、前面有車）起步時車速很低，幾乎原地轉過去，之後沿著和下一段車道平行、往彎內偏到這個距離的線開。
    // 每條路線的每個轉角，讓那台車停在轉角前 0～這個距離的車道上再放行，
    // 開到下一個轉角之前，車身四個角都要在路的範圍內、車身中心不上分隔島。放行分兩種：照常加速；
    // 和轉彎途中一直被前方的車煞住（車速壓在 CRAWL，車頭對準新目標才放開），幾乎原地轉，切角最多。
    // npc_vehicle_motion_system 車速超過 0.5 m/s 才轉向：CRAWL 壓在剛好轉得動的速度
    const CRAWL: f32 = 0.6;
    // 迴轉時被煞住，車身中心越過分隔島開口邊緣是已知的限制：實測最深壓進 0.48 m、在島上走 2.02 m，
    // 各取 1 m、3 m 留餘量。只看深度會漏掉貼著島端橫越過去（中央分隔島連路緣石寬 4.5 m）
    const U_TURN_ISLAND_DEPTH: f32 = 1.0;
    const U_TURN_ISLAND_PATH: f32 = 3.0;
    let layout = crate::world::ximending_layout();
    let roads: Vec<Rect> = layout.segments.iter().map(segment_rect).collect();
    let islands = islands(&layout);
    let arrival = VehicleConfig::default()
        .npc
        .waypoint_arrival_distance_sq
        .sqrt();
    let mut wrong = Vec::new();
    for (name, vehicle_type, _) in crate::vehicle::INITIAL_TRAFFIC {
        let points = &layout.route(name).points;
        let half = crate::vehicle::npc_chassis(vehicle_type).0 / 2.0;
        let n = points.len();
        for k in 0..n {
            let along = (points[k] - points[(k + n - 1) % n]).normalize();
            // 在同一條路上迴轉（前後三個轉角都在同一段路的範圍內，中華路在路口掉頭）時被煞住，
            // 車身中心會越過中央分隔島的開口，怎麼選車道都避不開
            // （docs/known-issues.md「NPC 車離轉角 5 m 就換下一個目標」那一列）：這種壓進島的深度、
            // 在島上走的距離放寬到 U_TURN_ISLAND_DEPTH、U_TURN_ISLAND_PATH
            let u_turn = roads.iter().any(|rect| {
                [points[(k + n - 1) % n], points[k], points[(k + 1) % n]]
                    .iter()
                    .all(|p| rect.contains(Vec2::new(p.x, p.z)))
            });
            for (step, crawl) in (0..=10).flat_map(|step| [(step, false), (step, true)]) {
                // 0、0.5……5 m：最後一組停在範圍邊上，起步後才換目標
                #[allow(clippy::cast_precision_loss)]
                let back = arrival * step as f32 / 10.0;
                let start = Transform::from_translation(points[k] - along * back + Vec3::Y * 0.5)
                    .with_rotation(crate::core::math::look_rotation_y_flat(along));
                let mut drive = TestDrive::new(
                    start,
                    VehiclePreset::for_type(vehicle_type),
                    points.clone(),
                    k,
                );
                let (mut deepest, mut corner) = (0.0_f32, Vec2::ZERO);
                let mut island = IslandVisit::default();
                let mut crawling = crawl;
                for _ in 0..60 * 60 {
                    let (pos, target) = drive.step();
                    if target == (k + 2) % n {
                        break;
                    }
                    if crawling {
                        let heading = drive.world.get::<Transform>(drive.car).unwrap().forward();
                        let to_target = (points[target] - pos).with_y(0.0).normalize();
                        crawling = target != (k + 1) % n
                            || heading.with_y(0.0).normalize().dot(to_target) < 0.999;
                    }
                    if crawling {
                        let mut vehicle = drive.world.get_mut::<Vehicle>(drive.car).unwrap();
                        vehicle.current_speed = vehicle.current_speed.min(CRAWL);
                    }
                    let transform = drive.world.get::<Transform>(drive.car).unwrap();
                    let (distance, at) = traffic::body_outside_roads(&roads, transform, half);
                    if distance > deepest {
                        (deepest, corner) = (distance, at);
                    }
                    island.record(&islands, Vec2::new(pos.x, pos.z));
                }
                let (depth_allowed, path_allowed) = if crawl && u_turn {
                    (U_TURN_ISLAND_DEPTH, U_TURN_ISLAND_PATH)
                } else {
                    (f32::NEG_INFINITY, f32::NEG_INFINITY)
                };
                let island_too_far = island.exceeds(depth_allowed, path_allowed);
                if deepest > 0.0 || island_too_far {
                    let mut what = Vec::new();
                    if deepest > 0.0 {
                        what.push(format!(
                            "車身進街廓 {deepest:.2} m（車角 ({:.1}, {:.1})）",
                            corner.x, corner.y
                        ));
                    }
                    if let Some(d) = island.depth.filter(|_| island_too_far) {
                        what.push(format!(
                            "車身中心開上分隔島 {d:.2} m、在島上走了 {:.2} m",
                            island.path
                        ));
                    }
                    wrong.push(format!(
                        "{name} 的{vehicle_type:?}停在第 {k} 個轉角前 {back} m{}：{}",
                        if crawl { "、轉彎時被煞住" } else { "" },
                        what.join("、")
                    ));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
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

// 整張地圖一起跑的車流測試（號誌、Rapier、其他車）
#[path = "npc_traffic_tests.rs"]
mod traffic;
