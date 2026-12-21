//! 西門町街道上的東西放哪裡：路燈、垃圾桶、販賣機、看板、招牌、路邊的車
//!
//! 都用 `placement` 的規則從地圖資料推算，不存座標

use bevy::prelude::*;

use super::file::RoadKind;
use super::geometry::zebra_crossings;
use super::layout::{MapLayout, PlacedBuilding};
use super::placement::{curb_points, curb_points_by, CurbPoint};
use crate::world::constants::{PAVING_LIFT, PUDDLE_THICKNESS, PUDDLE_TOP, ROAD_Y};

/// 路燈：每側每隔這麼遠一盞（兩側錯開，沿街看是每半個間距一盞）
const LAMPPOST_SPACING: f32 = 50.0;
/// 路燈離建築立面的距離
const LAMPPOST_INSET: f32 = 1.0;
/// 垃圾桶只放徒步街，而且放得很疏（台灣街頭的公共垃圾桶本來就少）
const TRASH_CAN_SPACING: f32 = 80.0;
/// 垃圾桶離建築立面的距離
const TRASH_CAN_INSET: f32 = 0.8;
/// 自動販賣機只放徒步街，貼著立面
const VENDING_MACHINE_SPACING: f32 = 120.0;
/// 自動販賣機離建築立面的距離
const VENDING_MACHINE_INSET: f32 = 0.6;

/// 掛電影看板的那棟影城
const BILLBOARD_BUILDING: &str = "in87 影城";
/// 看板中心離地的高度
const BILLBOARD_Y: f32 = 8.0;
/// 相鄰看板中心的間距（看板寬 4 m）
const BILLBOARD_GAP: f32 = 5.0;
/// 看板離牆面的距離
const BILLBOARD_WALL_GAP: f32 = 0.2;
/// 塗鴉牆所在的公園
const GRAFFITI_PARK: &str = "電影公園";
/// 塗鴉牆中心離地的高度
const GRAFFITI_WALL_Y: f32 = 2.5;
/// 塗鴉牆離公園邊緣的距離
const GRAFFITI_WALL_INSET: f32 = 0.5;

/// 招牌中心的高度佔正面整面牆高度的比例
const NEON_SIGN_HEIGHT_RATIO: f32 = 0.7;
/// 招牌背面離牆面的距離
const NEON_SIGN_WALL_GAP: f32 = 0.1;

/// 出生點旁那台機車相對出生點的位置 (x, z)：峨嵋街徒步區上
const PARKED_SCOOTER_OFFSET: Vec2 = Vec2::new(7.0, 2.0);
/// 出生點旁那台汽車相對出生點的位置 (x, z)：漢中街徒步區上
const PARKED_CAR_OFFSET: Vec2 = Vec2::new(-8.0, -10.0);

/// 斑馬線 (中心, 長度, 是否東西向)：每個號誌路口有路的那幾邊各一條，高度 y
pub fn zebra_crossing_placements(layout: &MapLayout, y: f32) -> Vec<(Vec3, f32, bool)> {
    layout
        .signals
        .iter()
        .flat_map(|junction| zebra_crossings(junction, y))
        .collect()
}

/// 路燈的位置：每一段路的兩側
pub fn lamppost_points(layout: &MapLayout) -> Vec<CurbPoint> {
    curb_points(&layout.segments, |_| true, LAMPPOST_SPACING, LAMPPOST_INSET)
}

/// 垃圾桶的位置：徒步街的兩側
pub fn trash_can_points(layout: &MapLayout) -> Vec<CurbPoint> {
    curb_points(
        &layout.segments,
        |seg| seg.kind == RoadKind::Pedestrian,
        TRASH_CAN_SPACING,
        TRASH_CAN_INSET,
    )
}

/// 自動販賣機的位置：徒步街的兩側，正面朝路中間
pub fn vending_machine_points(layout: &MapLayout) -> Vec<CurbPoint> {
    curb_points(
        &layout.segments,
        |seg| seg.kind == RoadKind::Pedestrian,
        VENDING_MACHINE_SPACING,
        VENDING_MACHINE_INSET,
    )
}

/// 電影看板的位置與朝向（繞 Y 軸的角度）：並排掛在影城正面
pub fn billboard_placements(layout: &MapLayout) -> Vec<(Vec3, f32)> {
    let cinema = layout.building(BILLBOARD_BUILDING);
    let outward = cinema.facing.outward();
    // 沿著牆面的方向
    let along = Vec2::new(-outward.y, outward.x);
    let center = cinema.front_point(BILLBOARD_WALL_GAP);
    [-1.0, 0.0, 1.0]
        .into_iter()
        .map(|k: f32| {
            let p = center + along * (k * BILLBOARD_GAP);
            (Vec3::new(p.x, BILLBOARD_Y, p.y), cinema.facing.yaw())
        })
        .collect()
}

/// 塗鴉牆的位置：電影公園北緣內側，牆面朝南對著公園
pub fn graffiti_wall_position(layout: &MapLayout) -> Vec3 {
    let park = layout.footprint(GRAFFITI_PARK);
    Vec3::new(
        park.center().x,
        GRAFFITI_WALL_Y,
        park.min.y + GRAFFITI_WALL_INSET,
    )
}

/// 一塊招牌掛在建築正面的位置與朝向（繞 Y 軸的角度）；size 是招牌的 (寬, 高, 厚)。
/// wall_height 是正面整面都有牆的高度（離地）：上半部縮進去的造型只有下段是整面的牆，
/// 招牌照它定高度，才不會懸在縮進去的那段前面
pub fn neon_sign_placement(building: &PlacedBuilding, wall_height: f32, size: Vec3) -> (Vec3, f32) {
    let on_wall = building.front_point(NEON_SIGN_WALL_GAP + size.z / 2.0);
    (
        Vec3::new(on_wall.x, wall_height * NEON_SIGN_HEIGHT_RATIO, on_wall.y),
        building.facing.yaw(),
    )
}

/// 出生點旁那台機車的位置（地面）
pub fn parked_scooter_position(layout: &MapLayout) -> Vec3 {
    let p = layout.spawn + PARKED_SCOOTER_OFFSET;
    Vec3::new(p.x, 0.0, p.y)
}

/// 出生點旁那台汽車的位置（地面）
pub fn parked_car_position(layout: &MapLayout) -> Vec3 {
    let p = layout.spawn + PARKED_CAR_OFFSET;
    Vec3::new(p.x, 0.0, p.y)
}

/// 有櫥窗玻璃的商業地標
const SHOP_GLASS_BUILDINGS: [&str; 4] = ["萬年大樓", "成品生活", "獅子林大樓", "in87 影城"];
/// 櫥窗玻璃中心離地的高度
const SHOP_GLASS_Y: f32 = 2.5;
/// 櫥窗玻璃離牆面的距離
const SHOP_GLASS_WALL_GAP: f32 = 0.15;
/// 櫥窗玻璃中心離正面牆角的距離（正面中央留給門、看板）
const SHOP_GLASS_FROM_CORNER: f32 = 4.0;

/// 警局：被逮捕後在它門口釋放
const POLICE_STATION: &str = "西門町派出所";
/// 釋放點離警局正面的距離
const POLICE_RELEASE_DISTANCE: f32 = 3.0;

/// 相鄰積水的間距
const PUDDLE_SPACING: f32 = 45.0;
/// 車行道的積水離人行道外緣的距離（水積在路緣）
const PUDDLE_FROM_CURB: f32 = 1.5;
/// 徒步街的積水離建築立面的距離
const PUDDLE_PEDESTRIAN_INSET: f32 = 2.0;
/// 積水中心比路面高出的距離
const PUDDLE_LIFT: f32 = PUDDLE_TOP - PUDDLE_THICKNESS / 2.0;

/// 可破壞的櫥窗玻璃：商業地標正面靠牆角那一段，回傳 (中心位置, 繞 Y 軸的角度)
pub fn shop_glass_placements(layout: &MapLayout) -> Vec<(Vec3, f32)> {
    SHOP_GLASS_BUILDINGS
        .iter()
        .map(|name| {
            let building = layout.building(name);
            let outward = building.facing.outward();
            let along = Vec2::new(-outward.y, outward.x);
            let half = (building.rect().half_size() * along).length();
            let p =
                building.front_point(SHOP_GLASS_WALL_GAP) - along * (half - SHOP_GLASS_FROM_CORNER);
            (Vec3::new(p.x, SHOP_GLASS_Y, p.y), building.facing.yaw())
        })
        .collect()
}

/// 建築背面牆外 distance 公尺的地面點，再沿牆方向移 along 公尺：後巷堆雜物的位置
pub fn back_alley_point(layout: &MapLayout, building: &str, distance: f32, along: f32) -> Vec3 {
    let building = layout.building(building);
    let outward = building.facing.outward();
    let p = building.front_point(-distance) + Vec2::new(-outward.y, outward.x) * along;
    Vec3::new(p.x, 0.0, p.y)
}

/// 被逮捕後的釋放點（地面）：警局正面外
pub fn police_release_position(layout: &MapLayout) -> Vec3 {
    let p = layout
        .building(POLICE_STATION)
        .front_point(POLICE_RELEASE_DISTANCE);
    Vec3::new(p.x, 0.0, p.y)
}

/// 下雨時積水的位置：車行道積在最外面那塊車行道的路緣、徒步街積在鋪面上，高度貼著各自的路面
pub fn puddle_positions(layout: &MapLayout) -> Vec<Vec3> {
    let on_asphalt = curb_points_by(
        &layout.segments,
        |seg| seg.kind == RoadKind::Asphalt,
        PUDDLE_SPACING,
        |i, side| {
            let seg = &layout.segments[i];
            // SAFETY: 只走車行段，讀檔檢查保證車行段的斷面有車行道
            let (lo, hi) = layout.sections[i]
                .carriageway_span()
                .expect("車行段一定有車行道");
            let from_facade = if side < 0.0 {
                lo - (seg.at - seg.width / 2.0)
            } else {
                seg.at + seg.width / 2.0 - hi
            };
            from_facade + PUDDLE_FROM_CURB
        },
    )
    .into_iter()
    .map(|point| Vec3::new(point.pos.x, ROAD_Y + PUDDLE_LIFT, point.pos.y));
    let on_paving = curb_points(
        &layout.segments,
        |seg| seg.kind == RoadKind::Pedestrian,
        PUDDLE_SPACING,
        PUDDLE_PEDESTRIAN_INSET,
    )
    .into_iter()
    .map(|point| Vec3::new(point.pos.x, ROAD_Y + PAVING_LIFT + PUDDLE_LIFT, point.pos.y));
    on_asphalt.chain(on_paving).collect()
}
