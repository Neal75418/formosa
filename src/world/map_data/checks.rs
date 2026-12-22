//! 地圖資料檔的檢查：不需要查路名的部分（邊界、出生點、路段、輪廓、廣場）；斷面在 `section`

use super::file::{MapFile, OsmFile, RectSpec, RoadAxis, RoadKind};
use super::layout::MapError;

/// 正的矩形：四個值都是有限數，min 小於 max
fn is_proper_rect(r: RectSpec) -> bool {
    let finite = [r.min_x, r.max_x, r.min_z, r.max_z]
        .iter()
        .all(|v| v.is_finite());
    finite && r.min_x < r.max_x && r.min_z < r.max_z
}

/// 矩形整個在邊界內（含剛好貼著邊界）
fn inside(r: RectSpec, bounds: RectSpec) -> bool {
    r.min_x >= bounds.min_x
        && r.max_x <= bounds.max_x
        && r.min_z >= bounds.min_z
        && r.max_z <= bounds.max_z
}

/// 邊界要是正的矩形、出生點要在邊界內；回傳邊界本身是否有效
pub(super) fn check_bounds_and_spawn(
    osm: &OsmFile,
    own: &MapFile,
    errors: &mut Vec<MapError>,
) -> bool {
    let b = osm.bounds;
    if !is_proper_rect(b) {
        errors.push(MapError(format!(
            "邊界：min 必須小於 max，四個值都要是有限數（{b:?}）"
        )));
        return false;
    }
    let (x, z) = own.spawn;
    if !(b.min_x..=b.max_x).contains(&x) || !(b.min_z..=b.max_z).contains(&z) {
        errors.push(MapError(format!("出生點 ({x}, {z}) 在邊界外")));
    }
    true
}

/// 每段路的數值、同名路段的一致性；邊界無效時不拿它檢查位置（避免連帶誤報）
pub(super) fn check_segments(osm: &OsmFile, bounds_ok: bool, errors: &mut Vec<MapError>) {
    let b = osm.bounds;
    for (i, seg) in osm.roads.iter().enumerate() {
        let tag = format!("路段 #{i}（{}）", seg.street);
        // 寫成「不是 A」而不是「是 B」：NaN 的比較都是 false，要落在報錯那一邊
        if !(seg.from.is_finite() && seg.to.is_finite() && seg.from < seg.to) {
            errors.push(MapError(format!(
                "{tag}：起點 {} 必須小於終點 {}（都要是有限數）",
                seg.from, seg.to
            )));
        }
        if !(seg.width.is_finite() && seg.width > 0.0) {
            errors.push(MapError(format!(
                "{tag}：寬度必須大於 0 且是有限數（{}）",
                seg.width
            )));
        }
        if seg.kind == RoadKind::Pedestrian && seg.oneway.is_some() {
            errors.push(MapError(format!("{tag}：徒步街不能標單行")));
        }
        let (low, high) = match seg.axis {
            RoadAxis::NorthSouth => (b.min_x, b.max_x),
            RoadAxis::EastWest => (b.min_z, b.max_z),
        };
        if bounds_ok && !(low..=high).contains(&seg.at) {
            errors.push(MapError(format!("{tag}：位置 {} 在邊界外", seg.at)));
        }
        // 跟第一段比：build_streets 採用的就是第一段
        let first = osm.roads[..i].iter().find(|s| s.street == seg.street);
        if first.is_some_and(|f| (f.axis, f.at, f.width) != (seg.axis, seg.at, seg.width)) {
            errors.push(MapError(format!(
                "{tag}：和同名路段的方向、位置或寬度不一致"
            )));
        }
    }
}

/// 輪廓要是正的矩形，名稱不能重複（地標用名稱指定輪廓，重複時只找得到第一個）
pub(super) fn check_footprints(osm: &OsmFile, errors: &mut Vec<MapError>) {
    for (i, footprint) in osm.landmarks.iter().enumerate() {
        let tag = format!("輪廓 #{i}（{}）", footprint.name);
        if !is_proper_rect(footprint.rect) {
            errors.push(MapError(format!(
                "{tag}：min 必須小於 max，四個值都要是有限數（{:?}）",
                footprint.rect
            )));
        }
        if let Some(first) = osm.landmarks[..i]
            .iter()
            .position(|f| f.name == footprint.name)
        {
            errors.push(MapError(format!("{tag}：和 #{first} 同名")));
        }
    }
}

/// 建築輪廓：要有編號、矩形要有效、要在邊界內（邊界本身無效時不檢查最後一項）
pub(super) fn check_outlines(osm: &OsmFile, bounds_ok: bool, errors: &mut Vec<MapError>) {
    let b = osm.bounds;
    for (i, outline) in osm.buildings.iter().enumerate() {
        let tag = format!("建築輪廓 #{i}（{}）", outline.id);
        let r = outline.rect;
        if outline.id.is_empty() {
            errors.push(MapError(format!("{tag}：沒有 id")));
        }
        if !is_proper_rect(r) {
            errors.push(MapError(format!(
                "{tag}：min 必須小於 max，四個值都要是有限數（{r:?}）"
            )));
        } else if bounds_ok && !inside(r, b) {
            errors.push(MapError(format!("{tag}：超出邊界（{r:?}）")));
        }
    }
}

/// 徒步廣場：每個矩形要有效、要在邊界內（邊界本身無效時不檢查），id 不能重複（沿廣場的街屋編號用它）
pub(super) fn check_plazas(osm: &OsmFile, bounds_ok: bool, errors: &mut Vec<MapError>) {
    let b = osm.bounds;
    for (i, plaza) in osm.plazas.iter().enumerate() {
        let tag = format!("廣場 #{i}（{}）", plaza.id);
        if let Some(first) = osm.plazas[..i].iter().position(|p| p.id == plaza.id) {
            errors.push(MapError(format!("{tag}：和 #{first} 同 id")));
        }
        for (k, &r) in plaza.rects.iter().enumerate() {
            if !is_proper_rect(r) {
                errors.push(MapError(format!(
                    "{tag}矩形 #{k}：min 必須小於 max，四個值都要是有限數（{r:?}）"
                )));
            } else if bounds_ok && !inside(r, b) {
                errors.push(MapError(format!("{tag}矩形 #{k}：超出邊界（{r:?}）")));
            }
        }
    }
}
