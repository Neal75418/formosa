//! NPC 車的車速與方向：每一個要減速的理由都寫成「在前方多遠的地方，車速不能超過多少」，
//! 取最嚴的加減速；方向照參考線的曲率打，偏了再修回來。平面的橫向與轉向都以右邊為正

use bevy::prelude::*;

use crate::world::PathPoint;

/// 一般煞車的減速度（m/s²）：市區平穩煞停的程度，不用車的最大煞車力
pub(super) const COMFORT_BRAKE: f32 = 3.0;

/// 一般起步的加速度（m/s²）
pub(super) const COMFORT_ACCEL: f32 = 2.5;

/// 過彎的橫向加速度最多這麼大（m/s²，再乘上抓地力）
const CORNERING: f32 = 4.0;

/// 過彎最多用到轉向能力的幾成，留一點修正偏差
const TURN_RESERVE: f32 = 0.7;

/// 偏離參考線時，朝參考線前方這麼遠的地方修回去（公尺）
const LATERAL_REACH: f32 = 3.0;

/// 朝向的偏差每走一公尺修掉幾成
const HEADING_GAIN: f32 = 1.0;

/// 最小迴轉半徑（公尺）：車速低時也不會原地轉
pub(super) const MIN_TURN_CIRCLE: f32 = 1.2;

/// 前方的一個限制：再走 distance 公尺的地方，車速不能超過 speed；reaction 是要留的反應時間（秒）
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Limit {
    pub distance: f32,
    pub speed: f32,
    pub reaction: f32,
}

impl Limit {
    /// 這一幀（dt 秒）最多可以開多快：留了反應時間之後，用 `COMFORT_BRAKE` 剛好在那裡降到 speed。
    /// 已經到了（distance 不大於 0）就是 speed。
    /// 車一幀一幀走，每一幀都先用這個車速走完 dt 秒才再降，比連續減速多走半幀的距離：反應時間多算半幀，
    /// 照這個上限減速時才剛好是 `COMFORT_BRAKE`，不會幀率越低煞得越重
    pub fn allowed(&self, dt: f32) -> f32 {
        if self.distance <= 0.0 {
            return self.speed;
        }
        let lag = COMFORT_BRAKE * (self.reaction + dt / 2.0);
        let squared = lag * lag + self.speed * self.speed + 2.0 * COMFORT_BRAKE * self.distance;
        (squared.sqrt() - lag).max(0.0)
    }

    /// 車速 speed 的車這一幀（dt 秒）的加速度：沒超過就跟著上限走，超過就用剛好在那裡降到限制的減速度，
    /// 最多煞到底（full_brake），也不會在這一幀降到比限制還慢
    pub fn accel(&self, speed: f32, full_brake: f32, dt: f32) -> f32 {
        let allowed = self.allowed(dt);
        if speed <= allowed {
            return ((allowed - speed) / dt).min(COMFORT_ACCEL);
        }
        let hardest = full_brake.min((speed - self.speed).max(0.0) / dt);
        if self.distance <= 0.0 {
            return -hardest;
        }
        let excess = speed - self.speed;
        let needed = excess * (speed + self.speed) / (2.0 * self.distance + excess * dt);
        -needed.clamp(0.0, hardest)
    }
}

/// 半徑 radius 的彎開多快：抓地力與轉向能力（max_yaw_rate：車速 → 最大角速度，車越快越小）都夠
pub(super) fn cornering_speed(
    radius: f32,
    traction: f32,
    max_yaw_rate: impl Fn(f32) -> f32,
) -> f32 {
    let grip = (CORNERING * traction * radius).sqrt();
    grip.min(TURN_RESERVE * max_yaw_rate(grip) * radius)
}

/// 車速 speed 時，不用先減速就轉得過去的最小半徑（`cornering_speed` 反過來）
pub(super) fn tightest_radius(speed: f32, traction: f32, max_yaw_rate: impl Fn(f32) -> f32) -> f32 {
    let grip = speed * speed / (CORNERING * traction);
    grip.max(speed / (TURN_RESERVE * max_yaw_rate(speed)))
}

/// 這一幀的轉向角速度（rad/s，往右是正的）：參考線在 on 那一點、車偏在它右邊 lateral 公尺、朝 heading
pub(super) fn yaw_rate(
    on: PathPoint,
    lateral: f32,
    heading: Vec2,
    speed: f32,
    max_yaw_rate: f32,
) -> f32 {
    let error = on.heading.perp_dot(heading).atan2(on.heading.dot(heading));
    let aim = -(lateral / LATERAL_REACH).atan();
    let tightest = 1.0 / MIN_TURN_CIRCLE;
    let curvature = (on.curvature + (aim - error) * HEADING_GAIN).clamp(-tightest, tightest);
    (curvature * speed).clamp(-max_yaw_rate, max_yaw_rate)
}

#[cfg(test)]
#[path = "npc_control_tests.rs"]
mod tests;
