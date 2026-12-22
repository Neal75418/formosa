//! 大地圖的內容：底圖，加上疊在上面的路名與地標名

use bevy::prelude::*;

use super::components::MapPictureNode;
use super::map_projection::MapProjection;
use crate::world::{segment_rect, MapBounds, MapLayout, RoadAxis};

/// 路名的字級
const STREET_NAME_SIZE: f32 = 14.0;
/// 地標名的字級
const LANDMARK_NAME_SIZE: f32 = 10.0;

/// 每條路要標路名的那一段：同名路段裡最長的一段（路名只標一次）
pub(super) fn labelled_segments(layout: &MapLayout) -> Vec<usize> {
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

/// 路名在圖上的寫法：南北向的路直著寫（一個字一行），東西向的橫著寫
fn street_label(name: &str, axis: RoadAxis) -> String {
    match axis {
        RoadAxis::NorthSouth => name
            .chars()
            .map(String::from)
            .collect::<Vec<_>>()
            .join("\n"),
        RoadAxis::EastWest => name.to_string(),
    }
}

/// 生成大地圖的內容：底圖鋪滿整個可活動範圍，路名與地標名疊在上面。
/// 底圖不透明、同一層裡先生成的畫在下面，所以它要第一個生成
pub(super) fn spawn_fullmap_content(
    map: &mut ChildSpawnerCommands,
    proj: MapProjection,
    font: &Handle<Font>,
    layout: &MapLayout,
    picture: Handle<Image>,
) {
    spawn_picture(map, proj, &layout.bounds, picture);
    for i in labelled_segments(layout) {
        let seg = &layout.segments[i];
        let name = street_label(&seg.street, seg.axis);
        spawn_name(map, proj, segment_rect(seg), &name, STREET_NAME_SIZE, font);
    }
    for landmark in &layout.buildings {
        let rect = landmark.rect();
        spawn_name(map, proj, rect, &landmark.name, LANDMARK_NAME_SIZE, font);
    }
}

/// 顯示底圖的節點：左上角在邊界的西北角，大小是整個邊界
fn spawn_picture(
    map: &mut ChildSpawnerCommands,
    proj: MapProjection,
    bounds: &MapBounds,
    picture: Handle<Image>,
) {
    let corner = proj.project(bounds.min_x, bounds.min_z);
    map.spawn((
        Node {
            position_type: PositionType::Absolute,
            left: Val::Px(corner.x),
            top: Val::Px(corner.y),
            width: Val::Px(proj.length(bounds.max_x - bounds.min_x)),
            height: Val::Px(proj.length(bounds.max_z - bounds.min_z)),
            ..default()
        },
        ImageNode {
            image: picture,
            image_mode: NodeImageMode::Stretch,
            ..default()
        },
        MapPictureNode,
    ));
}

/// 把名字放在 rect（世界 X、Z）的正中間。框和 rect 一樣大、透明；
/// 一行比框寬的名字會折行，所以左右不超出框，行數多到比框高時上下會超出
fn spawn_name(
    map: &mut ChildSpawnerCommands,
    proj: MapProjection,
    rect: Rect,
    name: &str,
    font_size: f32,
    font: &Handle<Font>,
) {
    let center = proj.project(rect.center().x, rect.center().y);
    let size = Vec2::new(proj.length(rect.width()), proj.length(rect.height()));
    map.spawn(Node {
        position_type: PositionType::Absolute,
        left: Val::Px(center.x - size.x / 2.0),
        top: Val::Px(center.y - size.y / 2.0),
        width: Val::Px(size.x),
        height: Val::Px(size.y),
        justify_content: JustifyContent::Center,
        align_items: AlignItems::Center,
        ..default()
    })
    .with_children(|label| {
        label.spawn((
            Text::new(name),
            TextFont {
                font_size,
                font: font.clone(),
                ..default()
            },
            TextColor(Color::WHITE),
            TextShadow {
                offset: Vec2::splat(1.0),
                color: Color::srgba(0.0, 0.0, 0.0, 0.85),
            },
        ));
    });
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
}
