//! NPC 車照號誌停：找管著自己的停止線、停不停、照速度曲線停在線前。
//! 純函式逐一核對邊界；開車的測試用 `TestDrive`，在只有一條停止線的路上跑

use super::*;
use crate::vehicle::npc_signals::{
    choose, follow_stop_curve, governing_stop_line, heed_signals, sight_distance, CurveControl,
    StopLine, SIGNAL_BRAKE_DECEL, STOP_LINE_SIGHT_MARGIN,
};
use crate::vehicle::{SignalChoice, SignalDecision, SignalNetwork};
use crate::world::{Approach, Side, SignalKind, SignalSite, STOP_LINE_SETBACK};
use TrafficLightState::{Green, Red, Yellow};

/// 往 heading 開的一個方向：停止線上游邊在沿路 stop_at、橫跨 span，管它的是第 group 組
fn line(heading: Side, group: usize, stop_at: f32, span: (f32, f32)) -> Approach {
    Approach {
        group,
        heading,
        segment: 0,
        stop_at,
        stop_spans: vec![span],
        head: Vec2::ZERO,
    }
}

/// 一個路口號誌點（全紅各 1 秒，一輪 24 秒：第 0 組 0～8 秒綠、8～11 秒黃、之後紅）
fn site(center: Vec2, approaches: Vec<Approach>) -> SignalSite {
    SignalSite {
        kind: SignalKind::Junction,
        center,
        all_red: [1.0, 1.0],
        approaches,
        zebras: Vec::new(),
        gaps: Vec::new(),
    }
}

/// 南北向的一條路上兩個號誌點：第 0 個在北邊遠處（往北的停止線在 z −50），第 1 個在原點
/// （往北的停止線在 z 10、往東的在 x −10）。往北的車道在 x 0～3.5，往東的在 z 0～3.5
fn two_sites() -> Vec<SignalSite> {
    vec![
        site(
            Vec2::new(0.0, -60.0),
            vec![line(Side::North, 0, -50.0, (0.0, 3.5))],
        ),
        site(
            Vec2::ZERO,
            vec![
                line(Side::North, 0, 10.0, (0.0, 3.5)),
                line(Side::East, 1, -10.0, (0.0, 3.5)),
            ],
        ),
    ]
}

const NORTH: Vec2 = Vec2::NEG_Y;

/// 車頭在 front、朝 forward，看得到 38 m、沒有決定要停的線時管著它的停止線
fn governing(front: Vec2, forward: Vec2) -> Option<StopLine> {
    governing_stop_line(&two_sites(), front, forward, 38.0, None)
}

fn stop_line(site: usize, approach: usize, distance: f32) -> StopLine {
    StopLine {
        site,
        approach,
        distance,
    }
}

#[test]
fn sight_distance_is_the_normal_stopping_distance_from_cruise_plus_a_margin() {
    // 汽車巡航 14 m/s：14² ÷ (2 × 3) + 5 ≈ 37.7 m
    assert!((sight_distance(14.0) - (14.0 * 14.0 / 6.0 + 5.0)).abs() < 1e-4);
    assert!((sight_distance(0.0) - STOP_LINE_SIGHT_MARGIN).abs() < 1e-6);
    assert_eq!(SIGNAL_BRAKE_DECEL, 3.0);
}

#[test]
fn the_line_governs_a_car_heading_within_45_degrees_of_its_direction() {
    let front = Vec2::new(1.75, 30.0);
    assert_eq!(governing(front, NORTH), Some(stop_line(1, 0, 20.0)));
    for degrees in [44.0_f32, -44.0] {
        let forward = Vec2::from_angle(degrees.to_radians()).rotate(NORTH);
        assert_eq!(
            governing(front, forward),
            Some(stop_line(1, 0, 20.0)),
            "偏 {degrees}°"
        );
    }
    for degrees in [46.0_f32, -46.0, 180.0] {
        let forward = Vec2::from_angle(degrees.to_radians()).rotate(NORTH);
        assert_eq!(governing(front, forward), None, "偏 {degrees}°");
    }
}

#[test]
fn the_line_governs_a_car_whose_front_is_across_its_span_with_1_m_slack() {
    // 往北的車道在 x 0～3.5
    for (x, governed) in [(-1.1, false), (-0.9, true), (4.4, true), (4.6, false)] {
        let found = governing(Vec2::new(x, 30.0), NORTH);
        assert_eq!(found.is_some(), governed, "車頭在 x {x}");
    }
}

#[test]
fn the_line_governs_a_car_heading_its_way_on_the_other_half_of_the_road() {
    // 雙向路：往北的停止線在 x 0～3.5（上游邊 z 10），往南的在 x −3.5～−0.25（上游邊 z −10）。
    // 轉彎甩到西半邊的往北車照樣歸往北的線管；出了路面（西邊路緣外 1 m 以上）就不算
    let sites = vec![site(
        Vec2::ZERO,
        vec![
            line(Side::North, 0, 10.0, (0.0, 3.5)),
            line(Side::South, 0, -10.0, (-3.5, -0.25)),
        ],
    )];
    let governs = |x: f32| governing_stop_line(&sites, Vec2::new(x, 30.0), NORTH, 38.0, None);
    assert_eq!(governs(-2.0), Some(stop_line(0, 0, 20.0)));
    assert_eq!(governs(-4.4), Some(stop_line(0, 0, 20.0)));
    assert_eq!(governs(-4.6), None);
    // 往南的車在東半邊也一樣
    let south = governing_stop_line(&sites, Vec2::new(2.0, -30.0), Vec2::Y, 38.0, None);
    assert_eq!(south, Some(stop_line(0, 1, 20.0)));
}

#[test]
fn only_the_lines_of_the_site_whose_road_the_car_is_on_govern_it() {
    // 兩條平行的南北向路：第 0 個號誌點往北的停止線在 x 0～3.5（上游邊 z 11），第 1 個在 x 50～53.5
    // （上游邊 z 10）。走第 1 條路的車只歸第 1 個管，就算第 0 條的線比較近
    let sites = vec![
        site(
            Vec2::new(-1.75, 0.0),
            vec![line(Side::North, 0, 11.0, (0.0, 3.5))],
        ),
        site(
            Vec2::new(51.75, 0.0),
            vec![line(Side::North, 0, 10.0, (50.0, 53.5))],
        ),
    ];
    let found = governing_stop_line(&sites, Vec2::new(51.75, 30.0), NORTH, 38.0, None);
    assert_eq!(found, Some(stop_line(1, 0, 20.0)));
}

#[test]
fn the_line_governs_from_its_upstream_edge_out_to_the_sight_distance() {
    // 停止線上游邊在 z 10：車頭正在線上還算；過線 1 cm 就不管了（北邊那一條遠在 60 m 外，看不到）
    assert_eq!(
        governing(Vec2::new(1.75, 10.0), NORTH),
        Some(stop_line(1, 0, 0.0))
    );
    assert_eq!(governing(Vec2::new(1.75, 9.99), NORTH), None);
    assert_eq!(
        governing(Vec2::new(1.75, 48.0), NORTH),
        Some(stop_line(1, 0, 38.0))
    );
    assert_eq!(governing(Vec2::new(1.75, 48.01), NORTH), None);
}

#[test]
fn a_car_past_one_line_is_governed_by_the_next_and_the_nearest_wins() {
    // 過了原點那一條，下一條是北邊遠處那一條
    assert_eq!(
        governing(Vec2::new(1.75, -20.0), NORTH),
        Some(stop_line(0, 0, 30.0))
    );
    // 兩條都看得到時管它的是近的那一條（遠的那一條排在前面）
    let both = governing_stop_line(&two_sites(), Vec2::new(1.75, 30.0), NORTH, 100.0, None);
    assert_eq!(both, Some(stop_line(1, 0, 20.0)));
}

#[test]
fn east_west_lines_govern_cars_heading_along_them() {
    let east = Vec2::X;
    assert_eq!(
        governing(Vec2::new(-20.0, 1.75), east),
        Some(stop_line(1, 1, 10.0))
    );
    assert_eq!(governing(Vec2::new(-20.0, -1.5), east), None);
}

#[test]
fn green_lets_the_car_go_and_forgets_what_it_decided() {
    for remembered in [None, Some(SignalChoice::Stop), Some(SignalChoice::Go)] {
        assert_eq!(choose(Green, remembered, 14.0, 20.0, 20.0), None);
    }
}

#[test]
fn yellow_stops_the_car_if_it_can_stop_at_the_normal_deceleration() {
    // 6 m/s 用 3 m/s² 停下要 6 m
    assert_eq!(
        choose(Yellow, None, 6.0, 6.0, 20.0),
        Some(SignalChoice::Stop)
    );
    assert_eq!(
        choose(Yellow, None, 6.0, 5.99, 20.0),
        Some(SignalChoice::Go)
    );
    // 黃燈不用最大煞車力：用 20 m/s² 停得下也一樣過
    assert_eq!(
        choose(Yellow, None, 10.0, 10.0, 20.0),
        Some(SignalChoice::Go)
    );
}

#[test]
fn red_stops_the_car_if_it_can_stop_at_its_full_brake() {
    // 10 m/s 用 20 m/s² 停下要 2.5 m
    assert_eq!(choose(Red, None, 10.0, 2.5, 20.0), Some(SignalChoice::Stop));
    assert_eq!(choose(Red, None, 10.0, 2.49, 20.0), Some(SignalChoice::Go));
    // 煞車比較弱的車停不下
    assert_eq!(choose(Red, None, 10.0, 2.5, 15.0), Some(SignalChoice::Go));
    // 正在倒退的車當成停著：離線再近也停得下
    assert_eq!(choose(Red, None, -5.0, 0.1, 20.0), Some(SignalChoice::Stop));
}

#[test]
fn a_decision_on_yellow_or_red_sticks_until_green() {
    for light in [Yellow, Red] {
        // 停得下也照樣過、停不下也照樣停
        assert_eq!(
            choose(light, Some(SignalChoice::Go), 2.0, 30.0, 20.0),
            Some(SignalChoice::Go),
            "{light:?}"
        );
        assert_eq!(
            choose(light, Some(SignalChoice::Stop), 14.0, 1.0, 20.0),
            Some(SignalChoice::Stop),
            "{light:?}"
        );
    }
}

#[test]
fn stopping_brakes_to_the_curve_and_catches_up_only_well_below_it() {
    // 離線 25 m：瞄準線前 1 m，曲線上的車速是 √(2 × 3 × 24) = 12 m/s
    let brake = |speed: f32, distance: f32| match follow_stop_curve(speed, distance, 20.0) {
        CurveControl::Brake(brake) => brake,
        CurveControl::CatchUp => panic!("{speed} m/s、離線 {distance} m 不該補油門"),
    };
    assert_eq!(follow_stop_curve(10.99, 25.0, 20.0), CurveControl::CatchUp);
    // 低於曲線不到 1 m/s：照剛好停在瞄準點的減速度輕輕煞
    assert!((brake(11.0, 25.0) - 11.0 * 11.0 / 48.0 / 20.0).abs() < 1e-6);
    assert!((brake(12.0, 25.0) - 144.0 / 48.0 / 20.0).abs() < 1e-6);
    assert!((brake(14.0, 25.0) - 196.0 / 48.0 / 20.0).abs() < 1e-6);
    // 要的減速度超過最大煞車力時踩到底；過了瞄準點還在動也是
    assert_eq!(brake(14.0, 2.0), 1.0);
    assert_eq!(brake(2.0, 0.5), 1.0);
    // 慢到煞車會變成倒車時放開
    assert_eq!(brake(BRAKE_TO_REVERSE_SPEED, 1.1), 0.0);
    assert_eq!(brake(0.0, 1.0), 0.0);
    assert!(brake(BRAKE_TO_REVERSE_SPEED + 0.01, 1.1) > 0.0);
}

// ============================================================================
// 記住的決定
// ============================================================================

/// sites 的號誌，第 site 個號誌點第 group 組剛亮起 light（每次往前 0.01 秒找）
fn network_when(
    sites: Vec<SignalSite>,
    site: usize,
    group: usize,
    light: TrafficLightState,
) -> SignalNetwork {
    let mut network = SignalNetwork::new(sites, 0);
    // 先離開這個燈號，再走到它剛亮起；一輪不到 30 秒
    for _ in 0..3000 {
        if network.light(site, group) != light {
            break;
        }
        network.advance(0.01);
    }
    for _ in 0..3000 {
        if network.light(site, group) == light {
            return network;
        }
        network.advance(0.01);
    }
    panic!("第 {site} 個號誌點第 {group} 組一直沒亮 {light:?}");
}

/// 一台汽車，車頭在 front、朝北，車速 speed；車頭在車身中心前 2 m
fn car_at(front: Vec2, speed: f32, state: NpcState) -> (NpcVehicle, Transform, Vehicle) {
    let npc = NpcVehicle { state, ..default() };
    let transform = Transform::from_xyz(front.x, 0.5, front.y + 2.0);
    let vehicle = Vehicle {
        current_speed: speed,
        ..VehiclePreset::car().vehicle
    };
    (npc, transform, vehicle)
}

#[test]
fn a_remembered_decision_counts_only_for_its_own_line() {
    // 原點那一條（第 1 個號誌點第 0 個方向）剛變紅燈，車停得下
    let network = network_when(two_sites(), 1, 0, Red);
    let front = Vec2::new(1.75, 30.0);
    for other in [(0, 0), (1, 1)] {
        let (mut npc, transform, vehicle) = car_at(front, 10.0, NpcState::Cruising);
        npc.signal = Some(SignalDecision {
            site: other.0,
            approach: other.1,
            choice: SignalChoice::Go,
        });
        heed_signals(
            &mut npc,
            &transform,
            &vehicle,
            20.0,
            &network,
            &NpcDrivingConfig::default(),
        );
        assert_eq!(
            npc.state,
            NpcState::WaitingAtLight { distance: 20.0 },
            "別條線的決定 {other:?} 不算"
        );
        assert_eq!(
            npc.signal,
            Some(SignalDecision {
                site: 1,
                approach: 0,
                choice: SignalChoice::Stop
            })
        );
    }
}

/// 第 site 個號誌點第 approach 個方向的決定
fn decided(site: usize, approach: usize, choice: SignalChoice) -> SignalDecision {
    SignalDecision {
        site,
        approach,
        choice,
    }
}

#[test]
fn a_remembered_decision_for_the_governing_line_wins_over_a_fresh_one() {
    // 原點那一條紅燈，車離線 20 m、10 m/s：重新判斷是停得下。記住的是「要過」就照樣過
    let network = network_when(two_sites(), 1, 0, Red);
    let (mut npc, transform, vehicle) = car_at(Vec2::new(1.75, 30.0), 10.0, NpcState::Cruising);
    npc.signal = Some(decided(1, 0, SignalChoice::Go));
    let config = NpcDrivingConfig::default();
    heed_signals(&mut npc, &transform, &vehicle, 20.0, &network, &config);
    assert_eq!(npc.state, NpcState::Cruising);
    assert_eq!(npc.signal, Some(decided(1, 0, SignalChoice::Go)));
    // 黃燈，車離線 20 m、14 m/s：重新判斷是停不下（要 32.7 m）。記住的是「要停」就照樣停
    let network = network_when(two_sites(), 1, 0, Yellow);
    let (mut npc, transform, vehicle) = car_at(Vec2::new(1.75, 30.0), 14.0, NpcState::Cruising);
    npc.signal = Some(decided(1, 0, SignalChoice::Stop));
    heed_signals(&mut npc, &transform, &vehicle, 20.0, &network, &config);
    assert_eq!(npc.state, NpcState::WaitingAtLight { distance: 20.0 });
    assert_eq!(npc.signal, Some(decided(1, 0, SignalChoice::Stop)));
}

#[test]
fn a_line_the_car_decided_to_stop_for_holds_it_until_the_far_end_of_the_crosswalk() {
    // 原點那一條（上游邊 z 10）紅燈，車頭滑過上游邊 past m、已經停住。決定要停的照樣停著（距離是負的），
    // 直到車頭過了斑馬線的遠端（上游邊後 6.4 m）；沒有決定、決定要過、決定要停的是別條線的，照巡航開出去
    let network = network_when(two_sites(), 1, 0, Red);
    let config = NpcDrivingConfig::default();
    let stop = Some(decided(1, 0, SignalChoice::Stop));
    let cases = [
        (0.3, stop, true),
        (STOP_LINE_SETBACK - 0.01, stop, true),
        (STOP_LINE_SETBACK + 0.01, stop, false),
        (0.3, None, false),
        (0.3, Some(decided(1, 0, SignalChoice::Go)), false),
        (0.3, Some(decided(0, 0, SignalChoice::Stop)), false),
        (0.3, Some(decided(1, 1, SignalChoice::Stop)), false),
    ];
    for (past, signal, holds) in cases {
        let (mut npc, transform, vehicle) = car_at(
            Vec2::new(1.75, 10.0 - past),
            0.0,
            NpcState::WaitingAtLight { distance: 0.5 },
        );
        npc.signal = signal;
        heed_signals(&mut npc, &transform, &vehicle, 20.0, &network, &config);
        if holds {
            let NpcState::WaitingAtLight { distance } = npc.state else {
                panic!("過線 {past} m、{signal:?}：{:?}", npc.state);
            };
            assert!(
                (distance + past).abs() < 1e-4,
                "過線 {past} m：距離 {distance}"
            );
            assert_eq!(npc.signal, stop, "過線 {past} m");
        } else {
            assert_eq!(npc.state, NpcState::Cruising, "過線 {past} m、{signal:?}");
            assert_eq!(npc.signal, None, "過線 {past} m、{signal:?}");
        }
    }
    // 變綠燈就放行
    let network = network_when(two_sites(), 1, 0, Green);
    let (mut npc, transform, vehicle) = car_at(
        Vec2::new(1.75, 9.7),
        0.0,
        NpcState::WaitingAtLight { distance: -0.3 },
    );
    npc.signal = stop;
    heed_signals(&mut npc, &transform, &vehicle, 20.0, &network, &config);
    assert_eq!(npc.state, NpcState::Cruising);
    assert_eq!(npc.signal, None);
}

#[test]
fn a_car_with_no_line_ahead_cruises_and_forgets_its_decision() {
    let network = network_when(two_sites(), 1, 0, Red);
    // 開過原點那一條 1 m，北邊那一條還在 59 m 外
    let (mut npc, transform, vehicle) = car_at(
        Vec2::new(1.75, 9.0),
        14.0,
        NpcState::WaitingAtLight { distance: 0.5 },
    );
    npc.signal = Some(SignalDecision {
        site: 1,
        approach: 0,
        choice: SignalChoice::Go,
    });
    heed_signals(
        &mut npc,
        &transform,
        &vehicle,
        20.0,
        &network,
        &NpcDrivingConfig::default(),
    );
    assert_eq!(npc.state, NpcState::Cruising);
    assert_eq!(npc.signal, None);
}

#[test]
fn a_car_sees_lines_out_to_its_normal_stopping_distance_from_cruise_speed_plus_5_m() {
    // 汽車巡航是極速 35 m/s 的四成（14 m/s），看得到 14² ÷ 6 ＋ 5 ≈ 37.7 m；原點那一條剛變紅燈
    let network = network_when(two_sites(), 1, 0, Red);
    let config = NpcDrivingConfig::default();
    let sight =
        sight_distance(VehiclePreset::car().vehicle.max_speed * config.cruising_speed_ratio);
    for (distance, waits) in [(sight - 0.05, true), (sight + 0.05, false)] {
        let (mut npc, transform, vehicle) =
            car_at(Vec2::new(1.75, 10.0 + distance), 10.0, NpcState::Cruising);
        heed_signals(&mut npc, &transform, &vehicle, 20.0, &network, &config);
        assert_eq!(
            matches!(npc.state, NpcState::WaitingAtLight { .. }),
            waits,
            "離線 {distance} m"
        );
    }
}

#[test]
fn signals_wait_while_the_car_is_dodging_an_obstacle() {
    // 避障優先：煞車、停住、倒車中的車不看號誌。記住的「要停」留著；「要過」作廢（它假設車照巡航在
    // 黃燈內過線，被擋下的車不一定過得了），回到巡航時重新判斷
    let network = network_when(two_sites(), 1, 0, Red);
    for state in [NpcState::Braking, NpcState::Stopped, NpcState::Reversing] {
        for (choice, kept) in [(SignalChoice::Stop, true), (SignalChoice::Go, false)] {
            let (mut npc, transform, vehicle) = car_at(Vec2::new(1.75, 30.0), 10.0, state);
            npc.signal = Some(decided(1, 0, choice));
            heed_signals(
                &mut npc,
                &transform,
                &vehicle,
                20.0,
                &network,
                &NpcDrivingConfig::default(),
            );
            assert_eq!(npc.state, state, "{state:?}、{choice:?}");
            assert_eq!(
                npc.signal,
                kept.then_some(decided(1, 0, choice)),
                "{state:?}、{choice:?}"
            );
        }
    }
}

#[path = "npc_signals_drive_tests.rs"]
mod drive;
