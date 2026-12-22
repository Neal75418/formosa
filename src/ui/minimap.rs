//! 小地圖與大地圖系統
//!
//! 包含：小地圖的視野與比例、大地圖切換、大地圖上的玩家標記

use bevy::prelude::*;
use bevy::ui::UiTransform;

use super::components::{
    FullMapContainer, FullMapPlayerMarker, GpsHud, MinimapFrame, MinimapPictureNode, UiState,
};
use super::constants::FULLMAP_MARKER_SIZE;
use super::map_projection::{fullmap_projection, heading};
use super::minimap_markers::{
    update_minimap_gps_marker, update_minimap_landmark_names, update_minimap_north,
    update_minimap_player_arrow,
};
use super::minimap_material::{MinimapMaterial, MinimapWindow};
use super::minimap_view::{next_scale, MinimapView, MINIMAP_SCALES};
use crate::camera::GameCamera;
use crate::player::Player;
use crate::world::MapBounds;

// ============================================================================
// 地圖切換與更新系統
// ============================================================================
/// 切換大地圖顯示 (M 鍵)；大地圖開著時小地圖和 GPS 的讀數隱藏
pub fn toggle_map(
    keyboard: Res<ButtonInput<KeyCode>>,
    mut ui_state: ResMut<UiState>,
    mut full_map_query: Query<&mut Visibility, With<FullMapContainer>>,
    mut covered_query: Query<
        &mut Visibility,
        (
            Or<(With<MinimapFrame>, With<GpsHud>)>,
            Without<FullMapContainer>,
        ),
    >,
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
        for mut visibility in &mut covered_query {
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

/// 小地圖的材質：開場的視野加上底圖
pub(super) fn setup_minimap_view(
    materials: &mut Assets<MinimapMaterial>,
    bounds: &MapBounds,
    picture: Handle<Image>,
) -> Handle<MinimapMaterial> {
    materials.add(MinimapMaterial {
        window: MinimapWindow::new(MinimapView::default(), bounds),
        picture,
    })
}

/// 小地圖換比例（+ 拉近、− 拉遠）：換的是看得到的範圍，框的大小不變
pub fn minimap_zoom_control(keyboard: Res<ButtonInput<KeyCode>>, mut ui_state: ResMut<UiState>) {
    let zoom_in = keyboard.any_just_pressed([KeyCode::Equal, KeyCode::NumpadAdd]);
    let zoom_out = keyboard.any_just_pressed([KeyCode::Minus, KeyCode::NumpadSubtract]);
    if zoom_in != zoom_out {
        ui_state.minimap_scale = next_scale(ui_state.minimap_scale, zoom_in);
    }
}

/// 小地圖的視野：中心跟著玩家，鏡頭的前方朝上，範圍照現在的比例
pub fn update_minimap_view(
    ui_state: Res<UiState>,
    player_query: Query<&Transform, With<Player>>,
    camera_query: Query<&Transform, (With<GameCamera>, Without<Player>)>,
    mut view: ResMut<MinimapView>,
) {
    let Ok(player) = player_query.single() else {
        return;
    };
    let Ok(camera) = camera_query.single() else {
        return;
    };
    let center = Vec2::new(player.translation.x, player.translation.z);
    *view = MinimapView::new(
        center,
        heading(camera.forward().as_vec3()),
        MINIMAP_SCALES[ui_state.minimap_scale],
    );
}

/// 把視野交給小地圖的材質
pub fn show_minimap_view(
    view: Res<MinimapView>,
    bounds: Res<MapBounds>,
    node_query: Query<&MaterialNode<MinimapMaterial>, With<MinimapPictureNode>>,
    mut materials: ResMut<Assets<MinimapMaterial>>,
) {
    let Ok(node) = node_query.single() else {
        return;
    };
    if let Some(material) = materials.get_mut(&node.0) {
        material.window = MinimapWindow::new(*view, &bounds);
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

pub(super) struct MinimapPlugin;

impl Plugin for MinimapPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(UiMaterialPlugin::<MinimapMaterial>::default())
            .init_resource::<MinimapView>()
            .add_systems(
                Update,
                (
                    toggle_map,
                    // 先定視野，底圖和每個標記才是同一幀的位置
                    (
                        minimap_zoom_control,
                        // 鏡頭這一幀擺好之後才讀它的朝向
                        update_minimap_view.after(crate::camera::camera_follow),
                        (
                            show_minimap_view,
                            update_minimap_player_arrow,
                            update_minimap_north,
                            update_minimap_landmark_names,
                            update_minimap_gps_marker,
                        ),
                    )
                        .chain(),
                    update_fullmap,
                )
                    .in_set(super::UiActive),
            );
    }
}
