//! NPC 車照號誌停：沿接下來要開的路找前面第一條停止線，照燈號、車速、距離決定停不停。
//! 燈號從 `SignalNetwork` 讀，不看燈頭

use super::npc_ahead::Ahead;
use super::npc_control::COMFORT_BRAKE;
use super::{SignalNetwork, TrafficLightState};
use crate::world::STOP_LINE_SETBACK;

/// 決定要停的那一條停止線，車頭過了上游邊多遠之內仍然管著車（公尺）：到斑馬線的遠端（路口是交會路車行道的路緣）。
/// 紅燈亮起時離線剛好停得下、全力煞車的車，會滑過上游邊一點；那條線一不管它，車就開進路口
const STOP_HOLD_PAST_LINE: f32 = STOP_LINE_SETBACK;

/// 車速 speed 的車以 decel 的減速度在 distance 內停得下
fn can_stop(speed: f32, distance: f32, decel: f32) -> bool {
    speed * speed <= 2.0 * decel * distance
}

/// 停不停：綠燈不停；黃燈用 `COMFORT_BRAKE`、紅燈煞到底（full_brake），在 distance 內停得下就停、停不下就過。
/// 不用記住「要過」：照 `COMFORT_BRAKE` 以內減速的車，停不下之後不會變成停得下
pub(super) fn must_stop(
    light: TrafficLightState,
    speed: f32,
    distance: f32,
    full_brake: f32,
) -> bool {
    match light {
        TrafficLightState::Green => false,
        TrafficLightState::Yellow => can_stop(speed, distance, COMFORT_BRAKE),
        TrafficLightState::Red => can_stop(speed, distance, full_brake),
    }
}

/// 要停的停止線離車頭多遠（滑過上游邊時是負的）；不用停是 None。只看前方第一條，
/// 開過的不管它，例外是 held（決定要停的那一條）：車頭過了上游邊 `STOP_HOLD_PAST_LINE` 之內照樣停著。
/// half_length 是車身長的一半、speed 是車速、full_brake 是煞車踩到底的減速度
pub(super) fn stop_line_ahead(
    ahead: &Ahead,
    half_length: f32,
    speed: f32,
    full_brake: f32,
    network: &SignalNetwork,
    held: &mut Option<(usize, usize)>,
) -> Option<f32> {
    let governing = ahead
        .stops()
        .map(|(distance, stop)| (distance - half_length, (stop.site, stop.approach)))
        .find(|&(distance, line)| {
            distance >= 0.0 || (*held == Some(line) && distance >= -STOP_HOLD_PAST_LINE)
        });
    let Some((distance, line @ (site, approach))) = governing else {
        *held = None;
        return None;
    };
    let light = network.light(site, network.sites()[site].approaches[approach].group);
    let stop = if *held == Some(line) {
        light != TrafficLightState::Green
    } else {
        must_stop(light, speed, distance, full_brake)
    };
    *held = stop.then_some(line);
    stop.then_some(distance)
}

#[cfg(test)]
#[path = "npc_signals_tests.rs"]
mod tests;
