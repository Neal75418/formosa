//! 小地圖與大地圖系統
//!
//! 包含：小地圖更新、大地圖切換、縮放控制、世界名稱標籤

use bevy::prelude::*;
use bevy::ui::UiTransform;

use super::components::{
    FullMapContainer, FullMapPlayerMarker, MinimapContainer, MinimapPlayerMarker, UiState,
};
use super::constants::{FULLMAP_MARKER_SIZE, MINIMAP_MARKER_SIZE};
use super::map_projection::{fullmap_projection, heading, minimap_projection, MapProjection};
use crate::camera::GameCamera;
use crate::mission::MissionMarker;
use crate::player::Player;
use crate::vehicle::{Vehicle, VehicleType};
use crate::world::{segment_rect, Building, MapBounds, MapLayout, RoadAxis, RoadSegmentSpec};

// ============================================================================
// 世界名稱標籤組件
// ============================================================================
/// 3D 世界名稱標籤組件
#[derive(Component)]
pub struct WorldNameTag {
    pub target_entity: Entity,
    pub offset: Vec3,
}

// ============================================================================
// 地圖切換與更新系統
// ============================================================================
/// 切換大地圖顯示 (M 鍵)
pub fn toggle_map(
    keyboard: Res<ButtonInput<KeyCode>>,
    mut ui_state: ResMut<UiState>,
    mut full_map_query: Query<&mut Visibility, With<FullMapContainer>>,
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
// 世界名稱標籤系統
// ============================================================================
/// 為所有有名字的建築生成世界標籤 UI
pub fn setup_world_name_tags(
    mut commands: Commands,
    asset_server: Res<AssetServer>,
    buildings: Query<(Entity, &GlobalTransform, &Building), Added<Building>>,
    vehicles: Query<(Entity, &GlobalTransform, &Vehicle), Added<Vehicle>>,
    missions: Query<(Entity, &GlobalTransform, &MissionMarker), Added<MissionMarker>>,
) {
    let font = asset_server.load("fonts/NotoSansTC-Medium.otf");

    // 建築物標籤 (白色)
    for (entity, _transform, building) in &buildings {
        if building.name.is_empty() {
            continue;
        }

        commands.spawn((
            Text::new(&building.name),
            TextFont {
                font: font.clone(),
                font_size: 14.0,
                ..default()
            },
            TextColor(Color::WHITE),
            Node {
                position_type: PositionType::Absolute,
                ..default()
            },
            TextLayout::default(),
            WorldNameTag {
                target_entity: entity,
                offset: Vec3::new(0.0, 10.0, 0.0),
            },
        ));
    }

    // 載具標籤 (黃色)
    for (entity, _transform, vehicle) in &vehicles {
        let name = match vehicle.vehicle_type {
            VehicleType::Scooter => "[機車]",
            VehicleType::Car => "[汽車]",
            VehicleType::Taxi => "[計程車]",
            VehicleType::Bus => "[公車]",
        };

        commands.spawn((
            Text::new(name),
            TextFont {
                font: font.clone(),
                font_size: 12.0,
                ..default()
            },
            TextColor(Color::srgb(1.0, 0.9, 0.3)), // 黃色
            Node {
                position_type: PositionType::Absolute,
                ..default()
            },
            TextLayout::default(),
            WorldNameTag {
                target_entity: entity,
                offset: Vec3::new(0.0, 3.0, 0.0), // 載具較矮，偏移量小
            },
        ));
    }

    // 任務標記標籤 (綠色)
    for (entity, _transform, _marker) in &missions {
        commands.spawn((
            Text::new("[!] 任務"),
            TextFont {
                font: font.clone(),
                font_size: 14.0,
                ..default()
            },
            TextColor(Color::srgb(0.3, 1.0, 0.4)), // 綠色
            Node {
                position_type: PositionType::Absolute,
                ..default()
            },
            TextLayout::default(),
            WorldNameTag {
                target_entity: entity,
                offset: Vec3::new(0.0, 4.0, 0.0),
            },
        ));
    }
}

/// 更新世界標籤位置 (World to Screen)
pub fn update_world_name_tags(
    camera_query: Query<(&Camera, &GlobalTransform), With<GameCamera>>,
    mut tag_query: Query<(&mut Node, &mut Visibility, &WorldNameTag)>,
    target_query: Query<&GlobalTransform>,
) {
    let Ok((camera, camera_transform)) = camera_query.single() else {
        return;
    };

    for (mut node, mut visibility, tag) in &mut tag_query {
        if let Ok(target_transform) = target_query.get(tag.target_entity) {
            let world_position = target_transform.translation() + tag.offset;

            // World to Screen position
            if let Ok(screen_pos) = camera.world_to_viewport(camera_transform, world_position) {
                // 檢查是否在相機前方
                let forward = camera_transform.forward();
                let direction = (world_position - camera_transform.translation()).normalize();

                if forward.dot(direction) > 0.0 {
                    *visibility = Visibility::Visible;
                    node.left = Val::Px(screen_pos.x);
                    node.top = Val::Px(screen_pos.y);
                } else {
                    *visibility = Visibility::Hidden;
                }
            } else {
                *visibility = Visibility::Hidden;
            }
        } else {
            // 目標實體不存在，隱藏標籤（稍後由清理系統移除）
            *visibility = Visibility::Hidden;
        }
    }
}

/// 清理孤立的世界標籤（目標實體已被銷毀）
pub fn cleanup_orphaned_world_tags(
    mut commands: Commands,
    tag_query: Query<(Entity, &WorldNameTag)>,
    target_query: Query<Entity>,
) {
    for (tag_entity, tag) in &tag_query {
        // 如果目標實體不存在，清理標籤
        if target_query.get(tag.target_entity).is_err() {
            commands.entity(tag_entity).despawn();
        }
    }
}

// ============================================================================
// 地圖生成通用邏輯
// ============================================================================
/// 地圖上建築方塊的顏色
const MAP_BUILDING_COLOR: Color = Color::srgb(0.62, 0.55, 0.48);

/// 地圖繪製上下文：投影與字型
struct MapDrawCtx {
    proj: MapProjection,
    font: Handle<Font>,
}

/// 每條路要標路名的那一段：同名路段裡最長的一段（路名只標一次）
fn labelled_segments(layout: &MapLayout) -> Vec<usize> {
    layout
        .streets()
        .iter()
        .filter_map(|street| {
            layout
                .segments
                .iter()
                .enumerate()
                .filter(|(_, seg)| seg.street == street.name)
                .max_by(|(_, a), (_, b)| (a.to - a.from).total_cmp(&(b.to - b.from)))
                .map(|(i, _)| i)
        })
        .collect()
}

/// 一段路在地圖上的世界尺寸 (X, Z)：只縮路寬（垂直於路的那一邊），沿路方向的長度照實畫
fn map_road_size(seg: &RoadSegmentSpec, road_width_factor: f32) -> Vec2 {
    let rect = segment_rect(seg);
    match seg.axis {
        RoadAxis::NorthSouth => Vec2::new(rect.width() * road_width_factor, rect.height()),
        RoadAxis::EastWest => Vec2::new(rect.width(), rect.height() * road_width_factor),
    }
}

/// 統一生成地圖內容（道路 + 地標）
pub fn spawn_map_layer(
    parent: &mut ChildSpawnerCommands,
    proj: MapProjection,
    road_width_factor: f32, // 道路寬度縮放係數
    is_fullmap: bool,       // true: 大地圖(顯示路名、完整方塊), false: 小地圖(簡化)
    font: Handle<Font>,
    layout: &MapLayout,
) {
    let ctx = MapDrawCtx { proj, font };

    // 1. 道路：路網的每一段；大地圖在每條路最長的那一段標路名
    let labelled = labelled_segments(layout);
    for (i, seg) in layout.segments.iter().enumerate() {
        let label = if is_fullmap && labelled.contains(&i) {
            seg.street.as_str()
        } else {
            ""
        };
        let center = segment_rect(seg).center();
        let size = map_road_size(seg, road_width_factor);
        draw_road_rect(parent, center.x, center.y, size.x, size.y, &ctx, label);
    }

    // 2. 地標：地圖資料裡蓋出來的每一棟
    for building in &layout.buildings {
        let (x, z) = (building.pos.x, building.pos.z);
        if is_fullmap {
            // 大地圖：顯示完整矩形
            draw_building_rect(
                parent,
                x,
                z,
                building.size.x,
                building.size.z,
                &ctx,
                MAP_BUILDING_COLOR,
                &building.name,
            );
        } else {
            // 小地圖：顯示簡化點
            draw_minimap_point(parent, x, z, &ctx, MAP_BUILDING_COLOR, &building.name);
        }
    }
}

// --- 底層繪圖 Helpers ---

fn draw_road_rect(
    parent: &mut ChildSpawnerCommands,
    x: f32,
    z: f32,
    width: f32,
    length: f32, // w=thickness, l=length
    ctx: &MapDrawCtx,
    label: &str,
) {
    // width = 世界 X 軸尺寸，length = 世界 Z 軸尺寸
    // 直接乘以縮放比例轉換為 UI 座標
    let ui_w = ctx.proj.length(width);
    let ui_h = ctx.proj.length(length);
    let center = ctx.proj.project(x, z);

    spawn_centered_rect(
        parent,
        center.x,
        center.y,
        ui_w,
        ui_h,
        Color::srgba(0.5, 0.5, 0.55, 0.6),
        label,
        14.0,
        ctx.font.clone(),
    );
}

fn draw_building_rect(
    parent: &mut ChildSpawnerCommands,
    x: f32,
    z: f32,
    w: f32,
    d: f32, // World dims
    ctx: &MapDrawCtx,
    color: Color,
    name: &str,
) {
    let ui_w = ctx.proj.length(w);
    let ui_h = ctx.proj.length(d);
    let center = ctx.proj.project(x, z);

    spawn_centered_rect(
        parent,
        center.x,
        center.y,
        ui_w,
        ui_h,
        color,
        name,
        10.0,
        ctx.font.clone(),
    );
}

/// 生成置中矩形 (共用 helper)
#[allow(clippy::too_many_arguments)]
fn spawn_centered_rect(
    parent: &mut ChildSpawnerCommands,
    ui_x: f32,
    ui_y: f32,
    ui_w: f32,
    ui_h: f32,
    color: Color,
    name: &str,
    font_size: f32,
    font: Handle<Font>,
) {
    parent
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(ui_x - ui_w / 2.0),
                top: Val::Px(ui_y - ui_h / 2.0),
                width: Val::Px(ui_w),
                height: Val::Px(ui_h),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            BackgroundColor(color),
        ))
        .with_children(|bg| {
            if !name.is_empty() {
                bg.spawn((
                    Text::new(name),
                    TextFont {
                        font_size,
                        font,
                        ..default()
                    },
                    TextColor(Color::WHITE),
                ));
            }
        });
}

fn draw_minimap_point(
    parent: &mut ChildSpawnerCommands,
    x: f32,
    z: f32,
    ctx: &MapDrawCtx,
    color: Color,
    name: &str,
) {
    let center = ctx.proj.project(x, z);
    let (ui_x, ui_y) = (center.x, center.y);
    let size = 10.0; // Fixed point size for minimap

    // Point
    parent.spawn((
        Node {
            position_type: PositionType::Absolute,
            left: Val::Px(ui_x - size / 2.0),
            top: Val::Px(ui_y - size / 2.0),
            width: Val::Px(size),
            height: Val::Px(size),
            ..default()
        },
        BackgroundColor(color),
    ));

    // Label (Offset)
    parent.spawn((
        Text::new(name),
        TextFont {
            font_size: 8.0,
            font: ctx.font.clone(),
            ..default()
        },
        Node {
            position_type: PositionType::Absolute,
            left: Val::Px(ui_x + 6.0),
            top: Val::Px(ui_y - 4.0),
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
                setup_world_name_tags,
                update_world_name_tags,
                cleanup_orphaned_world_tags,
            )
                .in_set(super::UiActive),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_street_is_labelled_once_on_its_longest_segment() {
        let layout = crate::world::ximending_layout();
        let labelled = labelled_segments(&layout);
        assert_eq!(labelled.len(), layout.streets().len());
        let label_of = |street: &str| {
            let i = labelled
                .iter()
                .find(|i| layout.segments[**i].street == street)
                .expect("每條路都有一段標路名");
            let seg = &layout.segments[*i];
            (seg.from, seg.to)
        };
        // 武昌街三段裡最長的是中間的徒步段，峨嵋街是西邊的車行段，漢中街是徒步段
        assert_eq!(label_of("武昌街"), (-281.95, 63.55));
        assert_eq!(label_of("峨嵋街"), (-321.5, -76.6));
        assert_eq!(label_of("漢中街"), (-139.9, -6.5));
    }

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
