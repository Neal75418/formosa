//! 小地圖與大地圖系統
//!
//! 包含：小地圖更新、大地圖切換、縮放控制

use bevy::prelude::*;
use bevy::ui::UiTransform;

use super::components::{
    FullMapContainer, FullMapPlayerMarker, MinimapContainer, MinimapFrame, MinimapPlayerMarker,
    UiState,
};
use super::constants::{FULLMAP_MARKER_SIZE, MINIMAP_MARKER_SIZE};
use super::map_projection::{fullmap_projection, heading, minimap_projection, MapProjection};
use crate::player::Player;
use crate::world::{segment_rect, MapBounds, MapLayout, RoadAxis, RoadSegmentSpec};

// ============================================================================
// 地圖切換與更新系統
// ============================================================================
/// 切換大地圖顯示 (M 鍵)；大地圖開著時小地圖隱藏
pub fn toggle_map(
    keyboard: Res<ButtonInput<KeyCode>>,
    mut ui_state: ResMut<UiState>,
    mut full_map_query: Query<&mut Visibility, With<FullMapContainer>>,
    mut minimap_query: Query<&mut Visibility, (With<MinimapFrame>, Without<FullMapContainer>)>,
) {
    if keyboard.just_pressed(KeyCode::KeyM) {
        ui_state.show_full_map = !ui_state.show_full_map;

        if let Ok(mut visibility) = full_map_query.single_mut() {
            *visibility = if ui_state.show_full_map {
                Visibility::Visible
            } else {
                Visibility::Hidden
            };
        }
        if let Ok(mut visibility) = minimap_query.single_mut() {
            *visibility = if ui_state.show_full_map {
                Visibility::Hidden
            } else {
                Visibility::Inherited
            };
        }
    }
}

/// 玩家箭頭的旋轉插值速度（每秒）
const MARKER_TURN_SPEED: f32 = 10.0;

/// 更新小地圖（同步玩家真實位置和方向）
pub fn update_minimap(
    time: Res<Time>,
    bounds: Res<MapBounds>,
    player_query: Query<&Transform, (With<Player>, Without<MinimapPlayerMarker>)>,
    mut player_marker_query: Query<
        (&mut Node, &mut UiTransform),
        (With<MinimapPlayerMarker>, Without<Player>),
    >,
) {
    // 獲取玩家在 3D 世界的位置和方向
    let Ok(player_transform) = player_query.single() else {
        return;
    };
    let pos = player_transform.translation;
    let target_rotation = heading(Player::facing(player_transform));

    // 將 3D 世界座標轉換為小地圖 UI 座標（小地圖 300×300）
    let p = minimap_projection(&bounds).project(pos.x, pos.z);
    let minimap_x = p.x.clamp(10.0, 290.0);
    let minimap_y = p.y.clamp(10.0, 290.0);

    // 更新玩家標記位置和旋轉
    // 標記容器的中心就是圓心
    if let Ok((mut node, mut ui_transform)) = player_marker_query.single_mut() {
        node.left = Val::Px(minimap_x - MINIMAP_MARKER_SIZE.x / 2.0);
        node.top = Val::Px(minimap_y - MINIMAP_MARKER_SIZE.y / 2.0);
        // UI 只讀 UiTransform（不讀 3D Transform）；平滑插值
        let t = (MARKER_TURN_SPEED * time.delta_secs()).min(1.0);
        ui_transform.rotation = ui_transform.rotation.slerp(target_rotation, t);
    }
}

/// 更新大地圖玩家標記位置和方向
pub fn update_fullmap(
    time: Res<Time>,
    bounds: Res<MapBounds>,
    player_query: Query<&Transform, (With<Player>, Without<FullMapPlayerMarker>)>,
    mut fullmap_marker_query: Query<
        (&mut Node, &mut UiTransform),
        (With<FullMapPlayerMarker>, Without<Player>),
    >,
) {
    // 獲取玩家在 3D 世界的位置和方向
    let Ok(player_transform) = player_query.single() else {
        return;
    };
    let pos = player_transform.translation;
    let target_rotation = heading(Player::facing(player_transform));

    // 將 3D 世界座標轉換為大地圖 UI 座標（大地圖 1200×800）
    let p = fullmap_projection(&bounds).project(pos.x, pos.z);
    let map_x = p.x.clamp(20.0, 1180.0);
    let map_y = p.y.clamp(20.0, 780.0);

    // 更新玩家標記位置和旋轉
    // 標記容器的中心就是圓心
    if let Ok((mut node, mut ui_transform)) = fullmap_marker_query.single_mut() {
        node.left = Val::Px(map_x - FULLMAP_MARKER_SIZE.x / 2.0);
        node.top = Val::Px(map_y - FULLMAP_MARKER_SIZE.y / 2.0);
        // UI 只讀 UiTransform（不讀 3D Transform）；平滑插值
        let t = (MARKER_TURN_SPEED * time.delta_secs()).min(1.0);
        ui_transform.rotation = ui_transform.rotation.slerp(target_rotation, t);
    }
}

/// 小地圖縮放控制（+/- 鍵）
pub fn minimap_zoom_control(
    keyboard: Res<ButtonInput<KeyCode>>,
    mut ui_state: ResMut<UiState>,
    mut minimap_query: Query<&mut Node, With<MinimapContainer>>,
) {
    let mut changed = false;

    // + 鍵放大
    if keyboard.just_pressed(KeyCode::Equal) || keyboard.just_pressed(KeyCode::NumpadAdd) {
        ui_state.minimap_zoom = (ui_state.minimap_zoom + 0.25).min(2.0);
        changed = true;
    }
    // - 鍵縮小
    if keyboard.just_pressed(KeyCode::Minus) || keyboard.just_pressed(KeyCode::NumpadSubtract) {
        ui_state.minimap_zoom = (ui_state.minimap_zoom - 0.25).max(0.5);
        changed = true;
    }

    // 更新小地圖大小 (基準為 setup_ui 中設定的 300x300)
    if changed {
        if let Ok(mut node) = minimap_query.single_mut() {
            let base_size = 300.0;
            let new_size = base_size * ui_state.minimap_zoom;
            node.width = Val::Px(new_size);
            node.height = Val::Px(new_size);
        }
    }
}

// ============================================================================
// 小地圖的內容
// ============================================================================
/// 小地圖上地標的顏色
const MAP_BUILDING_COLOR: Color = Color::srgb(0.62, 0.55, 0.48);
/// 小地圖上路的顏色
const MAP_ROAD_COLOR: Color = Color::srgba(0.5, 0.5, 0.55, 0.6);

/// 一段路在地圖上的世界尺寸 (X, Z)：只縮路寬（垂直於路的那一邊），沿路方向的長度照實畫
fn map_road_size(seg: &RoadSegmentSpec, road_width_factor: f32) -> Vec2 {
    let rect = segment_rect(seg);
    match seg.axis {
        RoadAxis::NorthSouth => Vec2::new(rect.width() * road_width_factor, rect.height()),
        RoadAxis::EastWest => Vec2::new(rect.width(), rect.height() * road_width_factor),
    }
}

/// 生成小地圖的內容：路網的每一段，加上每一棟地標的點與名字
pub fn spawn_minimap_layer(
    parent: &mut ChildSpawnerCommands,
    proj: MapProjection,
    road_width_factor: f32,
    font: &Handle<Font>,
    layout: &MapLayout,
) {
    for seg in &layout.segments {
        let rect = segment_rect(seg);
        let center = proj.project(rect.center().x, rect.center().y);
        let size = map_road_size(seg, road_width_factor);
        let (ui_w, ui_h) = (proj.length(size.x), proj.length(size.y));
        parent.spawn((
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(center.x - ui_w / 2.0),
                top: Val::Px(center.y - ui_h / 2.0),
                width: Val::Px(ui_w),
                height: Val::Px(ui_h),
                ..default()
            },
            BackgroundColor(MAP_ROAD_COLOR),
        ));
    }
    for building in &layout.buildings {
        let center = proj.project(building.pos.x, building.pos.z);
        draw_minimap_point(parent, center, font, &building.name);
    }
}

/// 小地圖上的一棟地標：一個點，旁邊寫名字
fn draw_minimap_point(
    parent: &mut ChildSpawnerCommands,
    center: Vec2,
    font: &Handle<Font>,
    name: &str,
) {
    let size = 10.0;
    parent.spawn((
        Node {
            position_type: PositionType::Absolute,
            left: Val::Px(center.x - size / 2.0),
            top: Val::Px(center.y - size / 2.0),
            width: Val::Px(size),
            height: Val::Px(size),
            ..default()
        },
        BackgroundColor(MAP_BUILDING_COLOR),
    ));
    parent.spawn((
        Text::new(name),
        TextFont {
            font_size: 8.0,
            font: font.clone(),
            ..default()
        },
        Node {
            position_type: PositionType::Absolute,
            left: Val::Px(center.x + 6.0),
            top: Val::Px(center.y - 4.0),
            ..default()
        },
    ));
}

pub(super) struct MinimapPlugin;

impl Plugin for MinimapPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            (
                toggle_map,
                update_minimap,
                minimap_zoom_control,
                update_fullmap,
            )
                .in_set(super::UiActive),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn map_roads_shrink_across_but_not_along() {
        let layout = crate::world::ximending_layout();
        // 康定路（南北向）：寬 15.5、長 313.5
        let kangding = &layout.segments[0];
        let size = map_road_size(kangding, 0.5);
        assert!(
            (size.x - 7.75).abs() < 1e-3 && (size.y - 313.5).abs() < 1e-3,
            "{size}"
        );
        // 漢口街（東西向）：長 490.6、寬 15
        let hankou = layout
            .segments
            .iter()
            .find(|seg| seg.street == "漢口街")
            .expect("有漢口街");
        let size = map_road_size(hankou, 0.5);
        assert!(
            (size.x - 490.6).abs() < 1e-3 && (size.y - 7.5).abs() < 1e-3,
            "{size}"
        );
    }
}
