//! NPC 車照號誌停：停不停的判斷、管著車的停止線。整段開車的測試在 `npc_signals_drive_tests`

use super::super::npc_ahead::Track;
use super::super::test_drive::{signal_ahead, straight_road};
use super::*;
use TrafficLightState::{Green, Red, Yellow};

#[test]
fn green_never_stops_a_car() {
    assert!(!must_stop(Green, 14.0, 60.0, 20.0));
    assert!(!must_stop(Green, 0.0, 0.0, 20.0));
}

#[test]
fn yellow_stops_a_car_that_can_brake_comfortably() {
    // 6 m/s 用 3 m/s² 停下要 6 m
    assert!(must_stop(Yellow, 6.0, 6.0, 20.0));
    assert!(!must_stop(Yellow, 6.0, 5.99, 20.0));
    // 不用最大煞車力：用 20 m/s² 停得下也一樣過
    assert!(!must_stop(Yellow, 10.0, 10.0, 20.0));
}

#[test]
fn red_stops_a_car_that_can_stop_at_its_full_brake() {
    // 10 m/s 用 20 m/s² 停下要 2.5 m
    assert!(must_stop(Red, 10.0, 2.5, 20.0));
    assert!(!must_stop(Red, 10.0, 2.49, 20.0));
    // 煞車比較弱的車停不下
    assert!(!must_stop(Red, 10.0, 2.5, 15.0));
}

/// `straight_road` 上的車頭離停止線 distance（負的是過線了）、車速 speed、燈號 light、記著 held：
/// 回傳（要停的線多遠, 之後記著的線）
fn heed(
    distance: f32,
    speed: f32,
    light: TrafficLightState,
    held: Option<(usize, usize)>,
) -> (Option<f32>, Option<(usize, usize)>) {
    let layout = straight_road(true);
    let track = Track::Strip(1);
    let ahead = Ahead::new(
        &layout.lanes,
        &track,
        600.0 - 2.0 - distance,
        |_| None,
        60.0,
    );
    let mut held = held;
    let line = stop_line_ahead(&ahead, 2.0, speed, 20.0, &signal_ahead(light), &mut held);
    (line, held)
}

/// 距離差不到 1 mm
fn is_at(line: Option<f32>, distance: f32) -> bool {
    line.is_some_and(|d| (d - distance).abs() < 1e-3)
}

#[test]
fn a_car_that_must_stop_remembers_the_line() {
    let (line, held) = heed(20.0, 10.0, Red, None);
    assert!(is_at(line, 20.0), "{line:?}");
    assert_eq!(held, Some((0, 0)));
    // 停不下的不停、也不記
    assert_eq!(heed(20.0, 14.0, Yellow, None), (None, None));
    // 決定停了之後，就算照現在的車速已經停不下，也還是停
    let (line, held) = heed(20.0, 14.0, Yellow, Some((0, 0)));
    assert!(is_at(line, 20.0), "{line:?}");
    assert_eq!(held, Some((0, 0)));
    // 記著別條線的不算
    assert_eq!(heed(20.0, 14.0, Yellow, Some((0, 1))), (None, None));
    // 綠燈放行，也忘掉
    assert_eq!(heed(20.0, 0.0, Green, Some((0, 0))), (None, None));
}

#[test]
fn a_line_the_car_is_stopping_for_holds_it_until_the_far_end_of_the_crosswalk() {
    // 車頭滑過線一點：決定要停的照樣停著，直到過了斑馬線的遠端（線後 6.4 m）；沒決定要停的繼續開
    let hold = Some((0, 0));
    for past in [0.3, STOP_LINE_SETBACK - 0.01] {
        let (line, held) = heed(-past, 0.0, Red, hold);
        assert!(is_at(line, -past), "過線 {past} m：{line:?}");
        assert_eq!(held, hold);
    }
    let too_far = -STOP_LINE_SETBACK - 0.01;
    assert_eq!(heed(too_far, 0.0, Red, hold), (None, None));
    assert_eq!(heed(-0.3, 0.0, Red, None), (None, None));
    assert_eq!(heed(-0.3, 0.0, Red, Some((0, 1))), (None, None));
    assert_eq!(heed(-0.3, 0.0, Green, hold), (None, None));
}
