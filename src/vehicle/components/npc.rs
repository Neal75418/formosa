//! NPC 車輛相關組件

use bevy::prelude::*;
use std::sync::Arc;

/// NPC 車輛行為狀態
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum NpcState {
    Cruising,  // 巡航（直走）
    Braking,   // 煞車（前方有障礙）
    Stopped,   // 停止
    Reversing, // 倒車（太近或卡住）
    /// 在停止線前停著或正在停：distance 是這一幀車頭到停止線上游邊的距離（滑過上游邊時是負的）
    WaitingAtLight {
        distance: f32,
    },
}

/// 黃燈、紅燈時對一條停止線的決定
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignalChoice {
    Stop,
    Go,
}

/// 記住的決定：對第 site 個號誌點（`SignalNetwork::sites` 的索引）第 approach 個方向的停止線。
/// 要過的開過這條線之前不改（避障中作廢）、要停的變綠燈之前不改
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SignalDecision {
    pub site: usize,
    pub approach: usize,
    pub choice: SignalChoice,
}

/// NPC 車輛標記組件
#[derive(Component)]
pub struct NpcVehicle {
    pub state: NpcState,
    pub check_timer: Timer,
    pub waypoints: Arc<Vec<Vec3>>, // 預定行駛路線（Arc 共享，避免每次 spawn 複製）
    pub current_wp_index: usize,   // 當前目標點索引
    pub stuck_timer: f32,          // 卡住計時器
    /// 對管著自己的停止線記住的決定；沒有停止線管著、綠燈，或避障中作廢了「要過」時是 None
    pub signal: Option<SignalDecision>,
}

impl Default for NpcVehicle {
    fn default() -> Self {
        Self {
            state: NpcState::Cruising,
            check_timer: Timer::from_seconds(0.2, TimerMode::Repeating),
            waypoints: Arc::new(vec![]),
            current_wp_index: 0,
            stuck_timer: 0.0,
            signal: None,
        }
    }
}
