//! 地圖資料：讀 `assets/levels/` 的兩個資料檔（只存「決定」），解析成系統直接取用的 `MapLayout`
//!
//! - `file`：資料檔格式（OpenStreetMap 衍生的幾何資料、自創內容各一份）
//! - `layout`：解析、查詢
//! - `checks`：讀檔檢查（邊界、出生點、路段、輪廓、廣場）
//! - `routes`：NPC 車路線
//! - `geometry`：從邊界與路網推算位置的規則
//! - `placement`：沿路排點、判斷建築正面的規則
//! - `blocks`：一般建築怎麼擺（有輪廓的當錨點、其餘臨街面用街屋補滿）
//! - `arcades`：一般建築的騎樓（走道、一樓、柱子、地磚各在哪裡）
//! - `plazas`：徒步廣場怎麼排（裁掉路與地標、前庭、補縫、互不重疊）
//! - `props`：西門町街道上的東西（路燈、看板、路邊的車……）放哪裡
//! - `lane_paths`：車開的路徑（直線與圓弧）的幾何
//! - `lanes`：車道網（車道段、路口裡的連接線）
//! - `section`：路的斷面（人行道、車行道、分隔島各在哪裡，車道幾線、往哪走）
//! - `signals`：號誌點（路口、車行道×徒步街、路段中間）的解析與檢查
//! - `signal_sites`：號誌點的幾何（每個開進來的方向的停止線與燈頭、全紅秒數、斑馬線、標線切斷）
//! - `arrows`：車道上的轉向箭頭（畫哪幾個方向、在哪裡、形狀）
//! - `markings`：整個路網的標線（車道線加停止線）
//! - `surfaces`：拼路面（路網拆成互不重疊的路面矩形）與標線

mod arcades;
mod arrows;
mod blocks;
mod checks;
mod file;
mod geometry;
mod lane_paths;
mod lanes;
mod layout;
mod markings;
mod placement;
mod plazas;
mod props;
mod routes;
mod section;
mod signal_sites;
mod signals;
mod surfaces;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_arcades;
#[cfg(test)]
mod tests_arrows;
#[cfg(test)]
mod tests_buildings;
#[cfg(test)]
mod tests_crossings;
#[cfg(test)]
mod tests_front_road;
#[cfg(test)]
mod tests_geometry;
#[cfg(test)]
mod tests_lane_paths;
#[cfg(test)]
mod tests_lanes;
#[cfg(test)]
mod tests_numbers;
#[cfg(test)]
mod tests_plazas;
#[cfg(test)]
mod tests_routes;
#[cfg(test)]
mod tests_sections;
#[cfg(test)]
mod tests_signal_marks;
#[cfg(test)]
mod tests_signal_sites;
#[cfg(test)]
mod tests_signals;
#[cfg(test)]
mod tests_surface_rules;
#[cfg(test)]
mod tests_surfaces;
#[cfg(test)]
mod tests_ximending;

pub use arcades::*;
pub use arrows::*;
pub use file::*;
pub use geometry::*;
pub use lane_paths::*;
pub use lanes::*;
pub use layout::*;
pub use placement::*;
// 非測試的程式只經過 MapLayout 的欄位用到廣場，沒有直接寫出這些型別的名字
#[cfg_attr(not(test), allow(unused_imports))]
pub use plazas::*;
pub use props::*;
// 非測試的程式只經過 MapLayout 的欄位用到斷面，沒有直接寫出這些型別的名字
#[cfg_attr(not(test), allow(unused_imports))]
pub use section::*;
pub use signal_sites::*;
pub use signals::*;
pub use surfaces::*;

use bevy::prelude::*;

/// 西門町的 OpenStreetMap 衍生資料（編進執行檔）
const XIMENDING_OSM_RON: &str = include_str!("../../../assets/levels/ximending_osm.ron");

/// 西門町的自創內容（編進執行檔）
const XIMENDING_RON: &str = include_str!("../../../assets/levels/ximending.ron");

/// 解析地圖資料；有錯時回傳每一筆錯誤
pub fn load_map(osm_text: &str, own_text: &str) -> Result<MapLayout, Vec<MapError>> {
    let osm: OsmFile = bevy::asset::ron::from_str(osm_text)
        .map_err(|e| vec![MapError(format!("ximending_osm.ron 格式錯誤：{e}"))])?;
    let own: MapFile = bevy::asset::ron::from_str(own_text)
        .map_err(|e| vec![MapError(format!("ximending.ron 格式錯誤：{e}"))])?;
    MapLayout::from_files(&osm, &own)
}

/// 西門町地圖；資料檔有錯時直接 panic，遊戲一啟動就看得到是哪一筆
pub fn ximending_layout() -> MapLayout {
    load_map(XIMENDING_OSM_RON, XIMENDING_RON).unwrap_or_else(|errors| {
        let list: Vec<String> = errors.iter().map(ToString::to_string).collect();
        panic!("assets/levels/ 的西門町地圖資料有誤：\n{}", list.join("\n"))
    })
}

/// 載入西門町地圖並插入所有地圖 resource：`WorldPlugin` 與需要真實地圖的測試共用
pub fn install_map(app: &mut App) {
    let layout = ximending_layout();
    app.insert_resource(layout.bounds.clone())
        .insert_resource(layout);
}
