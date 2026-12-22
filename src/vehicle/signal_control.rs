//! 號誌控制器：每個號誌點一個，管自己的兩組燈。控制器只記「這一輪進行到第幾秒」，
//! 燈號由它查表算出來；燈頭與車都從控制器讀燈號，燈頭自己不計時

use bevy::prelude::*;
use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};

use super::TrafficLightState;
use crate::world::{SignalKind, SignalSite};

/// 路口每一組的綠燈
pub const JUNCTION_GREEN: f32 = 8.0;

/// 行人穿越號誌的車綠燈：還沒有行人照號誌走，行人那一組只是讓車停下來，所以車這一組給長一點
pub const CROSSING_CAR_GREEN: f32 = 16.0;

/// 行人穿越號誌的行人綠燈
pub const CROSSING_PEDESTRIAN_GREEN: f32 = 8.0;

/// 黃燈：《道路交通標誌標線號誌設置規則》第 231 條，速限每小時 50 km 以下 3 秒
pub const YELLOW: f32 = 3.0;

/// 一輪裡的一段：這一組綠燈多久、黃燈多久，之後全紅多久（全紅時兩組都是紅燈）
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Phase {
    pub group: usize,
    pub green: f32,
    pub yellow: f32,
    pub all_red: f32,
}

impl Phase {
    fn length(&self) -> f32 {
        self.green + self.yellow + self.all_red
    }
}

/// 一個號誌點的控制器：一輪依序是第 0 組、第 1 組各一段
#[derive(Debug, Clone, PartialEq)]
pub struct SignalController {
    phases: [Phase; 2],
    /// 這一輪進行到第幾秒，在 [0, 一輪) 之間
    elapsed: f32,
}

impl SignalController {
    /// 號誌點的控制器，從一輪的第 start 秒開始。路口是南北、東西兩組各綠、黃、全紅；
    /// 行人穿越是車綠、黃、全紅，行人綠、全紅（行人沒有黃燈）
    pub fn new(kind: SignalKind, all_red: [f32; 2], start: f32) -> Self {
        let phases = match kind {
            SignalKind::Junction => [
                Phase {
                    group: 0,
                    green: JUNCTION_GREEN,
                    yellow: YELLOW,
                    all_red: all_red[0],
                },
                Phase {
                    group: 1,
                    green: JUNCTION_GREEN,
                    yellow: YELLOW,
                    all_red: all_red[1],
                },
            ],
            SignalKind::Crossing | SignalKind::Midblock => [
                Phase {
                    group: 0,
                    green: CROSSING_CAR_GREEN,
                    yellow: YELLOW,
                    all_red: all_red[0],
                },
                Phase {
                    group: 1,
                    green: CROSSING_PEDESTRIAN_GREEN,
                    yellow: 0.0,
                    all_red: all_red[1],
                },
            ],
        };
        let mut controller = Self {
            phases,
            elapsed: 0.0,
        };
        controller.advance(start);
        controller
    }

    /// 一輪多久
    pub fn cycle(&self) -> f32 {
        self.phases.iter().map(Phase::length).sum()
    }

    /// 往前走 dt 秒：超過一輪就減掉整輪，多出來的時間留著，不會掉
    pub fn advance(&mut self, dt: f32) {
        self.elapsed = (self.elapsed + dt).rem_euclid(self.cycle());
    }

    /// 第 group 組現在的燈號
    pub fn light(&self, group: usize) -> TrafficLightState {
        let mut start = 0.0;
        for phase in &self.phases {
            let into = self.elapsed - start;
            if phase.group == group {
                if (0.0..phase.green).contains(&into) {
                    return TrafficLightState::Green;
                }
                if (phase.green..phase.green + phase.yellow).contains(&into) {
                    return TrafficLightState::Yellow;
                }
            }
            start += phase.length();
        }
        TrafficLightState::Red
    }
}

/// 號誌起始相位的種子：每個控制器開場時在一輪裡挑哪一秒開始，由它決定。
/// 遊戲每次啟動給一個隨機的；測試與量測給固定的，結果可以重現。
/// 不給預設值：生成號誌的 app 沒放種子時啟動就會報錯，不會默默每次不一樣
#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq)]
pub struct SignalSeed(pub u64);

/// 全圖的號誌：每個號誌點的幾何與它的控制器，索引相同
#[derive(Resource, Debug, Clone, PartialEq)]
pub struct SignalNetwork {
    sites: Vec<SignalSite>,
    controllers: Vec<SignalController>,
}

impl SignalNetwork {
    /// 每個號誌點一個控制器，起始的那一秒由 seed 決定
    pub fn new(sites: Vec<SignalSite>, seed: u64) -> Self {
        let mut rng = StdRng::seed_from_u64(seed);
        let controllers = sites
            .iter()
            .map(|site| {
                let cycle = SignalController::new(site.kind, site.all_red, 0.0).cycle();
                SignalController::new(site.kind, site.all_red, rng.random_range(0.0..cycle))
            })
            .collect();
        Self { sites, controllers }
    }

    /// 每個號誌點的幾何（索引同控制器）
    pub fn sites(&self) -> &[SignalSite] {
        &self.sites
    }

    /// 第 site 個號誌點第 group 組現在的燈號
    pub fn light(&self, site: usize, group: usize) -> TrafficLightState {
        self.controllers[site].light(group)
    }

    /// 每個控制器往前走 dt 秒
    pub fn advance(&mut self, dt: f32) {
        for controller in &mut self.controllers {
            controller.advance(dt);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use TrafficLightState::{Green, Red, Yellow};

    /// 從第 t 秒開始的控制器兩組的燈號
    fn lights_at(kind: SignalKind, all_red: [f32; 2], t: f32) -> [TrafficLightState; 2] {
        let controller = SignalController::new(kind, all_red, t);
        [controller.light(0), controller.light(1)]
    }

    #[test]
    fn junction_runs_green_yellow_all_red_for_each_group_in_turn() {
        // 全紅 1.5、2：一輪 8 + 3 + 1.5 + 8 + 3 + 2 = 25.5
        let all_red = [1.5, 2.0];
        let at = |t| lights_at(SignalKind::Junction, all_red, t);
        assert_eq!(
            SignalController::new(SignalKind::Junction, all_red, 0.0).cycle(),
            25.5
        );
        assert_eq!(at(0.0), [Green, Red]);
        assert_eq!(at(7.99), [Green, Red]);
        assert_eq!(at(8.0), [Yellow, Red]);
        assert_eq!(at(10.99), [Yellow, Red]);
        assert_eq!(at(11.0), [Red, Red]);
        assert_eq!(at(12.49), [Red, Red]);
        assert_eq!(at(12.5), [Red, Green]);
        assert_eq!(at(20.49), [Red, Green]);
        assert_eq!(at(20.5), [Red, Yellow]);
        assert_eq!(at(23.49), [Red, Yellow]);
        assert_eq!(at(23.5), [Red, Red]);
        assert_eq!(at(25.49), [Red, Red]);
        // 一輪的尾巴接回開頭
        assert_eq!(at(25.5), [Green, Red]);
    }

    #[test]
    fn crossing_gives_cars_sixteen_seconds_and_pedestrians_eight_without_yellow() {
        // 全紅 2.5、1：一輪 16 + 3 + 2.5 + 8 + 1 = 30.5
        for kind in [SignalKind::Crossing, SignalKind::Midblock] {
            let all_red = [2.5, 1.0];
            let at = |t| lights_at(kind, all_red, t);
            assert_eq!(SignalController::new(kind, all_red, 0.0).cycle(), 30.5);
            assert_eq!(at(0.0), [Green, Red]);
            assert_eq!(at(15.99), [Green, Red]);
            assert_eq!(at(16.0), [Yellow, Red]);
            assert_eq!(at(18.99), [Yellow, Red]);
            assert_eq!(at(19.0), [Red, Red]);
            assert_eq!(at(21.49), [Red, Red]);
            assert_eq!(at(21.5), [Red, Green]);
            assert_eq!(at(29.49), [Red, Green]);
            assert_eq!(at(29.5), [Red, Red]);
            assert_eq!(at(30.49), [Red, Red]);
            assert_eq!(at(30.5), [Green, Red]);
        }
    }

    #[test]
    fn controller_keeps_the_time_left_over_when_it_wraps() {
        // 每步剛好是二進位表示得了的 1/8 秒：小步走 2000 次和一步走 250 秒完全一樣
        let mut small = SignalController::new(SignalKind::Junction, [1.5, 2.0], 0.0);
        for _ in 0..2000 {
            small.advance(0.125);
        }
        let big = SignalController::new(SignalKind::Junction, [1.5, 2.0], 250.0);
        assert_eq!(small.elapsed, big.elapsed);
        assert_eq!(big.elapsed, 250.0 - 9.0 * 25.5);
        // 每幀 1/60 秒跑 10000 幀（166.7 秒，換燈 26 次）：只差浮點誤差。
        // 換燈時丟掉那一幀多出來的時間的話，會差到十分之一秒以上
        let mut frames = SignalController::new(SignalKind::Crossing, [2.5, 1.0], 0.0);
        for _ in 0..10_000 {
            frames.advance(1.0 / 60.0);
        }
        let want = (10_000.0_f32 / 60.0).rem_euclid(30.5);
        assert!((frames.elapsed - want).abs() < 1e-2, "{}", frames.elapsed);
    }

    fn site(kind: SignalKind, all_red: [f32; 2]) -> SignalSite {
        SignalSite {
            kind,
            center: Vec2::ZERO,
            all_red,
            approaches: Vec::new(),
            zebras: Vec::new(),
            gaps: Vec::new(),
        }
    }

    #[test]
    fn network_starts_every_controller_somewhere_in_its_cycle_decided_by_the_seed() {
        // 20 個一模一樣的路口（一輪 25.5 秒）：起點要各自不同，全圖才不會同一個相位
        let sites = vec![site(SignalKind::Junction, [1.5, 2.0]); 20];
        let starts = |seed| -> Vec<f32> {
            SignalNetwork::new(sites.clone(), seed)
                .controllers
                .iter()
                .map(|c| c.elapsed)
                .collect()
        };
        // 同一個種子結果一樣；不同的種子不一樣
        assert_eq!(starts(7), starts(7));
        assert_ne!(starts(7), starts(8));
        // 每個起點都在一輪裡；最早和最晚的差超過半輪（不是全部擠在一起）
        let mut mine = starts(7);
        assert!(mine.iter().all(|s| (0.0..25.5).contains(s)), "{mine:?}");
        // 各自不同
        mine.sort_by(f32::total_cmp);
        assert!(mine.windows(2).all(|w| w[0] < w[1]), "{mine:?}");
        let earliest = mine.iter().copied().fold(f32::INFINITY, f32::min);
        let latest = mine.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        assert!(latest - earliest > 25.5 / 2.0, "{mine:?}");
    }

    #[test]
    fn network_advances_every_controller_and_reads_each_group() {
        let mut network = SignalNetwork::new(
            vec![
                site(SignalKind::Junction, [1.5, 2.0]),
                site(SignalKind::Crossing, [2.5, 1.0]),
            ],
            1,
        );
        let before: Vec<f32> = (0..2).map(|i| network.controllers[i].elapsed).collect();
        network.advance(1.0);
        for (i, was) in before.into_iter().enumerate() {
            let controller = &network.controllers[i];
            assert_eq!(
                controller.elapsed,
                (was + 1.0).rem_euclid(controller.cycle())
            );
            for group in 0..2 {
                assert_eq!(network.light(i, group), controller.light(group));
            }
        }
    }
}
