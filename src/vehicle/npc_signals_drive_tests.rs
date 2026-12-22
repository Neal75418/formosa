//! NPC 車照號誌停：開車的測試。一條往北的路，停止線上游邊在 z 0；用 `TestDrive` 照各種幀率跑

use super::*;

/// 往北的車道在 x 0～3.5，停止線上游邊在 z 0，管它的是第 0 組
fn single_line() -> Vec<SignalSite> {
    vec![site(
        Vec2::new(0.0, -10.0),
        vec![line(Side::North, 0, 0.0, (0.0, 3.5))],
    )]
}

/// 每幀的 (車頭離停止線多遠, 車速, 狀態)
type Frame = (f32, f32, NpcState);

/// 汽車從 start 出發、車速 speed，開往北邊遠處（x 1.75），每秒 fps 幀；號誌是 network。
/// 跑 seconds 秒，回傳每幀的紀錄與最後的位置。車頭在車身中心前 2 m
fn drive_toward_the_line(
    network: SignalNetwork,
    start: Transform,
    speed: f32,
    fps: f32,
    seconds: f32,
) -> (Vec<Frame>, Transform) {
    let mut drive = car_toward_the_line(network, start, speed, fps);
    let record = run_for(&mut drive, fps, seconds);
    let last = *drive.world.get::<Transform>(drive.car).unwrap();
    (record, last)
}

/// 汽車從 start 出發、車速 speed，開往北邊遠處（x 1.75），每秒 fps 幀；號誌是 network
fn car_toward_the_line(
    network: SignalNetwork,
    start: Transform,
    speed: f32,
    fps: f32,
) -> TestDrive {
    let mut drive = TestDrive::new(
        start,
        VehiclePreset::car(),
        vec![Vec3::new(1.75, 0.5, -500.0)],
        0,
    )
    .with_fps(fps)
    .with_signals(network);
    drive
        .world
        .get_mut::<Vehicle>(drive.car)
        .unwrap()
        .current_speed = speed;
    drive
}

/// 跑 seconds 秒，回傳每幀的紀錄。車頭在車身中心前 2 m
fn run_for(drive: &mut TestDrive, fps: f32, seconds: f32) -> Vec<Frame> {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let frames = (seconds * fps).round() as usize;
    (0..frames)
        .map(|_| {
            drive.step();
            let transform = drive.world.get::<Transform>(drive.car).unwrap();
            let front = (transform.translation + transform.forward().as_vec3() * 2.0).z;
            let speed = drive.world.get::<Vehicle>(drive.car).unwrap().current_speed;
            let state = drive.world.get::<NpcVehicle>(drive.car).unwrap().state;
            (front, speed, state)
        })
        .collect()
}

/// 汽車車速 speed、車頭朝北離停止線 distance（在車道中間）出發
fn drive_at_the_line(
    network: SignalNetwork,
    distance: f32,
    speed: f32,
    fps: f32,
    seconds: f32,
) -> Vec<Frame> {
    let start = Transform::from_xyz(1.75, 0.5, distance + 2.0);
    drive_toward_the_line(network, start, speed, fps, seconds).0
}

/// 車停在線前：沒開過線、最後停住、車頭在線前 0～2 m；放開煞車之前（車速高於 `BRAKE_TO_REVERSE_SPEED`）
/// 的減速度不超過 3.5 m/s²。放開之後是滑行，車速低於 0.1 m/s 時車輛物理一幀就歸零，不算
fn assert_stops_before_the_line(frames: &[Frame], fps: f32, what: &str) {
    let closest = frames.iter().map(|f| f.0).fold(f32::INFINITY, f32::min);
    let (last, speed, state) = frames[frames.len() - 1];
    assert!(closest >= 0.0, "{what}：車頭開過線 {} m", -closest);
    assert_eq!(speed, 0.0, "{what}：最後還在動");
    assert!((0.0..=2.0).contains(&last), "{what}：車頭停在線前 {last} m");
    assert!(
        matches!(state, NpcState::WaitingAtLight { .. }),
        "{what}：停住時是 {state:?}"
    );
    let hardest = frames
        .windows(2)
        .filter(|w| {
            matches!(w[1].2, NpcState::WaitingAtLight { .. }) && w[0].1 > BRAKE_TO_REVERSE_SPEED
        })
        .map(|w| (w[0].1 - w[1].1) * fps)
        .fold(0.0, f32::max);
    assert!(hardest <= 3.5, "{what}：煞得太急，{hardest} m/s²");
}

const FRAME_RATES: [f32; 4] = [30.0, 60.0, 120.0, 144.0];

/// 車頭有沒有越過上游邊（例外要管到的情況真的發生了）
fn slid_past(frames: &[Frame]) -> bool {
    frames.iter().any(|f| f.0 < 0.0)
}

/// 車照號誌停、可能滑過上游邊：一進「等紅燈」就一直等到最後，車頭從頭到尾沒過上游邊 most_past 公尺以上，
/// 最後的車速不超過 `BRAKE_TO_REVERSE_SPEED`（放開煞車之後的滑行，不是照巡航開走）
fn assert_waits_within(frames: &[Frame], most_past: f32, what: &str) {
    let waiting = |f: &Frame| matches!(f.2, NpcState::WaitingAtLight { .. });
    let closest = frames.iter().map(|f| f.0).fold(f32::INFINITY, f32::min);
    assert!(closest >= -most_past, "{what}：車頭開過線 {} m", -closest);
    let first = frames
        .iter()
        .position(waiting)
        .unwrap_or_else(|| panic!("{what}：沒停"));
    if let Some(i) = frames[first..].iter().position(|f| !waiting(f)) {
        let (at, speed, state) = frames[first + i];
        panic!("{what}：停的途中變成 {state:?}（離線 {at} m、{speed} m/s）");
    }
    let speed = frames[frames.len() - 1].1;
    assert!(speed <= BRAKE_TO_REVERSE_SPEED, "{what}：最後車速 {speed}");
}

#[test]
fn npc_car_stops_before_a_red_light_with_its_front_0_to_2_m_short_of_the_line() {
    // 紅燈剛亮，接著紅 13 秒；車從 60 m 外開過來
    for fps in FRAME_RATES {
        let frames = drive_at_the_line(
            network_when(single_line(), 0, 0, Red),
            60.0,
            14.0,
            fps,
            12.0,
        );
        assert_stops_before_the_line(&frames, fps, &format!("{fps} fps"));
    }
}

#[test]
fn npc_car_that_slides_past_the_line_at_a_low_frame_rate_waits_there() {
    // 幀率低時放開煞車後滑得遠、滑得慢（滑行的減速度跟幀率成正比）：10 fps 停在線後約 0.25 m；
    // 4 fps（遊戲裡最長的一幀 0.25 秒）跑完 12 秒還在以約 0.24 m/s 往前滑。照樣在等紅燈，沒過斑馬線
    for fps in [4.0, 10.0] {
        let frames = drive_at_the_line(
            network_when(single_line(), 0, 0, Red),
            60.0,
            14.0,
            fps,
            12.0,
        );
        assert_waits_within(&frames, STOP_LINE_SETBACK, &format!("{fps} fps"));
        assert!(slid_past(&frames), "{fps} fps：沒滑過線，測不到例外");
    }
}

#[test]
fn npc_car_that_can_only_just_stop_on_a_fresh_red_stops_at_the_line() {
    // 紅燈剛亮，車離線剛好用最大煞車力停得下：決定要停、全力煞車。煞車瞄準的是線前 1 m，
    // 60 fps 以上會滑過上游邊幾公分（量到 2～6 cm），照樣停在那裡
    let full = npc_full_brake(
        &VehiclePreset::car().braking,
        None,
        None,
        &WeatherState::default(),
        &VehicleConfig::default(),
    );
    let distance = 14.0 * 14.0 / (2.0 * full) + 0.01;
    for fps in FRAME_RATES {
        let frames = drive_at_the_line(
            network_when(single_line(), 0, 0, Red),
            distance,
            14.0,
            fps,
            6.0,
        );
        assert_waits_within(&frames, 1.0, &format!("{fps} fps"));
        assert_eq!(frames[frames.len() - 1].1, 0.0, "{fps} fps：最後還在動");
        if fps >= 60.0 {
            assert!(slid_past(&frames), "{fps} fps：沒滑過線，測不到例外");
        }
    }
}

#[test]
fn npc_car_stops_on_yellow_if_it_can_and_goes_if_it_cannot() {
    // 黃燈剛亮：離線 36 m 的停得下（14 m/s 要 32.7 m），停住後一直紅到最後
    for fps in FRAME_RATES {
        let frames = drive_at_the_line(
            network_when(single_line(), 0, 0, Yellow),
            36.0,
            14.0,
            fps,
            12.0,
        );
        assert_stops_before_the_line(&frames, fps, &format!("{fps} fps、離線 36 m"));
    }
    // 離線 30 m 的停不下：照開，黃燈 3 秒內過線
    for fps in FRAME_RATES {
        let frames = drive_at_the_line(
            network_when(single_line(), 0, 0, Yellow),
            30.0,
            14.0,
            fps,
            4.0,
        );
        let crossed = frames
            .iter()
            .position(|f| f.0 < 0.0)
            .unwrap_or_else(|| panic!("{fps} fps：離線 30 m 的沒過線"));
        #[allow(clippy::cast_precision_loss)]
        let seconds = (crossed + 1) as f32 / fps;
        assert!(seconds < 3.0, "{fps} fps：{seconds} 秒才過線");
        let slowest = frames[..crossed]
            .iter()
            .map(|f| f.1)
            .fold(f32::INFINITY, f32::min);
        assert!(slowest > 13.0, "{fps} fps：過線前慢到 {slowest} m/s");
    }
}

/// 汽車以 14 m/s、車頭朝北離停止線 distance（在車道中間）出發，黃燈剛亮：照常開 before 秒（要已經決定
/// 「要過」），接著前面有東西、避障煞車 held 秒（測試直接把狀態設成煞車，號誌不改它），之後障礙走開
/// （設回巡航）再開 after 秒。回傳 (煞車那段的每幀, 障礙走開時的燈號, 之後的每幀)
fn held_up_after_deciding_to_go(
    distance: f32,
    fps: f32,
    before: f32,
    held: f32,
    after: f32,
) -> (Vec<Frame>, TrafficLightState, Vec<Frame>) {
    let start = Transform::from_xyz(1.75, 0.5, distance + 2.0);
    let network = network_when(single_line(), 0, 0, Yellow);
    let mut drive = car_toward_the_line(network, start, 14.0, fps);
    run_for(&mut drive, fps, before);
    let npc = drive.world.get::<NpcVehicle>(drive.car).unwrap();
    assert_eq!(
        npc.signal.map(|d| d.choice),
        Some(SignalChoice::Go),
        "{fps} fps：沒決定要過，測不到"
    );
    drive.world.get_mut::<NpcVehicle>(drive.car).unwrap().state = NpcState::Braking;
    let braking = run_for(&mut drive, fps, held);
    drive.world.get_mut::<NpcVehicle>(drive.car).unwrap().state = NpcState::Cruising;
    let light = drive.world.resource::<SignalNetwork>().light(0, 0);
    (braking, light, run_for(&mut drive, fps, after))
}

#[test]
fn npc_car_held_up_after_deciding_to_go_stops_if_it_moves_on_after_red() {
    // 黃燈剛亮、離線 30 m：停不下，決定要過。0.5 秒後前面有東西，避障把車煞停在線前，一直擋到紅燈亮了約 1 秒。
    // 「要過」假設的「照巡航在黃燈內過線」已經不成立：障礙走開後要開到線前停住，不是照記住的決定開過紅燈
    // （黃燈 3 秒、紅燈 13 秒，跑到黃燈亮起後第 12 秒都還是紅燈）
    for fps in FRAME_RATES {
        let (braking, light, after) = held_up_after_deciding_to_go(30.0, fps, 0.5, 3.5, 8.0);
        let (at, speed, _) = braking[braking.len() - 1];
        assert!(
            speed == 0.0 && at > 0.0,
            "{fps} fps：避障沒把車停在線前（離線 {at} m、{speed} m/s）"
        );
        assert_eq!(light, Red, "{fps} fps");
        assert_stops_before_the_line(&after, fps, &format!("{fps} fps"));
    }
}

#[test]
fn npc_car_held_up_after_deciding_to_go_decides_again_if_it_moves_on_during_yellow() {
    // 黃燈剛亮、離線 30 m：停不下，決定要過。0.5 秒後避障把車煞停，黃燈第 1.5 秒就走開：
    // 車停在離線約 18 m，重新判斷停得下，開到線前停住；不是照記住的「要過」從停著的地方起步，紅燈才到線
    for fps in FRAME_RATES {
        let (_, light, after) = held_up_after_deciding_to_go(30.0, fps, 0.5, 1.0, 8.0);
        assert_eq!(light, Yellow, "{fps} fps");
        assert_stops_before_the_line(&after, fps, &format!("{fps} fps"));
    }
}

#[test]
fn npc_car_braked_briefly_after_deciding_to_go_still_goes_if_it_still_cannot_stop() {
    // 黃燈剛亮、離線 18 m：停不下（14 m/s 要 32.7 m），決定要過。0.2 秒後避障煞車 0.2 秒（遊戲裡避障每 0.2 秒
    // 看一次，煞車最短就是這麼久）就走開：約 9.7 m/s、離線約 13 m，重新判斷照樣停不下（要約 16 m），
    // 照開、在黃燈內過線，不是被擋過一下就改成要停
    for fps in FRAME_RATES {
        let (_, light, after) = held_up_after_deciding_to_go(18.0, fps, 0.2, 0.2, 3.0);
        assert_eq!(light, Yellow, "{fps} fps");
        let crossed = after
            .iter()
            .position(|f| f.0 < 0.0)
            .unwrap_or_else(|| panic!("{fps} fps：沒過線"));
        #[allow(clippy::cast_precision_loss)]
        let seconds = 0.4 + (crossed + 1) as f32 / fps;
        assert!(seconds < 3.0, "{fps} fps：黃燈第 {seconds} 秒才過線");
    }
}

#[test]
fn npc_car_past_the_line_drives_on_when_the_light_turns_red() {
    // 車頭已經過線 1 m，紅燈才亮：照樣開出路口
    for fps in FRAME_RATES {
        let frames =
            drive_at_the_line(network_when(single_line(), 0, 0, Red), -1.0, 14.0, fps, 2.0);
        let (last, speed, state) = frames[frames.len() - 1];
        assert!(last < -25.0, "{fps} fps：兩秒只開到線後 {} m", -last);
        assert!(speed > 13.0, "{fps} fps：車速 {speed}");
        assert_eq!(state, NpcState::Cruising, "{fps} fps");
    }
}

#[test]
fn npc_car_well_below_the_curve_drives_up_to_the_line_before_stopping() {
    // 停在離線 20 m 的車（例如剛被前車擋住），紅燈時要開到線前再停，不是停在原地
    for fps in FRAME_RATES {
        let frames =
            drive_at_the_line(network_when(single_line(), 0, 0, Red), 20.0, 0.0, fps, 12.0);
        assert_stops_before_the_line(&frames, fps, &format!("{fps} fps"));
    }
}

#[test]
fn npc_car_keeps_steering_along_its_route_while_it_stops() {
    // 車頭往西偏 8° 開過來、看到紅燈就在停：停的途中照樣轉回往北，停在車道裡
    for fps in FRAME_RATES {
        let start = Transform::from_xyz(1.75, 0.5, 32.0)
            .with_rotation(Quat::from_rotation_y(8.0_f32.to_radians()));
        let (frames, last) = drive_toward_the_line(
            network_when(single_line(), 0, 0, Red),
            start,
            14.0,
            fps,
            12.0,
        );
        assert_stops_before_the_line(&frames, fps, &format!("{fps} fps"));
        let forward = last.forward().as_vec3();
        let off = Vec2::new(forward.x, forward.z).angle_to(NORTH).to_degrees();
        assert!(off.abs() < 2.0, "{fps} fps：停住時車頭偏 {off}°");
        assert!(
            (0.0..=3.5).contains(&last.translation.x),
            "{fps} fps：停在 x {}",
            last.translation.x
        );
    }
}

#[test]
fn npc_full_brake_is_the_deceleration_the_motion_system_applies() {
    use crate::core::WeatherType;
    use bevy::ecs::system::RunSystemOnce;
    // 晴天原廠、雨天又改了煞車與輪胎：AI 算的「煞車踩到底的減速度」，要等於運動系統踩到底時一秒減掉的車速
    let upgraded = VehicleModifications {
        brakes: ModLevel::Level2,
        tires: ModLevel::Level1,
        ..default()
    };
    for (weather_type, mods) in [
        (WeatherType::Clear, None),
        (WeatherType::Rainy, Some(upgraded)),
    ] {
        let weather = WeatherState {
            weather_type,
            intensity: 0.5,
            ..default()
        };
        let config = VehicleConfig::default();
        let preset = VehiclePreset::car();
        let full = npc_full_brake(&preset.braking, mods.as_ref(), None, &weather, &config);
        let mut world = World::new();
        world.insert_resource(crate::world::ximending_layout().bounds);
        world.insert_resource(weather);
        world.insert_resource(config);
        world.init_resource::<Time>();
        world
            .resource_mut::<Time>()
            .advance_by(std::time::Duration::from_millis(10));
        let mut components = preset.into_components();
        components.0.current_speed = 10.0;
        components.7.brake_input = 1.0;
        let mut car = world.spawn((Transform::IDENTITY, components, NpcVehicle::default()));
        if let Some(mods) = mods.clone() {
            car.insert(mods);
        }
        let car = car.id();
        world.run_system_once(npc_vehicle_motion_system).unwrap();
        let applied = (10.0 - world.get::<Vehicle>(car).unwrap().current_speed) / 0.01;
        assert!(
            (applied - full).abs() < 1e-2,
            "{weather_type:?}：AI 算 {full}、實際 {applied}"
        );
    }
}
