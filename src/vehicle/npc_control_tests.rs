use super::*;
use crate::world::LanePath;

const FULL_BRAKE: f32 = 20.0;

/// 從車速 speed、離停的地方 distance 開始，每幀照限制走 seconds 秒：（最後的車速, 離停的地方多遠, 用過最大的減速度）
fn drive_to_a_stop(
    mut speed: f32,
    mut distance: f32,
    reaction: f32,
    fps: f32,
    seconds: f32,
) -> (f32, f32, f32) {
    let dt = 1.0 / fps;
    let mut hardest = 0.0_f32;
    for _ in 0..(seconds * fps) as usize {
        let limit = Limit {
            distance,
            speed: 0.0,
            reaction,
        };
        let accel = limit.accel(speed, FULL_BRAKE, dt);
        assert!(accel.is_finite());
        hardest = hardest.max(-accel);
        speed = (speed + accel * dt).max(0.0);
        distance -= speed * dt;
    }
    (speed, distance, hardest)
}

#[test]
fn cars_stop_at_the_same_place_at_any_frame_rate() {
    for fps in [10.0, 30.0, 60.0, 144.0] {
        let (speed, distance, hardest) = drive_to_a_stop(14.0, 60.0, 0.0, fps, 20.0);
        assert!(speed < 0.01, "{fps} fps：{speed}");
        assert!(distance.abs() < 0.1, "{fps} fps：停在 {distance}");
        // 從頭到尾就是一般煞車，不會最後一下煞到底
        assert!(hardest < COMFORT_BRAKE + 0.05, "{fps} fps：{hardest}");
    }
}

#[test]
fn keeping_to_the_allowed_speed_is_an_ordinary_brake_every_frame() {
    // 每一幀都剛好開在允許的車速上：離得多近、每秒幾幀，減速度都是一般煞車
    for fps in [10.0, 30.0, 144.0] {
        for distance in [1.5, 10.0, 60.0] {
            let dt = 1.0 / fps;
            let allowed = |distance: f32| {
                let speed = 0.0;
                let reaction = 0.0;
                Limit {
                    distance,
                    speed,
                    reaction,
                }
                .allowed(dt)
            };
            let now = allowed(distance);
            let brake = (now - allowed(distance - now * dt)) / dt;
            assert!(
                (brake - COMFORT_BRAKE).abs() < 0.02,
                "{fps} fps、{distance} m：{brake}"
            );
        }
    }
}

#[test]
fn cars_are_down_to_the_limit_when_they_reach_a_bend() {
    // 14 m/s 開向 60 m 外限速 4.5 m/s 的彎：到的時候已經降到限速，一路是一般煞車
    for fps in [10.0, 30.0, 60.0, 144.0] {
        let dt = 1.0 / fps;
        let (mut speed, mut distance, mut hardest) = (14.0_f32, 60.0_f32, 0.0_f32);
        while distance > 0.0 {
            let bend = Limit {
                distance,
                speed: 4.5,
                reaction: 0.0,
            };
            let accel = bend.accel(speed, FULL_BRAKE, dt);
            hardest = hardest.max(-accel);
            speed += accel * dt;
            distance -= speed * dt;
        }
        assert!((speed - 4.5).abs() < 0.05, "{fps} fps：{speed}");
        assert!(hardest < COMFORT_BRAKE + 0.05, "{fps} fps：{hardest}");
    }
}

#[test]
fn a_reaction_time_leaves_room_while_moving_and_still_closes_up() {
    // 同樣車速，留反應時間的要離更遠；停下時一樣停在該停的地方
    let at = |reaction| Limit {
        distance: 30.0,
        speed: 0.0,
        reaction,
    };
    assert!(at(1.0).allowed(0.0) < at(0.0).allowed(0.0) - 2.0);
    let (speed, distance, _) = drive_to_a_stop(10.0, 60.0, 1.0, 60.0, 25.0);
    assert!(speed < 0.01 && distance.abs() < 0.1, "{speed} {distance}");
    // 跟著等速的前車：間距是車速 × 反應時間時，剛好可以維持同樣的車速
    let follow = Limit {
        distance: 8.0,
        speed: 8.0,
        reaction: 1.0,
    };
    assert!((follow.allowed(0.0) - 8.0).abs() < 1e-4);
}

#[test]
fn a_car_at_or_past_the_place_brakes_instead_of_forgetting_it() {
    // 剛好到了、過了一點點、過了 3 m：不留反應時間、留 1 秒都要煞到底
    for distance in [0.0, -0.000_15, -3.0] {
        for reaction in [0.0, 1.0] {
            let limit = Limit {
                distance,
                speed: 0.0,
                reaction,
            };
            assert_eq!(limit.allowed(0.016), 0.0);
            assert_eq!(limit.accel(5.0, FULL_BRAKE, 0.016), -FULL_BRAKE);
            // 停著的不會動
            assert_eq!(limit.accel(0.0, FULL_BRAKE, 0.016), 0.0);
        }
    }
    // 在彎裡、比限速快一點點：只降到限速，不會煞過頭
    let curve = Limit {
        distance: 0.0,
        speed: 4.5,
        reaction: 0.0,
    };
    let after = 4.6 + curve.accel(4.6, FULL_BRAKE, 0.016) * 0.016;
    assert!((after - 4.5).abs() < 1e-4, "{after}");
}

#[test]
fn cars_speed_up_gently_and_not_beyond_the_limit() {
    let cruise = Limit {
        distance: 0.0,
        speed: 14.0,
        reaction: 0.0,
    };
    assert_eq!(cruise.accel(0.0, FULL_BRAKE, 0.016), COMFORT_ACCEL);
    let after = 13.99 + cruise.accel(13.99, FULL_BRAKE, 0.1) * 0.1;
    assert!((after - 14.0).abs() < 1e-4, "{after}");
    // 前車比我快：不用煞車
    let ahead = Limit {
        distance: 1.0,
        speed: 10.0,
        reaction: 1.0,
    };
    assert_eq!(ahead.accel(8.0, FULL_BRAKE, 0.016), 0.0);
}

#[test]
fn cornering_speed_depends_on_grip_and_steering() {
    // 半徑 5.1 m：√(4 × 5.1) = 4.517 m/s；抓地力剩一半時 3.194
    let agile = |_| 10.0;
    assert!((cornering_speed(5.1, 1.0, agile) - 4.517).abs() < 1e-3);
    assert!((cornering_speed(5.1, 0.5, agile) - 3.194).abs() < 1e-3);
    // 轉向能力 0.8 rad/s：0.7 × 0.8 × 5.1 = 2.856
    assert!((cornering_speed(5.1, 1.0, |_| 0.8) - 2.856).abs() < 1e-3);
    // 反過來：開這個車速時轉得過去的最小半徑，限速剛好就是現在的車速
    for speed in [3.0, 8.0, 14.0] {
        for (traction, yaw) in [(1.0, 10.0), (0.5, 10.0), (1.0, 0.8)] {
            let radius = tightest_radius(speed, traction, |_| yaw);
            let limit = cornering_speed(radius, traction, |_| yaw);
            assert!(
                (limit - speed).abs() < 1e-3,
                "{speed} {traction} {yaw} → {limit}"
            );
        }
    }
}

/// 照參考線打方向開 seconds 秒：（離參考線最遠的偏差, 最後的偏差）
fn follow(
    path: &LanePath,
    from: Vec2,
    mut heading: Vec2,
    speed: f32,
    max_yaw: f32,
    fps: f32,
    seconds: f32,
) -> (f32, f32) {
    let dt = 1.0 / fps;
    let mut pos = from;
    let (mut worst, mut last) = (0.0_f32, 0.0_f32);
    for _ in 0..(seconds * fps) as usize {
        let (along, lateral) = path.project(pos);
        worst = worst.max(lateral.abs());
        last = lateral.abs();
        let rate = yaw_rate(
            path.at(along + speed * dt / 2.0),
            lateral,
            heading,
            speed,
            max_yaw,
        );
        heading = Vec2::from_angle(rate * dt).rotate(heading);
        pos += heading * speed * dt;
    }
    (worst, last)
}

#[test]
fn cars_stay_on_the_line_through_a_turn() {
    // 半徑 5.1 m 的右轉、左轉，4.5 m/s：偏差不到 10 cm
    for out in [Vec2::X, Vec2::NEG_X] {
        let end = Vec2::new(0.0, -20.0) + out * 20.0;
        let path = LanePath::turn(Vec2::ZERO, Vec2::NEG_Y, end, out, 5.1);
        for fps in [30.0, 60.0, 120.0] {
            let (worst, _) = follow(&path, Vec2::ZERO, Vec2::NEG_Y, 4.5, 3.0, fps, 7.0);
            assert!(worst < 0.1, "{fps} fps 往 {out}：{worst}");
        }
    }
}

#[test]
fn a_car_off_the_line_comes_back_without_swinging_past() {
    let path = LanePath::line(Vec2::ZERO, Vec2::new(200.0, 0.0));
    for side in [1.0, -1.0] {
        let from = Vec2::new(0.0, side);
        let (worst, last) = follow(&path, from, Vec2::X, 8.0, 2.0, 60.0, 5.0);
        assert!(worst < 1.01 && last < 0.02, "{worst} {last}");
    }
}

#[test]
fn slow_cars_do_not_spin_on_the_spot() {
    // 朝反方向、慢慢開：每走一公尺最多轉 1/1.2 rad
    let on = LanePath::line(Vec2::ZERO, Vec2::X).at(0.0);
    let rate = yaw_rate(on, 0.0, Vec2::new(-1.0, 0.01).normalize(), 0.5, 10.0);
    assert!((rate.abs() - 0.5 / 1.2).abs() < 1e-3, "{rate}");
    // 轉向能力是上限
    let on = LanePath::turn(Vec2::ZERO, Vec2::X, Vec2::new(5.0, 5.0), Vec2::Y, 5.0).at(1.0);
    assert_eq!(yaw_rate(on, 0.0, on.heading, 8.0, 0.6), 0.6);
}
