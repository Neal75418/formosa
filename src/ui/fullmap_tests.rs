//! 大地圖的測試：不開視窗建出兩張地圖，檢查底圖、名字、圖例，以及開關時小地圖的顯示

use bevy::camera::visibility::VisibilityPlugin;
use bevy::prelude::*;

use super::components::{
    FullMapContainer, FullMapPlayerMarker, GpsDirectionArrow, GpsDistanceDisplay, GpsHud,
    GpsNavigationState, GpsTurnIndicator, MapPictureNode, MinimapContainer, MinimapFrame,
    MinimapGpsMarker, UiState,
};
use super::gps_navigation::{setup_gps_ui, update_gps_navigation, update_gps_turn_indicator};
use super::map_picture::{Rgb, BUILDING, CARRIAGEWAY, ISLAND, LANDMARK, PAVING, WALKWAY};
use super::map_rules::{built_world, built_world_with, layout_of};
use super::minimap::{toggle_map, MinimapPlugin};
use crate::world::{segment_rect, MapLayout};

/// 大地圖內容的大小（px）與比例（每公尺幾 px）
const FRAME: Vec2 = Vec2::new(1200.0, 800.0);
const SCALE: f32 = 2.0;

pub(super) fn px(v: Val) -> f32 {
    match v {
        Val::Px(p) => p,
        other => panic!("預期 px，實際 {other:?}"),
    }
}

/// entity 是不是在 root 底下（含它自己）
pub(super) fn is_under(world: &World, mut entity: Entity, root: Entity) -> bool {
    loop {
        if entity == root {
            return true;
        }
        match world.get::<ChildOf>(entity) {
            Some(child_of) => entity = child_of.parent(),
            None => return false,
        }
    }
}

fn full_map(world: &mut World) -> Entity {
    world
        .query_filtered::<Entity, With<FullMapContainer>>()
        .single(world)
        .expect("有一張大地圖")
}

/// 大地圖底下的每一段文字：(實體, 內容)
fn texts_on_full_map(world: &mut World) -> Vec<(Entity, String)> {
    let root = full_map(world);
    let all: Vec<(Entity, String)> = world
        .query::<(Entity, &Text)>()
        .iter(world)
        .map(|(entity, text)| (entity, text.as_str().to_string()))
        .collect();
    all.into_iter()
        .filter(|(entity, _)| is_under(world, *entity, root))
        .collect()
}

/// 世界座標在大地圖內容裡的位置：每公尺 2 px，整張圖放在正中間（測試自己算，不經過投影）
fn on_full_map(layout: &MapLayout, x: f32, z: f32) -> Vec2 {
    let b = &layout.bounds;
    let size = Vec2::new(b.max_x - b.min_x, b.max_z - b.min_z) * SCALE;
    (FRAME - size) / 2.0 + Vec2::new(x - b.min_x, z - b.min_z) * SCALE
}

/// 節點的中心（left／top 加上寬高的一半）
fn node_center(node: &Node) -> Vec2 {
    Vec2::new(
        px(node.left) + px(node.width) / 2.0,
        px(node.top) + px(node.height) / 2.0,
    )
}

fn close(a: Vec2, b: Vec2) -> bool {
    a.distance(b) < 1e-2
}

/// 直寫的名字：一個字一行
fn downwards(name: &str) -> String {
    name.chars()
        .map(String::from)
        .collect::<Vec<_>>()
        .join("\n")
}

/// 這段文字寫的是不是這個名字（直寫、橫寫都算）
fn spells(text: &str, name: &str) -> bool {
    text.replace('\n', "") == name
}

/// 按一下 M，跑一幀
fn press_map_key(app: &mut App) {
    let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
    keys.release(KeyCode::KeyM);
    keys.clear();
    keys.press(KeyCode::KeyM);
    app.update();
}

#[test]
fn the_full_map_shows_the_picture_over_the_whole_map() {
    let mut app = built_world();
    let layout = layout_of(&app);
    let world = app.world_mut();
    let root = full_map(world);
    let (entity, node, image) = world
        .query_filtered::<(Entity, &Node, &ImageNode), With<MapPictureNode>>()
        .single(world)
        .map(|(entity, node, image)| (entity, node.clone(), image.clone()))
        .expect("大地圖上有一張底圖");
    assert!(is_under(world, entity, root));
    assert_eq!(node.position_type, PositionType::Absolute);
    // 西北角、東南角各自落在邊界的位置上
    let b = &layout.bounds;
    let top_left = Vec2::new(px(node.left), px(node.top));
    let size = Vec2::new(px(node.width), px(node.height));
    assert!(
        close(top_left, on_full_map(&layout, b.min_x, b.min_z)),
        "{top_left}"
    );
    assert!(
        close(top_left + size, on_full_map(&layout, b.max_x, b.max_z)),
        "{size}"
    );
    assert!(close(size, Vec2::new(981.2, 627.0)), "{size}");
    // 整張圖拉滿這個節點
    assert!(matches!(image.image_mode, NodeImageMode::Stretch));
    let picture = world
        .resource::<Assets<Image>>()
        .get(&image.image)
        .expect("底圖在資產裡");
    assert_eq!((picture.width(), picture.height()), (1962, 1254));
}

#[test]
fn the_picture_lies_under_everything_else_on_the_map() {
    let mut app = built_world();
    let world = app.world_mut();
    let picture = world
        .query_filtered::<Entity, With<MapPictureNode>>()
        .single(world)
        .expect("大地圖上有一張底圖");
    let marker = world
        .query_filtered::<Entity, With<FullMapPlayerMarker>>()
        .single(world)
        .expect("大地圖上有玩家標記");
    let map = world
        .get::<ChildOf>(picture)
        .expect("底圖放在地圖框裡")
        .parent();
    let siblings = world.get::<Children>(map).expect("地圖框裡有東西");
    // 底圖不透明，同一層裡先生成的畫在下面：它排第一個，也沒有另外指定疊放順序
    assert_eq!(siblings.first(), Some(&picture));
    assert_eq!(world.get::<ZIndex>(picture).map_or(0, |z| z.0), 0);
    assert_eq!(world.get::<GlobalZIndex>(picture).map_or(0, |z| z.0), 0);
    // 玩家標記、路名、地標名、方位都在同一個框裡，所以都畫在底圖上面
    assert!(siblings.contains(&marker));
    let texts = texts_on_full_map(world);
    let on_map = texts
        .iter()
        .filter(|(text, _)| is_under(world, *text, map))
        .count();
    assert_eq!(on_map, 9 + 8 + 4);
}

#[test]
fn every_street_and_landmark_is_named_once_on_the_full_map() {
    let mut app = built_world();
    let layout = layout_of(&app);
    let texts = texts_on_full_map(app.world_mut());
    let count = |name: &str| texts.iter().filter(|(_, text)| spells(text, name)).count();
    assert_eq!(layout.streets().len(), 9);
    for street in layout.streets() {
        assert_eq!(count(&street.name), 1, "{}", street.name);
    }
    for landmark in &layout.buildings {
        assert_eq!(count(&landmark.name), 1, "{}", landmark.name);
    }
}

#[test]
fn north_south_street_names_are_written_downwards() {
    let mut app = built_world();
    let texts = texts_on_full_map(app.world_mut());
    let has = |written: &str| texts.iter().any(|(_, text)| text == written);
    assert_eq!(downwards("康定路"), "康\n定\n路");
    for name in ["康定路", "昆明街", "西寧南路", "漢中街", "中華路"] {
        assert!(has(&downwards(name)), "{name} 應該直寫");
    }
    for name in ["漢口街", "武昌街", "峨嵋街", "成都路"] {
        assert!(has(name), "{name} 應該橫寫");
    }
}

#[test]
fn names_sit_on_the_picture_where_the_thing_is() {
    let mut app = built_world();
    let layout = layout_of(&app);
    let texts = texts_on_full_map(app.world_mut());
    let world = app.world();
    let label_of = |name: &str| {
        let (text, _) = texts
            .iter()
            .find(|(_, text)| spells(text, name))
            .unwrap_or_else(|| panic!("大地圖上沒有「{name}」"));
        assert!(world.get::<TextShadow>(*text).is_some(), "{name} 沒有陰影");
        let label = world
            .get::<ChildOf>(*text)
            .expect("名字放在一個框裡")
            .parent();
        // 框是透明的：底下是底圖
        assert_eq!(
            world.get::<BackgroundColor>(label).map(|c| c.0),
            Some(Color::NONE),
            "{name}"
        );
        world.get::<Node>(label).expect("框是節點").clone()
    };
    // 康定路（南北向）：整段的中間
    let kangding = segment_rect(&layout.segments[0]);
    assert_eq!(layout.segments[0].street, "康定路");
    let node = label_of("康定路");
    assert!(
        close(
            node_center(&node),
            on_full_map(&layout, kangding.center().x, kangding.center().y)
        ),
        "{node:?}"
    );
    // 框和路一樣寬、一樣長
    assert!(
        close(
            Vec2::new(px(node.width), px(node.height)),
            kangding.size() * SCALE
        ),
        "{node:?}"
    );
    // 成都路（東西向）
    let chengdu = layout
        .segments
        .iter()
        .filter(|seg| seg.street == "成都路")
        .max_by(|a, b| (a.to - a.from).total_cmp(&(b.to - b.from)))
        .map(segment_rect)
        .expect("有成都路");
    let node = label_of("成都路");
    assert!(
        close(
            node_center(&node),
            on_full_map(&layout, chengdu.center().x, chengdu.center().y)
        ),
        "{node:?}"
    );
    // 地標：建築的中間
    let red_house = layout.building("西門紅樓");
    let node = label_of("西門紅樓");
    assert!(
        close(
            node_center(&node),
            on_full_map(&layout, red_house.pos.x, red_house.pos.z)
        ),
        "{node:?}"
    );
    assert!(
        close(
            Vec2::new(px(node.width), px(node.height)),
            Vec2::new(red_house.size.x, red_house.size.z) * SCALE
        ),
        "{node:?}"
    );
}

#[test]
fn the_legend_uses_the_colours_of_the_picture() {
    let mut app = built_world();
    let texts = texts_on_full_map(app.world_mut());
    let world = app.world();
    // 期望值直接從底圖的顏色算，不經過畫圖例用的那個換算
    let rgb = |c: Rgb| Color::srgb_u8(c[0], c[1], c[2]);
    for (name, color) in [
        ("車道", rgb(CARRIAGEWAY)),
        ("人行道", rgb(WALKWAY)),
        ("分隔島", rgb(ISLAND)),
        ("徒步區", rgb(PAVING)),
        ("建築", rgb(BUILDING)),
        ("地標", rgb(LANDMARK)),
        ("你", Color::WHITE),
    ] {
        let (text, _) = texts
            .iter()
            .find(|(_, text)| text == name)
            .unwrap_or_else(|| panic!("圖例沒有「{name}」"));
        let item = world.get::<ChildOf>(*text).expect("圖例項目").parent();
        let swatches: Vec<Color> = world
            .get::<Children>(item)
            .expect("圖例項目有色塊和字")
            .iter()
            .filter(|child| child != text)
            .filter_map(|child| world.get::<BackgroundColor>(child).map(|c| c.0))
            .collect();
        assert_eq!(swatches, vec![color], "{name}");
    }
}

#[test]
fn the_minimap_frame_is_the_root_of_the_minimap() {
    let mut app = built_world();
    let world = app.world_mut();
    let frame = world
        .query_filtered::<Entity, With<MinimapFrame>>()
        .single(world)
        .expect("小地圖有一個外框");
    let content = world
        .query_filtered::<Entity, With<MinimapContainer>>()
        .single(world)
        .expect("小地圖有內容");
    assert!(world.get::<ChildOf>(frame).is_none());
    assert!(is_under(world, content, frame));
}

#[test]
fn opening_the_full_map_hides_the_minimap() {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins)
        .init_resource::<ButtonInput<KeyCode>>()
        .insert_resource(UiState::default())
        .add_systems(Update, toggle_map);
    let full = app
        .world_mut()
        .spawn((Visibility::Hidden, FullMapContainer))
        .id();
    let mini = app
        .world_mut()
        .spawn((Visibility::Inherited, MinimapFrame))
        .id();
    let shown = |app: &App, entity: Entity| *app.world().get::<Visibility>(entity).unwrap();

    press_map_key(&mut app);
    assert_eq!(shown(&app, full), Visibility::Visible);
    assert_eq!(shown(&app, mini), Visibility::Hidden);
    assert!(app.world().resource::<UiState>().show_full_map);

    press_map_key(&mut app);
    assert_eq!(shown(&app, full), Visibility::Hidden);
    assert_eq!(shown(&app, mini), Visibility::Inherited);
    assert!(!app.world().resource::<UiState>().show_full_map);
}

/// 遊戲的 HUD，加上算「實際看不看得到」的系統與遊戲的小地圖外掛（開關大地圖、畫 GPS 標記都由它註冊）
fn hud_with_map_toggle() -> App {
    built_world_with(|app| {
        app.add_plugins(VisibilityPlugin)
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<UiState>()
            .init_resource::<GpsNavigationState>()
            // UiMaterialPlugin 載入內建的 shader；不開視窗時沒有人先註冊這個資產型別
            .init_asset::<Shader>()
            .add_plugins(MinimapPlugin);
    })
}

fn start_navigation(app: &mut App) {
    let mut gps = app.world_mut().resource_mut::<GpsNavigationState>();
    gps.active = true;
    gps.destination = Some(Vec3::new(-20.0, 0.0, 88.0));
}

/// 小地圖底下實際看得到的東西：(全部幾個, 其中 GPS 標記幾個)
fn shown_on_minimap(app: &mut App) -> (usize, usize) {
    let world = app.world_mut();
    let frame = world
        .query_filtered::<Entity, With<MinimapFrame>>()
        .single(world)
        .expect("小地圖有一個外框");
    let shown: Vec<(Entity, bool)> = world
        .query::<(Entity, &InheritedVisibility, Has<MinimapGpsMarker>)>()
        .iter(world)
        .filter(|(_, visibility, _)| visibility.get())
        .map(|(entity, _, gps)| (entity, gps))
        .collect();
    let on_minimap: Vec<bool> = shown
        .into_iter()
        .filter(|(entity, _)| is_under(world, *entity, frame))
        .map(|(_, gps)| gps)
        .collect();
    (
        on_minimap.len(),
        on_minimap.iter().filter(|gps| **gps).count(),
    )
}

#[test]
fn nothing_on_the_minimap_shows_while_the_full_map_is_open() {
    let mut app = hud_with_map_toggle();
    start_navigation(&mut app);
    app.update();
    // 大地圖關著：小地圖和上面的兩個 GPS 標記都看得到
    let (all, gps) = shown_on_minimap(&mut app);
    assert_eq!(gps, 2);
    assert!(all > 2, "{all}");

    press_map_key(&mut app);
    assert_eq!(shown_on_minimap(&mut app), (0, 0));

    press_map_key(&mut app);
    assert_eq!(shown_on_minimap(&mut app), (all, 2));
}

#[test]
fn gps_markers_go_away_when_navigation_ends_and_come_back_with_the_next() {
    let mut app = hud_with_map_toggle();
    start_navigation(&mut app);
    app.update();
    let (all, gps) = shown_on_minimap(&mut app);
    assert_eq!(gps, 2);

    app.world_mut().resource_mut::<GpsNavigationState>().active = false;
    app.update();
    assert_eq!(shown_on_minimap(&mut app), (all - 2, 0));

    // 同一組標記留著重用：再開始導航要看得到
    start_navigation(&mut app);
    app.update();
    assert_eq!(shown_on_minimap(&mut app), (all, 2));
}

#[test]
fn gps_markers_do_not_show_when_navigation_starts_under_the_full_map() {
    let mut app = hud_with_map_toggle();
    app.update();
    press_map_key(&mut app);
    assert_eq!(shown_on_minimap(&mut app), (0, 0));

    // 大地圖開著時才開始導航
    start_navigation(&mut app);
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .clear();
    app.update();
    assert_eq!(shown_on_minimap(&mut app), (0, 0));

    // 關掉大地圖就看得到
    press_map_key(&mut app);
    assert_eq!(shown_on_minimap(&mut app).1, 2);
}

/// 畫面上實際看得到的 GPS 讀數（方向箭頭、轉彎提示、距離）有幾個
fn gps_readouts_shown(app: &mut App) -> usize {
    let world = app.world_mut();
    world
        .query_filtered::<&InheritedVisibility, Or<(
            With<GpsDirectionArrow>,
            With<GpsTurnIndicator>,
            With<GpsDistanceDisplay>,
        )>>()
        .iter(world)
        .filter(|visibility| visibility.get())
        .count()
}

#[test]
fn the_gps_readouts_hide_while_the_full_map_is_open() {
    let mut app = built_world_with(|app| {
        app.add_plugins(VisibilityPlugin)
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<UiState>()
            .init_resource::<GpsNavigationState>()
            .add_systems(Startup, setup_gps_ui)
            .add_systems(
                Update,
                (toggle_map, update_gps_navigation, update_gps_turn_indicator),
            );
    });
    // 三個讀數掛在同一個上層底下
    let world = app.world_mut();
    let hud = world
        .query_filtered::<Entity, With<GpsHud>>()
        .single(world)
        .expect("GPS 讀數有一個共同的上層");
    assert!(world.get::<ChildOf>(hud).is_none());
    let readouts: Vec<Entity> = world
        .query_filtered::<Entity, Or<(
            With<GpsDirectionArrow>,
            With<GpsTurnIndicator>,
            With<GpsDistanceDisplay>,
        )>>()
        .iter(world)
        .collect();
    assert_eq!(readouts.len(), 3);
    for readout in readouts {
        assert_eq!(
            world.get::<ChildOf>(readout).map(ChildOf::parent),
            Some(hud)
        );
    }

    // 沒在導航：都不顯示
    assert_eq!(gps_readouts_shown(&mut app), 0);
    // 導航到離玩家很遠的地方（不會馬上抵達）
    let mut gps = app.world_mut().resource_mut::<GpsNavigationState>();
    gps.active = true;
    gps.destination = Some(Vec3::new(-250.0, 0.0, -100.0));
    app.update();
    assert_eq!(gps_readouts_shown(&mut app), 3);

    press_map_key(&mut app);
    assert_eq!(gps_readouts_shown(&mut app), 0);
    // 大地圖開著的期間導航照常更新，也不會把讀數叫回來
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .clear();
    app.update();
    assert_eq!(gps_readouts_shown(&mut app), 0);
    assert!(
        app.world()
            .resource::<GpsNavigationState>()
            .distance_to_target
            > 5.0
    );

    press_map_key(&mut app);
    assert_eq!(gps_readouts_shown(&mut app), 3);
}
