//! NPC 車照號誌停的開車測試：`straight_road` 右邊那一線，停止線在 z 0，用各種幀率與天氣跑

use super::super::test_drive::{signal_ahead, straight_road, TestDrive, WEATHERS};
use super::*;
use crate::core::WeatherType;
use crate::world::TrafficObstacle;
use TrafficLightState::{Green, Red, Yellow};

const FRAME_RATES: [f32; 6] = [4.0, 10.0, 30.0, 60.0, 120.0, 144.0];

/// 每幀的（車頭離停止線多遠, 車速）；過了線是負的
type Frame = (f32, f32);

/// 燈剛亮起 light，汽車車速 speed、車頭離停止線 distance
fn car_at_the_line(
    light: TrafficLightState,
    distance: f32,
    speed: f32,
    fps: f32,
) -> (TestDrive, Entity) {
    let mut drive = TestDrive::new(straight_road(true), signal_ahead(light), fps);
    let along = 600.0 - 2.0 - distance;
    let car = drive.npc(VehicleType::Car, NpcVehicle::new(1, None), along, speed);
    (drive, car)
}

fn record(drive: &mut TestDrive, car: Entity, seconds: f32) -> Vec<Frame> {
    let mut frames = Vec::new();
    drive.run(seconds, |d| frames.push((d.front(car).y, d.speed(car))));
    frames
}

/// 最大的減速度（m/s²）。車速 0.1 m/s 以下的不算：剩不到 2 mm，浮點誤差就會讓它一幀停住
fn hardest_brake(frames: &[Frame], dt: f32) -> f32 {
    frames
        .windows(2)
        .filter(|w| w[0].1 > 0.1)
        .map(|w| (w[0].1 - w[1].1) / dt)
        .fold(0.0, f32::max)
}

/// 停在線前：沒開過線、最後停住、車頭在線前 0.9～1.2 m
fn assert_stops_before_the_line(frames: &[Frame], what: &str) {
    let closest = frames.iter().map(|f| f.0).fold(f32::INFINITY, f32::min);
    let (last, speed) = frames[frames.len() - 1];
    assert!(closest >= 0.0, "{what}：車頭開過線 {} m", -closest);
    assert!(speed < 0.01, "{what}：最後還有 {speed} m/s");
    assert!((0.9..=1.2).contains(&last), "{what}：車頭停在線前 {last} m");
}

#[test]
fn npc_car_stops_smoothly_before_a_red_light() {
    // 紅燈剛亮，接著紅 13 秒；車從 60 m 外以 14 m/s 開過來
    for fps in FRAME_RATES {
        let (mut drive, car) = car_at_the_line(Red, 60.0, 14.0, fps);
        let frames = record(&mut drive, car, 12.0);
        assert_stops_before_the_line(&frames, &format!("{fps} fps"));
        let hardest = hardest_brake(&frames, drive.dt());
        assert!(hardest < 3.1, "{fps} fps：煞到 {hardest} m/s²");
    }
}

#[test]
fn npc_car_stops_before_a_red_light_in_any_weather() {
    for weather in WEATHERS {
        for fps in [30.0, 120.0] {
            let (drive, car) = car_at_the_line(Red, 60.0, 14.0, fps);
            let mut drive = drive.with_weather(weather);
            let frames = record(&mut drive, car, 12.0);
            assert_stops_before_the_line(&frames, &format!("{weather:?}、{fps} fps"));
        }
    }
}

#[test]
fn npc_car_that_can_only_just_stop_on_a_fresh_red_does_not_cross_the_line() {
    // 紅燈剛亮，車離線剛好用最大煞車力停得下：全力煞車，停在線前（停車點是線前 1 m，這時停不到那麼前面）
    for weather in WEATHERS {
        for fps in FRAME_RATES {
            // 先量這種天氣煞車踩到底的減速度：車頭離線 1 m，一定要踩到底
            let (probe, car) = car_at_the_line(Red, 1.0, 1.0, fps);
            let mut probe = probe.with_weather(weather);
            let full = full_brake_of(&mut probe, car);
            let distance = 14.0 * 14.0 / (2.0 * full) + 0.01;
            let (drive, car) = car_at_the_line(Red, distance, 14.0, fps);
            let mut drive = drive.with_weather(weather);
            let frames = record(&mut drive, car, 6.0);
            let (last, speed) = frames[frames.len() - 1];
            assert_eq!(speed, 0.0, "{weather:?}、{fps} fps");
            assert!(last >= 0.0, "{weather:?}、{fps} fps：過線 {} m", -last);
            // 差 5 cm 就停不下：照開
            let (drive, car) = car_at_the_line(Red, distance - 0.05, 14.0, fps);
            let mut drive = drive.with_weather(weather);
            let frames = record(&mut drive, car, 1.0);
            let slowest = frames.iter().map(|f| f.1).fold(f32::INFINITY, f32::min);
            assert!(slowest > 13.9, "{weather:?}、{fps} fps：慢到 {slowest}");
        }
    }
}

/// 照這台車這時的天氣，煞車踩到底的減速度
fn full_brake_of(drive: &mut TestDrive, car: Entity) -> f32 {
    let world = &drive.world;
    let parts = (
        world.get::<Vehicle>(car).unwrap(),
        world.get::<VehiclePowerBand>(car).unwrap(),
        world.get::<VehicleBraking>(car).unwrap(),
        world.get::<VehicleSteering>(car).unwrap(),
        None,
        None,
    );
    ability(
        parts,
        world.resource::<WeatherState>(),
        world.resource::<VehicleConfig>(),
    )
    .full_brake
}

#[test]
fn npc_car_stops_on_yellow_if_it_can_and_goes_if_it_cannot() {
    for fps in FRAME_RATES {
        // 黃燈剛亮：離線 36 m 的停得下（14 m/s 要 32.7 m），停住後一直紅到最後
        let (mut drive, car) = car_at_the_line(Yellow, 36.0, 14.0, fps);
        let frames = record(&mut drive, car, 12.0);
        assert_stops_before_the_line(&frames, &format!("{fps} fps、離線 36 m"));
        // 離線 30 m 的停不下：照開，黃燈 3 秒內過線
        let (mut drive, car) = car_at_the_line(Yellow, 30.0, 14.0, fps);
        let frames = record(&mut drive, car, 2.9);
        assert!(frames[frames.len() - 1].0 < 0.0, "{fps} fps：沒過線");
        let slowest = frames.iter().map(|f| f.1).fold(f32::INFINITY, f32::min);
        assert!(slowest > 13.9, "{fps} fps：慢到 {slowest} m/s");
    }
}

#[test]
fn npc_car_held_up_on_yellow_stops_when_the_way_clears_on_red() {
    // 黃燈剛亮、離線 30 m：停不下，要過。這時線前 6 m 出現擋路的東西，車停在它前面；
    // 紅燈亮了一陣子它才走開：開到線前停住，不是接著闖過去
    for fps in FRAME_RATES {
        let (mut drive, car) = car_at_the_line(Yellow, 30.0, 14.0, fps);
        let obstacle = drive
            .world
            .spawn((
                Transform::from_xyz(1.75, 0.6, 6.0),
                Collider::cuboid(1.5, 0.5, 0.15),
                TrafficObstacle,
            ))
            .id();
        let blocked = record(&mut drive, car, 5.0);
        let (at, speed) = blocked[blocked.len() - 1];
        assert!(speed < 0.05 && at > 6.15, "{fps} fps：{at} m、{speed} m/s");
        assert_eq!(drive.world.resource::<SignalNetwork>().light(0, 0), Red);
        drive.world.despawn(obstacle);
        let frames = record(&mut drive, car, 9.0);
        assert_stops_before_the_line(&frames, &format!("{fps} fps"));
    }
}

#[test]
fn npc_car_past_the_line_drives_on_when_the_light_turns_red() {
    for fps in FRAME_RATES {
        let (mut drive, car) = car_at_the_line(Red, -1.0, 14.0, fps);
        let frames = record(&mut drive, car, 2.0);
        assert!(frames.iter().all(|f| f.1 > 13.9), "{fps} fps");
    }
}

#[test]
fn npc_car_waiting_a_little_over_the_line_leaves_on_green() {
    // 停下來等的時候車頭過了線 0.3 m：紅燈（13 秒）一直等，綠燈才走
    for fps in FRAME_RATES {
        let (mut drive, car) = car_at_the_line(Red, -0.3, 0.0, fps);
        drive.world.get_mut::<NpcVehicle>(car).unwrap().held_line = Some((0, 0));
        let waiting = record(&mut drive, car, 12.5);
        assert!(waiting.iter().all(|f| f.1 == 0.0), "{fps} fps：紅燈時動了");
        let after = record(&mut drive, car, 4.0);
        assert_eq!(drive.world.resource::<SignalNetwork>().light(0, 0), Green);
        assert!(after[after.len() - 1].0 < -10.0, "{fps} fps：綠燈沒走");
    }
}

#[test]
fn npc_car_stopped_far_from_the_line_drives_up_to_it() {
    // 停在離線 20 m 的車（例如剛才有東西擋著），紅燈時開到線前再停，不是停在原地
    for fps in FRAME_RATES {
        let (mut drive, car) = car_at_the_line(Red, 20.0, 0.0, fps);
        let frames = record(&mut drive, car, 12.0);
        assert_stops_before_the_line(&frames, &format!("{fps} fps"));
    }
}

#[test]
fn every_kind_of_npc_car_stops_with_its_own_nose_before_the_line() {
    for kind in [VehicleType::Car, VehicleType::Taxi, VehicleType::Bus] {
        let mut drive = TestDrive::new(straight_road(true), signal_ahead(Red), 60.0)
            .with_weather(WeatherType::Clear);
        let car = drive.npc(kind, NpcVehicle::new(1, None), 540.0, 10.0);
        let frames = record(&mut drive, car, 12.5);
        assert_stops_before_the_line(&frames, &format!("{kind:?}"));
    }
}
