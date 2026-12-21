//! 每日行為系統
//!
//! 定義行人的日常行為類型、興趣點和躲雨行為。

// 功能模組已實現但尚未完全整合到遊戲玩法中
#![allow(dead_code)]

use bevy::prelude::*;

use crate::world::{
    centerline_points, curb_points, nearest_on, segment_rect, MapLayout, RoadKind, RoadSegmentSpec,
};

// ============================================================================
// 日常行為系統
// ============================================================================

/// 行人日常行為組件
#[derive(Component)]
pub struct DailyBehavior {
    /// 當前行為
    pub behavior: BehaviorType,
    /// 行為持續時間
    pub duration: f32,
    /// 行為計時器
    pub timer: f32,
    /// 下一個行為（隨機選擇用）
    pub next_behavior_cooldown: f32,
}

impl Default for DailyBehavior {
    fn default() -> Self {
        Self {
            behavior: BehaviorType::Walking,
            duration: 0.0,
            timer: 0.0,
            next_behavior_cooldown: 5.0,
        }
    }
}

/// 行人行為類型
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum BehaviorType {
    #[default]
    Walking, // 正常行走
    PhoneWatching,  // 看手機（原地站立，偶爾低頭）
    WindowShopping, // 逛櫥窗（緩慢移動，左右看）
    Chatting,       // 聊天（與另一行人面對面站立）
    Resting,        // 休息（靠牆站或坐在長椅上）
    TakingPhoto,    // 拍照（舉起手機拍照動作）
    SeekingShelter, // 躲雨（快速跑向遮蔽處）
}

impl BehaviorType {
    /// 取得行為的典型持續時間範圍（秒）
    pub fn duration_range(&self) -> (f32, f32) {
        match self {
            BehaviorType::Walking => (10.0, 30.0),
            BehaviorType::PhoneWatching => (5.0, 15.0),
            BehaviorType::WindowShopping => (8.0, 20.0),
            BehaviorType::Chatting => (15.0, 45.0),
            BehaviorType::Resting => (20.0, 60.0),
            BehaviorType::TakingPhoto => (3.0, 8.0),
            BehaviorType::SeekingShelter => (30.0, 120.0), // 躲到雨停為止
        }
    }

    /// 行為的行走速度倍率
    pub fn speed_multiplier(&self) -> f32 {
        match self {
            BehaviorType::Walking => 1.0,
            BehaviorType::PhoneWatching
            | BehaviorType::Chatting
            | BehaviorType::Resting
            | BehaviorType::TakingPhoto => 0.0, // 原地不動
            BehaviorType::WindowShopping => 0.3, // 緩慢移動
            BehaviorType::SeekingShelter => 2.0, // 快速奔跑
        }
    }
}

/// 興趣點類型（用於日常行為）
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointOfInterestType {
    ShopWindow, // 商店櫥窗
    Bench,      // 長椅
    PhotoSpot,  // 拍照點
    Crosswalk,  // 斑馬線（等紅燈）
    Shelter,    // 遮蔽處（躲雨用）
}

/// 庇護點位置匹配容差
const SHELTER_POSITION_TOLERANCE: f32 = 2.0;
const SHELTER_POSITION_TOLERANCE_SQ: f32 = SHELTER_POSITION_TOLERANCE * SHELTER_POSITION_TOLERANCE;

/// 興趣點資源
#[derive(Resource, Default)]
pub struct PointsOfInterest {
    pub shop_windows: Vec<Vec3>,
    pub benches: Vec<Vec3>,
    pub photo_spots: Vec<Vec3>,
    pub shelters: Vec<ShelterPoint>,
}

/// 庇護點（躲雨用）
#[derive(Clone, Debug)]
pub struct ShelterPoint {
    /// 庇護點位置
    pub position: Vec3,
    /// 庇護點類型
    pub shelter_type: ShelterType,
    /// 容納人數上限
    pub capacity: usize,
    /// 當前佔用人數
    pub current_occupants: usize,
}

impl ShelterPoint {
    /// 建立新實例
    pub fn new(position: Vec3, shelter_type: ShelterType, capacity: usize) -> Self {
        Self {
            position,
            shelter_type,
            capacity,
            current_occupants: 0,
        }
    }

    /// 是否還有空位
    pub fn has_space(&self) -> bool {
        self.current_occupants < self.capacity
    }
}

/// 庇護點類型
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShelterType {
    Awning,   // 遮雨棚
    BusStop,  // 公車站
    Building, // 建築物入口
    Overpass, // 天橋下
}

/// 興趣點的高度
const POI_Y: f32 = 0.25;
/// 徒步街上相鄰商店櫥窗的間距
const SHOP_WINDOW_SPACING: f32 = 20.0;
/// 徒步街中線上相鄰長椅的間距
const BENCH_SPACING: f32 = 60.0;
/// 拍照點離地標正面的距離
const PHOTO_SPOT_DISTANCE: f32 = 6.0;
/// 躲雨的人離地標門口的距離
const ENTRANCE_DISTANCE: f32 = 1.5;
/// 車行道旁相鄰騎樓、雨遮的間距
const AWNING_SPACING: f32 = 90.0;
/// 公車站所在的路（北側人行道）
const BUS_STOP_STREET: &str = "成都路";
/// 公車站所在的街廓：各在這兩條路的中間
const BUS_STOP_BLOCKS: [(&str, &str); 2] = [("昆明街", "西寧南路"), ("西寧南路", "中華路")];

impl PointsOfInterest {
    /// 西門町的興趣點：位置都從地圖資料推算
    pub fn for_map(layout: &MapLayout) -> Self {
        let ground = |p: Vec2| Vec3::new(p.x, POI_Y, p.y);
        let segments = &layout.segments;
        let is_pedestrian = |seg: &RoadSegmentSpec| seg.kind == RoadKind::Pedestrian;
        // 地標正面外、落在走得到的地方（路面或徒步廣場，退縮地標的前庭也是廣場）的點
        let walkable: Vec<Rect> = segments
            .iter()
            .map(segment_rect)
            .chain(layout.plazas.iter().map(|plaza| plaza.rect))
            .collect();
        let landmark_fronts = |distance: f32| -> Vec<Vec3> {
            layout
                .buildings
                .iter()
                .map(|b| {
                    ground(nearest_on(
                        b.front_point(distance),
                        walkable.iter().copied(),
                        1.0,
                    ))
                })
                .collect()
        };
        // 公車站：成都路北側人行道，兩個街廓的中段
        let bus_stop_z = layout.north_sidewalk_z(BUS_STOP_STREET);
        let bus_stops = BUS_STOP_BLOCKS.map(|(from, to)| {
            let x = f32::midpoint(layout.at(from), layout.at(to));
            ShelterPoint::new(Vec3::new(x, POI_Y, bus_stop_z), ShelterType::BusStop, 6)
        });
        // 車行道旁的騎樓、雨遮
        let awnings = curb_points(segments, |seg| !is_pedestrian(seg), AWNING_SPACING, 1.0)
            .into_iter()
            .map(|point| ShelterPoint::new(ground(point.pos), ShelterType::Awning, 4));
        // 地標門口
        let entrances = landmark_fronts(ENTRANCE_DISTANCE)
            .into_iter()
            .map(|pos| ShelterPoint::new(pos, ShelterType::Building, 4));
        Self {
            // 商店櫥窗：徒步街兩側，貼著立面
            shop_windows: curb_points(segments, is_pedestrian, SHOP_WINDOW_SPACING, 1.0)
                .into_iter()
                .map(|point| ground(point.pos))
                .collect(),
            // 長椅：徒步街中線
            benches: centerline_points(segments, is_pedestrian, BENCH_SPACING)
                .into_iter()
                .map(ground)
                .collect(),
            // 拍照點：地標正面外幾公尺
            photo_spots: landmark_fronts(PHOTO_SPOT_DISTANCE),
            // 庇護點（躲雨用）
            shelters: bus_stops
                .into_iter()
                .chain(awnings)
                .chain(entrances)
                .collect(),
        }
    }

    /// 找到最近的興趣點
    pub fn find_nearest(
        &self,
        pos: Vec3,
        poi_type: PointOfInterestType,
        max_distance: f32,
    ) -> Option<Vec3> {
        match poi_type {
            PointOfInterestType::ShopWindow => {
                self.find_nearest_point(&self.shop_windows, pos, max_distance)
            }
            PointOfInterestType::Bench => self.find_nearest_point(&self.benches, pos, max_distance),
            PointOfInterestType::PhotoSpot => {
                self.find_nearest_point(&self.photo_spots, pos, max_distance)
            }
            PointOfInterestType::Crosswalk => None, // 暫不實作
            PointOfInterestType::Shelter => self.find_nearest_shelter(pos, max_distance),
        }
    }

    /// 找到最近的點位
    #[allow(clippy::unused_self)]
    fn find_nearest_point(&self, points: &[Vec3], pos: Vec3, max_distance: f32) -> Option<Vec3> {
        let max_distance_sq = max_distance * max_distance;
        points
            .iter()
            .map(|p| (*p, p.distance_squared(pos)))
            .filter(|(_, dist_sq)| *dist_sq < max_distance_sq)
            .min_by(|(_, a), (_, b)| a.total_cmp(b))
            .map(|(p, _)| p)
    }

    /// 找到最近且有空位的庇護點
    /// 優化：先計算距離再排序，避免重複計算
    pub fn find_nearest_shelter(&self, pos: Vec3, max_distance: f32) -> Option<Vec3> {
        self.shelters
            .iter()
            .filter(|s| s.has_space())
            .map(|s| (s, s.position.distance_squared(pos)))
            .filter(|(_, dist_sq)| *dist_sq < max_distance * max_distance)
            .min_by(|(_, a), (_, b)| a.total_cmp(b))
            .map(|(s, _)| s.position)
    }

    /// 佔用庇護點
    pub fn occupy_shelter(&mut self, pos: Vec3) -> bool {
        if let Some(shelter) = self.shelters.iter_mut().find(|s| {
            s.position.distance_squared(pos) < SHELTER_POSITION_TOLERANCE_SQ && s.has_space()
        }) {
            shelter.current_occupants += 1;
            true
        } else {
            false
        }
    }

    /// 釋放庇護點
    pub fn release_shelter(&mut self, pos: Vec3) {
        if let Some(shelter) = self
            .shelters
            .iter_mut()
            .find(|s| s.position.distance_squared(pos) < SHELTER_POSITION_TOLERANCE_SQ)
        {
            shelter.current_occupants = shelter.current_occupants.saturating_sub(1);
        }
    }
}

/// 聊天夥伴標記（用於雙人聊天行為）
#[derive(Component)]
pub struct ChattingPartner {
    pub partner_entity: Entity,
}

// ============================================================================
// 躲雨行為組件
// ============================================================================

/// 躲雨狀態組件
/// 追蹤行人是否正在躲雨以及目標庇護點
#[derive(Component)]
pub struct ShelterSeeker {
    /// 目標庇護點位置
    pub target_shelter: Option<Vec3>,
    /// 是否已到達庇護點
    pub is_sheltered: bool,
    /// 躲雨開始時間（用於計算等待時間）
    pub shelter_start_time: f32,
    /// 之前的行為（雨停後恢復）
    pub previous_behavior: BehaviorType,
}

impl Default for ShelterSeeker {
    fn default() -> Self {
        Self {
            target_shelter: None,
            is_sheltered: false,
            shelter_start_time: 0.0,
            previous_behavior: BehaviorType::Walking,
        }
    }
}

impl ShelterSeeker {
    /// 開始尋找庇護
    pub fn start_seeking(&mut self, shelter_pos: Vec3, current_behavior: BehaviorType) {
        self.target_shelter = Some(shelter_pos);
        self.is_sheltered = false;
        self.previous_behavior = current_behavior;
    }

    /// 到達庇護點
    pub fn arrive_at_shelter(&mut self, current_time: f32) {
        self.is_sheltered = true;
        self.shelter_start_time = current_time;
    }

    /// 停止躲雨（雨停了）
    pub fn stop_sheltering(&mut self) {
        self.target_shelter = None;
        self.is_sheltered = false;
    }

    /// 是否正在尋找庇護（移動中）
    pub fn is_seeking(&self) -> bool {
        self.target_shelter.is_some() && !self.is_sheltered
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn set_back_landmarks_have_their_photo_spot_and_entrance_at_the_door() {
        // 紅樓、天后宮、派出所退縮在街廓裡，正面前是前庭（徒步廣場、走得到）：拍照點在正面外 6 m、
        // 躲雨點在門口 1.5 m，不會被拉到 9～17 m 外最近的路面上
        let layout = crate::world::ximending_layout();
        let pois = PointsOfInterest::for_map(&layout);
        let entrances: Vec<Vec3> = pois
            .shelters
            .iter()
            .filter(|s| s.shelter_type == ShelterType::Building)
            .map(|s| s.position)
            .collect();
        assert_eq!(entrances.len(), layout.buildings.len());
        for name in ["西門紅樓", "台北天后宮", "西門町派出所"] {
            let k = layout
                .buildings
                .iter()
                .position(|b| b.name == name)
                .unwrap();
            let at = |distance: f32| {
                let p = layout.buildings[k].front_point(distance);
                Vec3::new(p.x, POI_Y, p.y)
            };
            assert_eq!(pois.photo_spots[k], at(PHOTO_SPOT_DISTANCE), "{name}");
            assert_eq!(entrances[k], at(ENTRANCE_DISTANCE), "{name}");
        }
    }

    // --- BehaviorType ---

    #[test]
    fn behavior_speed_multipliers() {
        assert_eq!(BehaviorType::Walking.speed_multiplier(), 1.0);
        assert_eq!(BehaviorType::PhoneWatching.speed_multiplier(), 0.0);
        assert_eq!(BehaviorType::SeekingShelter.speed_multiplier(), 2.0);
        assert!(BehaviorType::WindowShopping.speed_multiplier() > 0.0);
        assert!(BehaviorType::WindowShopping.speed_multiplier() < 1.0);
    }

    #[test]
    fn behavior_duration_ranges_valid() {
        let behaviors = [
            BehaviorType::Walking,
            BehaviorType::PhoneWatching,
            BehaviorType::Chatting,
            BehaviorType::Resting,
            BehaviorType::TakingPhoto,
            BehaviorType::WindowShopping,
            BehaviorType::SeekingShelter,
        ];
        for b in &behaviors {
            let (min, max) = b.duration_range();
            assert!(min > 0.0, "{b:?} min duration should be > 0");
            assert!(max > min, "{b:?} max should be > min");
        }
    }

    // --- ShelterPoint ---

    #[test]
    fn shelter_has_space_and_occupy() {
        let mut poi = PointsOfInterest::default();
        poi.shelters
            .push(ShelterPoint::new(Vec3::ZERO, ShelterType::Awning, 2));
        assert!(poi.shelters[0].has_space());
        assert!(poi.occupy_shelter(Vec3::ZERO));
        assert!(poi.occupy_shelter(Vec3::ZERO));
        assert!(!poi.shelters[0].has_space()); // 已滿
        poi.release_shelter(Vec3::ZERO);
        assert!(poi.shelters[0].has_space());
    }

    // --- ShelterSeeker ---

    #[test]
    fn shelter_seeker_lifecycle() {
        let mut ss = ShelterSeeker::default();
        assert!(!ss.is_seeking());
        ss.start_seeking(Vec3::new(10.0, 0.0, 10.0), BehaviorType::Walking);
        assert!(ss.is_seeking());
        assert!(!ss.is_sheltered);
        ss.arrive_at_shelter(5.0);
        assert!(!ss.is_seeking());
        assert!(ss.is_sheltered);
        ss.stop_sheltering();
        assert!(!ss.is_sheltered);
        assert!(ss.target_shelter.is_none());
    }

    // --- PointsOfInterest ---

    #[test]
    fn find_nearest_shelter_with_space() {
        let mut poi = PointsOfInterest::default();
        poi.shelters.push(ShelterPoint::new(
            Vec3::new(5.0, 0.0, 0.0),
            ShelterType::BusStop,
            1,
        ));
        poi.shelters.push(ShelterPoint::new(
            Vec3::new(10.0, 0.0, 0.0),
            ShelterType::Awning,
            2,
        ));
        // 佔滿第一個
        poi.occupy_shelter(Vec3::new(5.0, 0.0, 0.0));
        // 應該找到第二個
        let nearest = poi.find_nearest_shelter(Vec3::ZERO, 20.0);
        assert!(nearest.is_some());
        assert!((nearest.unwrap().x - 10.0).abs() < f32::EPSILON);
    }
}
