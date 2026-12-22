//! 地圖資料檔（RON）的格式：只存「決定」，能推算的交給 `layout`
//!
//! 分成兩個檔案：
//! - `ximending_osm.ron`（[`OsmFile`]）：OpenStreetMap 衍生的幾何資料，由 `tools/map/ximending_osm.py` 產生，
//!   依 ODbL 提供，所以和自創內容分開存
//! - `ximending.ron`（[`MapFile`]）：自創內容（出生點、路的斷面、NPC 車路線、地標在遊戲裡的名稱）
//!
//! 每個格式型別都加 `deny_unknown_fields`：多寫或拼錯的欄位要在讀檔時報錯，不能默默忽略

use serde::Deserialize;

use super::lanes::Turn;
use super::placement::Side;

/// OpenStreetMap 衍生的幾何資料
#[derive(Deserialize, Debug, Clone)]
#[serde(deny_unknown_fields)]
pub struct OsmFile {
    /// 可活動範圍
    pub bounds: RectSpec,
    /// 路網：每一段路（同一條路可以分好幾段），順序就是生成順序
    pub roads: Vec<RoadSegmentSpec>,
    /// 有號誌的路口：兩條路名（一南北、一東西，順序不拘）
    pub signal_junctions: Vec<(String, String)>,
    /// 行人穿越號誌（車行道×徒步街）：兩條路名（一南北、一東西，順序不拘）
    pub crossing_signals: Vec<(String, String)>,
    /// 路段中間的行人穿越號誌
    pub midblock_signals: Vec<MidblockSignalSpec>,
    /// 地標的輪廓
    pub landmarks: Vec<FootprintSpec>,
    /// 邊界內每一個建築輪廓（地標的也在裡面）
    pub buildings: Vec<OutlineSpec>,
    /// 徒步廣場
    pub plazas: Vec<PlazaSpec>,
}

/// 自創內容
#[derive(Deserialize, Debug, Clone)]
#[serde(deny_unknown_fields)]
pub struct MapFile {
    /// 玩家出生點 (x, z)
    pub spawn: (f32, f32),
    /// 路的斷面：每條有車行段的路一筆
    pub sections: Vec<SectionSpec>,
    /// NPC 車路線
    pub npc_routes: Vec<RouteSpec>,
    /// 要蓋出來的地標，順序就是生成順序
    pub landmarks: Vec<LandmarkSpec>,
}

/// XZ 平面上的矩形
#[derive(Deserialize, Debug, Clone, Copy, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct RectSpec {
    pub min_x: f32,
    pub max_x: f32,
    pub min_z: f32,
    pub max_z: f32,
}

/// 道路方向
#[derive(Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub enum RoadAxis {
    /// 南北向：位置是 X，起訖是 Z
    NorthSouth,
    /// 東西向：位置是 Z，起訖是 X
    EastWest,
}

/// 路面種類
#[derive(Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub enum RoadKind {
    /// 柏油車行道（兩側有人行道、中央雙黃線）
    Asphalt,
    /// 徒步區鋪面
    Pedestrian,
}

/// 單行的方向
#[derive(Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub enum OneWay {
    /// 往沿路座標變大的方向：南北向往南（+Z）、東西向往東（+X）
    Increasing,
    /// 往沿路座標變小的方向：南北向往北、東西向往西
    Decreasing,
}

/// 一段路：`at` 是中線位置，`from`／`to` 是沿路方向的起訖；`width` 是兩側建築立面之間的距離
#[derive(Deserialize, Debug, Clone, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct RoadSegmentSpec {
    pub street: String,
    pub axis: RoadAxis,
    pub at: f32,
    pub width: f32,
    pub from: f32,
    pub to: f32,
    pub kind: RoadKind,
    /// 單行的方向；不寫是雙向。徒步街不能寫
    #[serde(default)]
    pub oneway: Option<OneWay>,
}

/// 一條路的斷面：一般的路只給人行道寬（`sidewalk`，車行道是路寬扣掉兩側人行道），
/// 有分隔島的路由西到東（南北向）或由北到南（東西向）逐條給（`bands`），兩者擇一
#[derive(Deserialize, Debug, Clone, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct SectionSpec {
    pub street: String,
    #[serde(default)]
    pub sidewalk: Option<f32>,
    #[serde(default)]
    pub bands: Option<Vec<BandSpec>>,
}

/// 逐條給的斷面上的一條
#[derive(Deserialize, Debug, Clone, Copy, PartialEq)]
pub enum BandSpec {
    /// 人行道（寬度）
    Sidewalk(f32),
    /// 車行道（寬度, 車道數）
    Carriageway(f32, u32),
    /// 分隔島（寬度）
    Island(f32),
}

/// 路段中間的行人穿越號誌：路名與沿路座標（南北向是 Z、東西向是 X），是斑馬線的中心
#[derive(Deserialize, Debug, Clone, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct MidblockSignalSpec {
    pub street: String,
    pub at: f32,
}

/// 地標的輪廓：外接矩形與 OpenStreetMap 標的樓層數（沒標是 `None`）
#[derive(Deserialize, Debug, Clone, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct FootprintSpec {
    pub name: String,
    pub rect: RectSpec,
    pub levels: Option<u32>,
}

/// 一個建築輪廓：OpenStreetMap 的編號（way 是 `w…`、relation 是 `r…`；一個 relation 有好幾個外環時
/// 編號會重複）、外接矩形、標的樓層數（沒標是 `None`）
#[derive(Deserialize, Debug, Clone, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct OutlineSpec {
    pub id: String,
    pub rect: RectSpec,
    pub levels: Option<u32>,
}

/// 一塊徒步廣場：OpenStreetMap 的 way 編號（漢中街斜段是「漢中街斜段」，沿廣場的街屋編號用它）、
/// 名稱（只給人看，沒有是 `None`）、組成它的矩形（OSM 的多邊形取外接矩形；斜段是一階一階的一串）
#[derive(Deserialize, Debug, Clone, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct PlazaSpec {
    pub id: String,
    pub name: Option<String>,
    pub rects: Vec<RectSpec>,
}

/// 一棟要蓋出來的地標：用哪個輪廓、遊戲裡叫什麼
#[derive(Deserialize, Debug, Clone, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct LandmarkSpec {
    /// 輪廓的名稱（`OsmFile::landmarks` 裡的 `name`）
    pub footprint: String,
    /// 遊戲裡的名稱
    pub name: String,
    /// 樓層數：輪廓沒標樓層時才給；有標的不能再給，免得兩份不一致
    #[serde(default)]
    pub floors: Option<u32>,
    /// 正面朝哪一面：不給就取臨街的那一面；退縮在街廓裡、離路遠的地標要自己指定
    #[serde(default)]
    pub facing: Option<Side>,
}

/// 一條 NPC 車路線：從一條路往一個方向出發，依序在哪個路口往哪轉，最後要繞回起點
#[derive(Deserialize, Debug, Clone, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct RouteSpec {
    pub name: String,
    pub start: RouteStart,
    pub turns: Vec<TurnSpec>,
}

/// 路線的起點：開往第一個轉彎路口的那一截
#[derive(Deserialize, Debug, Clone, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct RouteStart {
    pub street: String,
    pub heading: Side,
}

/// 在和 `at` 這條路的路口做 `turn`；中間經過的路口直行
#[derive(Deserialize, Debug, Clone, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct TurnSpec {
    pub at: String,
    pub turn: Turn,
}
