//! 小地圖上的標記：玩家箭頭、指北的「N」、地標名、GPS 目的地。
//! 都是內容區底下的 UI 節點，每幀照視野擺位置；字不跟著地圖轉

use bevy::prelude::*;
use bevy::ui::UiTransform;

use super::components::{
    GpsNavigationState, MinimapGpsMarker, MinimapLandmarkName, MinimapNorthMarker,
    MinimapPlayerMarker,
};
use super::constants::COMPASS_NORTH;
use super::gps_navigation::GPS_MARKER_COLOR;
use super::map_projection::heading;
use super::minimap_view::{clamp_to_rim, on_rim, MinimapView, MINIMAP_SIZE};
use super::systems::spawn_compass_marker;
use crate::player::Player;
use crate::world::MapLayout;

/// 地標名的字級；一個全形字就這麼寬
const LANDMARK_NAME_SIZE: f32 = 10.0;
/// 地標名一行的高度
const LANDMARK_NAME_HEIGHT: f32 = 12.0;
/// 「N」的圓的直徑
const NORTH_MARKER_SIZE: f32 = 20.0;
/// 「N」的圓心離小地圖的邊多遠
const NORTH_RIM_MARGIN: f32 = 16.0;
/// GPS 目的地外圈、核心的直徑
const GPS_RING_SIZE: f32 = 16.0;
const GPS_CORE_SIZE: f32 = 8.0;
/// GPS 目的地不在視野裡時，標記的中心離小地圖的邊多遠（外圈剛好貼著邊）
const GPS_RIM_MARGIN: f32 = GPS_RING_SIZE / 2.0;

/// 節點的寬高（px）。這裡的標記都用 px 指定大小
fn size_of(node: &Node) -> Vec2 {
    match (node.width, node.height) {
        (Val::Px(width), Val::Px(height)) => Vec2::new(width, height),
        _ => Vec2::ZERO,
    }
}

/// 把標記移到中心在 center（小地圖內容裡的 px）的位置
fn center_on(node: &mut Node, center: Vec2) {
    let corner = center - size_of(node) / 2.0;
    node.left = Val::Px(corner.x);
    node.top = Val::Px(corner.y);
}

/// 名字的框兩兩重疊時留離小地圖正中間近的；整個在小地圖外面的不顯示。回傳每個框要不要顯示
pub(crate) fn names_to_show(boxes: &[Rect]) -> Vec<bool> {
    let frame = Rect::from_corners(Vec2::ZERO, MINIMAP_SIZE);
    let middle = MINIMAP_SIZE / 2.0;
    let mut nearest_first: Vec<usize> = (0..boxes.len()).collect();
    nearest_first.sort_by(|a, b| {
        let distance = |i: &usize| boxes[*i].center().distance_squared(middle);
        distance(a).total_cmp(&distance(b))
    });
    let mut shown = vec![false; boxes.len()];
    for i in nearest_first {
        let in_frame = !boxes[i].intersect(frame).is_empty();
        let free = (0..boxes.len()).all(|j| !shown[j] || boxes[i].intersect(boxes[j]).is_empty());
        shown[i] = in_frame && free;
    }
    shown
}

/// 每棟地標一個名字，先藏著，等視野算好再擺
pub(super) fn spawn_minimap_landmark_names(
    parent: &mut ChildSpawnerCommands,
    font: &Handle<Font>,
    layout: &MapLayout,
) {
    for landmark in &layout.buildings {
        #[allow(clippy::cast_precision_loss)]
        let width = landmark.name.chars().count() as f32 * LANDMARK_NAME_SIZE;
        parent
            .spawn((
                Node {
                    position_type: PositionType::Absolute,
                    width: Val::Px(width),
                    height: Val::Px(LANDMARK_NAME_HEIGHT),
                    justify_content: JustifyContent::Center,
                    align_items: AlignItems::Center,
                    ..default()
                },
                Visibility::Hidden,
                MinimapLandmarkName {
                    at: Vec2::new(landmark.pos.x, landmark.pos.z),
                },
            ))
            .with_children(|label| {
                label.spawn((
                    Text::new(&landmark.name),
                    TextFont {
                        font_size: LANDMARK_NAME_SIZE,
                        font: font.clone(),
                        ..default()
                    },
                    TextColor(Color::WHITE),
                    // 框的寬度是照字數估的：字實際寬一點時讓它超出去，不折成兩行
                    TextLayout::new_with_no_wrap(),
                    TextShadow {
                        offset: Vec2::splat(1.0),
                        color: Color::srgba(0.0, 0.0, 0.0, 0.85),
                    },
                ));
            });
    }
}

/// GPS 目的地的標記：半透明的外圈加上實心的核心，沒在導航時藏著
pub(super) fn spawn_minimap_gps_markers(parent: &mut ChildSpawnerCommands) {
    for (size, color) in [
        (GPS_RING_SIZE, GPS_MARKER_COLOR.with_alpha(0.3)),
        (GPS_CORE_SIZE, GPS_MARKER_COLOR),
    ] {
        parent.spawn((
            Node {
                position_type: PositionType::Absolute,
                width: Val::Px(size),
                height: Val::Px(size),
                ..default()
            },
            BackgroundColor(color),
            BorderRadius::all(Val::Px(size / 2.0)),
            Visibility::Hidden,
            MinimapGpsMarker,
        ));
    }
}

/// 指北的「N」，開場在上邊中間
pub(super) fn spawn_minimap_north_marker(parent: &mut ChildSpawnerCommands, font: &Handle<Font>) {
    let start = on_rim(Vec2::NEG_Y, NORTH_RIM_MARGIN) - NORTH_MARKER_SIZE / 2.0;
    spawn_compass_marker(
        parent,
        "N",
        font,
        13.0,
        COMPASS_NORTH,
        NORTH_MARKER_SIZE,
        (Val::Px(start.y), Val::Auto, Val::Px(start.x), Val::Auto),
    )
    .insert(MinimapNorthMarker);
}

/// 玩家箭頭留在正中間，指向玩家在畫面上面對的方向（地圖跟著鏡頭轉，所以是玩家朝向減鏡頭朝向）
pub fn update_minimap_player_arrow(
    view: Res<MinimapView>,
    player_query: Query<&Transform, With<Player>>,
    mut arrow_query: Query<&mut UiTransform, With<MinimapPlayerMarker>>,
) {
    let Ok(player) = player_query.single() else {
        return;
    };
    let facing = Player::facing(player);
    let on_screen = view.screen_direction(Vec2::new(facing.x, facing.z));
    // 畫面上的方向（y 往下）和世界的 (x, z) 是同一種擺法：朝上是 0、順時針
    let rotation = heading(Vec3::new(on_screen.x, 0.0, on_screen.y));
    for mut arrow in &mut arrow_query {
        arrow.rotation = rotation;
    }
}

/// 「N」沿著小地圖的邊移動，指向北方
pub fn update_minimap_north(
    view: Res<MinimapView>,
    mut marker_query: Query<&mut Node, With<MinimapNorthMarker>>,
) {
    for mut node in &mut marker_query {
        center_on(&mut node, on_rim(view.north(), NORTH_RIM_MARGIN));
    }
}

/// 地標名擺在地標的中心；不在視野裡的、被更近的名字擋到的藏起來
pub fn update_minimap_landmark_names(
    view: Res<MinimapView>,
    mut name_query: Query<(&MinimapLandmarkName, &mut Node, &mut Visibility)>,
) {
    let boxes: Vec<Rect> = name_query
        .iter()
        .map(|(name, node, _)| Rect::from_center_size(view.place(name.at), size_of(node)))
        .collect();
    let shown = names_to_show(&boxes);
    for ((_, mut node, mut visibility), (rect, shown)) in
        name_query.iter_mut().zip(boxes.iter().zip(shown))
    {
        if shown {
            center_on(&mut node, rect.center());
        }
        visibility.set_if_neq(if shown {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
}

/// GPS 目的地：在視野裡就畫在它的位置，不在就貼在小地圖的邊上、它的方向；沒在導航時藏起來。
/// 顯示時跟著小地圖（大地圖開著、小地圖隱藏時也不畫）
pub fn update_minimap_gps_marker(
    gps: Res<GpsNavigationState>,
    view: Res<MinimapView>,
    mut marker_query: Query<(&mut Node, &mut Visibility), With<MinimapGpsMarker>>,
) {
    let destination = gps.destination.filter(|_| gps.active);
    for (mut node, mut visibility) in &mut marker_query {
        let Some(destination) = destination else {
            visibility.set_if_neq(Visibility::Hidden);
            continue;
        };
        let at = view.place(Vec2::new(destination.x, destination.z));
        center_on(&mut node, clamp_to_rim(at, GPS_RIM_MARGIN));
        visibility.set_if_neq(Visibility::Inherited);
    }
}
