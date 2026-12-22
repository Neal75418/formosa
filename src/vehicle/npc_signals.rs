//! NPC 車照號誌停：每幀找「前面最近、管著自己的那一條停止線」，照燈號與記住的決定停不停，
//! 要停的照速度曲線停在線前。燈號從 `SignalNetwork` 讀，不看燈頭

use bevy::prelude::*;
use std::f32::consts::FRAC_1_SQRT_2;

use super::vehicle_physics::BRAKE_TO_REVERSE_SPEED;
use super::{
    npc_chassis, NpcDrivingConfig, NpcState, NpcVehicle, SignalChoice, SignalDecision,
    SignalNetwork, TrafficLightState, Vehicle,
};
use crate::world::{SignalSite, STOP_LINE_SETBACK};

/// 照常在停止線前停的減速度（m/s²）：市區平穩煞停的程度，不用車的最大煞車力
pub(super) const SIGNAL_BRAKE_DECEL: f32 = 3.0;

/// 看得到停止線的距離：用 `SIGNAL_BRAKE_DECEL` 從巡航速度停下的距離，再加這麼多（公尺）
pub(super) const STOP_LINE_SIGHT_MARGIN: f32 = 5.0;

/// 車頭方向和停止線的行車方向夾角在 45° 內才算：兩個方向的內積不小於 cos 45°
const STOP_LINE_MIN_ALIGNMENT: f32 = FRAC_1_SQRT_2;

/// 車頭的橫向位置可以落在路的停止線範圍外多遠（公尺）
const STOP_LINE_SPAN_SLACK: f32 = 1.0;

/// 停車時瞄準停止線前多遠（公尺）：車速降到 `BRAKE_TO_REVERSE_SPEED` 放開煞車後還會滑一段
/// （約 16 × 這一幀的秒數，幀率越低滑得越遠），留這段讓車頭停在線前 0～2 m。約 15 fps 以下可能不夠、
/// 滑過上游邊，由 `STOP_HOLD_PAST_LINE` 讓車停在那裡
const STOP_AIM_BEFORE_LINE: f32 = 1.0;

/// 決定要停的那一條停止線，車頭過了上游邊多遠之內仍然管著車（公尺）：到斑馬線的遠端（路口是交會路車行道的路緣）。
/// 幀率低時放開煞車後滑得遠；紅燈亮起時離線剛好停得下、全力煞車，或已經很慢又離線很近，也會滑過上游邊一點。
/// 那條線一不管它，車就照巡航開進路口
const STOP_HOLD_PAST_LINE: f32 = STOP_LINE_SETBACK;

/// 停車時車速比速度曲線低超過這麼多（m/s）才補油門。差不到這麼多就照剛好停在瞄準點的減速度輕輕煞，
/// 不會在曲線上下來回踩油門、煞車
const CATCH_UP_BELOW_CURVE: f32 = 1.0;

/// 管著車的那一條停止線
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct StopLine {
    /// `SignalNetwork::sites` 的索引
    pub site: usize,
    /// 那個號誌點的 `approaches` 的索引
    pub approach: usize,
    /// 車頭到停止線上游邊的距離
    pub distance: f32,
}

/// 巡航速度 cruise_speed（m/s）的車看得到多遠的停止線
pub(super) fn sight_distance(cruise_speed: f32) -> f32 {
    cruise_speed * cruise_speed / (2.0 * SIGNAL_BRAKE_DECEL) + STOP_LINE_SIGHT_MARGIN
}

/// 車頭在 front、朝 forward（單位向量；x 是世界 X、y 是世界 Z）時管著它的停止線：行車方向和車頭夾角在 45° 內、
/// 車頭的橫向位置落在那條路上（同一個號誌點同一軸向的停止線範圍，兩端各放寬 1 m；轉彎甩到對向那一半的車
/// 也算，對向的車由夾角排除）、車頭到上游邊 0～sight 公尺的停止線裡最近的那一條。
/// 開過的停止線（距離是負的）不管它，所以已經在路口裡的車會繼續開出去。例外是 held（決定要停的那一條：
/// 號誌點與方向的索引）：車頭過了上游邊 `STOP_HOLD_PAST_LINE` 之內仍然管著它
pub(super) fn governing_stop_line(
    sites: &[SignalSite],
    front: Vec2,
    forward: Vec2,
    sight: f32,
    held: Option<(usize, usize)>,
) -> Option<StopLine> {
    sites
        .iter()
        .enumerate()
        .flat_map(|(site, signal)| {
            signal
                .approaches
                .iter()
                .enumerate()
                .map(move |(approach, a)| (site, approach, a))
        })
        .filter(|(_, _, a)| forward.dot(a.heading.outward()) >= STOP_LINE_MIN_ALIGNMENT)
        .filter(|&(site, _, a)| sites[site].road_covers(a.heading, front, STOP_LINE_SPAN_SLACK))
        .map(|(site, approach, a)| StopLine {
            site,
            approach,
            distance: a.distance_to_stop(front),
        })
        .filter(|line| {
            let past = if held == Some((line.site, line.approach)) {
                STOP_HOLD_PAST_LINE
            } else {
                0.0
            };
            (-past..=sight).contains(&line.distance)
        })
        .min_by(|a, b| a.distance.total_cmp(&b.distance))
}

/// 車速 speed 的車以 decel 的減速度在 distance 內停得下
fn can_stop(speed: f32, distance: f32, decel: f32) -> bool {
    let speed = speed.max(0.0);
    speed * speed <= 2.0 * decel * distance
}

/// 停不停：綠燈不停，之前的決定也忘掉。黃燈、紅燈照記住的決定；沒有的話黃燈用 `SIGNAL_BRAKE_DECEL`、
/// 紅燈用這台車煞車踩到底的減速度 full_brake，在 distance 內停得下就停、停不下就過
pub(super) fn choose(
    light: TrafficLightState,
    remembered: Option<SignalChoice>,
    speed: f32,
    distance: f32,
    full_brake: f32,
) -> Option<SignalChoice> {
    let decel = match light {
        TrafficLightState::Green => return None,
        TrafficLightState::Yellow => SIGNAL_BRAKE_DECEL,
        TrafficLightState::Red => full_brake,
    };
    Some(remembered.unwrap_or_else(|| {
        if can_stop(speed, distance, decel) {
            SignalChoice::Stop
        } else {
            SignalChoice::Go
        }
    }))
}

/// 照速度曲線停車時這一幀怎麼踩
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum CurveControl {
    /// 車速比曲線低太多：照巡航開過去
    CatchUp,
    /// 煞車踩幾成，油門不踩（0 是兩個都放開）
    Brake(f32),
}

/// 速度曲線是「以 `SIGNAL_BRAKE_DECEL` 減速剛好停在瞄準點（停止線前 `STOP_AIM_BEFORE_LINE`）」該有的車速。
/// 車速 speed 比它低超過 `CATCH_UP_BELOW_CURVE` 才補油門；其餘照剛好停在瞄準點要的減速度給煞車，
/// full_brake 是煞車踩到底的減速度，要的比它大就踩到底，過了瞄準點還在動也踩到底。
/// 車速降到 `BRAKE_TO_REVERSE_SPEED` 就放開，再踩會變成倒車
pub(super) fn follow_stop_curve(speed: f32, distance: f32, full_brake: f32) -> CurveControl {
    let aim = distance - STOP_AIM_BEFORE_LINE;
    let curve = (2.0 * SIGNAL_BRAKE_DECEL * aim.max(0.0)).sqrt();
    if speed < curve - CATCH_UP_BELOW_CURVE {
        return CurveControl::CatchUp;
    }
    if speed <= BRAKE_TO_REVERSE_SPEED {
        return CurveControl::Brake(0.0);
    }
    if aim <= 0.0 {
        return CurveControl::Brake(1.0);
    }
    let needed = speed * speed / (2.0 * aim);
    CurveControl::Brake((needed / full_brake).min(1.0))
}

/// 看號誌。避障中（煞車、停住、倒車）的車不看，記住的「要停」留著、「要過」作廢：「要過」假設車照巡航
/// 在黃燈內過線，被擋下的車不一定過得了，回到巡航時用當下的車速與距離重新判斷。其餘的車找管著自己的停止線，
/// 照燈號與記住的決定停不停：要停的進「等紅燈」（帶這一幀到停止線的距離）、不停的巡航。
/// 決定要停的車滑過停止線一點，那條線照樣管著它（見 `governing_stop_line`）。
/// full_brake 是這台車煞車踩到底的減速度
pub(super) fn heed_signals(
    npc: &mut NpcVehicle,
    transform: &Transform,
    vehicle: &Vehicle,
    full_brake: f32,
    network: &SignalNetwork,
    config: &NpcDrivingConfig,
) {
    if !matches!(
        npc.state,
        NpcState::Cruising | NpcState::WaitingAtLight { .. }
    ) {
        npc.signal = npc.signal.filter(|d| d.choice == SignalChoice::Stop);
        return;
    }
    let forward = transform.forward().as_vec3();
    let forward = Vec2::new(forward.x, forward.z).normalize_or_zero();
    let half_length = npc_chassis(vehicle.vehicle_type).0.z / 2.0;
    let front = Vec2::new(transform.translation.x, transform.translation.z) + forward * half_length;
    let sight = sight_distance(vehicle.max_speed * config.cruising_speed_ratio);
    let held = npc
        .signal
        .filter(|d| d.choice == SignalChoice::Stop)
        .map(|d| (d.site, d.approach));
    let Some(line) = governing_stop_line(network.sites(), front, forward, sight, held) else {
        npc.signal = None;
        npc.state = NpcState::Cruising;
        return;
    };
    let remembered = npc
        .signal
        .filter(|d| d.site == line.site && d.approach == line.approach)
        .map(|d| d.choice);
    let group = network.sites()[line.site].approaches[line.approach].group;
    let choice = choose(
        network.light(line.site, group),
        remembered,
        vehicle.current_speed,
        line.distance,
        full_brake,
    );
    npc.signal = choice.map(|choice| SignalDecision {
        site: line.site,
        approach: line.approach,
        choice,
    });
    npc.state = if choice == Some(SignalChoice::Stop) {
        NpcState::WaitingAtLight {
            distance: line.distance,
        }
    } else {
        NpcState::Cruising
    };
}
