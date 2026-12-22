//! 小地圖的測試：不開視窗建出遊戲的 HUD，跑小地圖每幀的系統，檢查視野、底圖和上面的標記

use std::f32::consts::{FRAC_PI_2, PI};
use std::path::Path;

use bevy::ecs::schedule::{Schedules, SystemKey};
use bevy::prelude::*;
use bevy::render::render_resource::encase::UniformBuffer;
use bevy::shader::ShaderRef;
use bevy::state::app::StatesPlugin;
use bevy::ui::UiTransform;

use super::components::{
    GpsNavigationState, MapPictureNode, MinimapContainer, MinimapFrame, MinimapGpsMarker,
    MinimapLandmarkName, MinimapNorthMarker, MinimapPictureNode, MinimapPlayerMarker, UiState,
};
use super::fullmap_tests::{is_under, px};
use super::map_picture::{map_picture, LANDMARK};
use super::map_rules::{built_world_with, layout_of};
use super::minimap::MinimapPlugin;
use super::minimap_markers::names_to_show;
use super::minimap_material::{MinimapMaterial, MinimapWindow};
use super::minimap_view::{MinimapView, MINIMAP_SCALES, MINIMAP_SIZE};
use crate::camera::GameCamera;
use crate::player::Player;

const SHADER: &str = include_str!("../../assets/shaders/minimap.wgsl");

/// `assets/shaders/minimap.wgsl` 的 fragment 做的換算，照抄一份：
/// 畫面上的 uv → 世界座標 → 底圖上的 uv；在底圖範圍外是 None
fn shader_picture_uv(window: MinimapWindow, uv: Vec2) -> Option<Vec2> {
    let offset = uv - Vec2::splat(0.5);
    let world = window.center + offset.x * window.right + offset.y * window.down;
    let map_uv = (world - window.map_min) / window.map_size;
    let inside = map_uv.cmpge(Vec2::ZERO).all() && map_uv.cmple(Vec2::ONE).all();
    inside.then_some(map_uv)
}

fn close(a: Vec2, b: Vec2) -> bool {
    a.distance(b) < 1e-2
}

/// 遊戲的 HUD，加上遊戲的小地圖外掛（每幀跑的系統由它註冊，測試不自己排）
pub(super) fn minimap_hud() -> App {
    built_world_with(|app| {
        app.init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<UiState>()
            .init_resource::<GpsNavigationState>()
            // UiMaterialPlugin 載入內建的 shader；不開視窗時沒有人先註冊這個資產型別
            .init_asset::<Shader>()
            .add_plugins(MinimapPlugin);
    })
}

/// 玩家站在 at（世界 X、Z），臉朝 facing
fn stand(app: &mut App, at: Vec2, facing: Vec3) {
    let world = app.world_mut();
    let mut transform = world
        .query_filtered::<&mut Transform, With<Player>>()
        .single_mut(world)
        .expect("有一個玩家");
    transform.translation = Vec3::new(at.x, 0.0, at.y);
    transform.rotation = Player::rotation_facing(facing);
}

/// 鏡頭朝 direction 的方向、往下斜著看（鏡頭放在哪裡不影響小地圖）
fn look(app: &mut App, direction: Vec3) {
    let world = app.world_mut();
    let mut transform = world
        .query_filtered::<&mut Transform, With<GameCamera>>()
        .single_mut(world)
        .expect("有一台遊戲鏡頭");
    *transform = Transform::from_xyz(40.0, 30.0, -70.0)
        .looking_to(direction.normalize() - Vec3::Y * 0.6, Vec3::Y);
}

/// 按一下 key，跑一幀
fn tap(app: &mut App, key: KeyCode) {
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(key);
    app.update();
    let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
    keys.release(key);
    keys.clear();
}

fn navigate_to(app: &mut App, destination: Vec3) {
    let mut gps = app.world_mut().resource_mut::<GpsNavigationState>();
    gps.active = true;
    gps.destination = Some(destination);
    app.update();
}

fn window_of(app: &mut App) -> MinimapWindow {
    let world = app.world_mut();
    let handle = world
        .query_filtered::<&MaterialNode<MinimapMaterial>, With<MinimapPictureNode>>()
        .single(world)
        .expect("小地圖有一個顯示底圖的節點")
        .0
        .clone();
    world
        .resource::<Assets<MinimapMaterial>>()
        .get(&handle)
        .expect("小地圖的材質")
        .window
}

/// 有固定寬高的節點的中心（在小地圖內容裡，px）
fn centre_of(node: &Node) -> Vec2 {
    Vec2::new(
        px(node.left) + px(node.width) / 2.0,
        px(node.top) + px(node.height) / 2.0,
    )
}

fn centres_of<T: Component>(app: &mut App) -> Vec<Vec2> {
    let world = app.world_mut();
    world
        .query_filtered::<&Node, With<T>>()
        .iter(world)
        .map(centre_of)
        .collect()
}

// ============================================================================
// 底圖與視野
// ============================================================================

#[test]
fn the_minimap_draws_the_same_picture_as_the_full_map() {
    let mut app = minimap_hud();
    let world = app.world_mut();
    let (entity, node, material) = world
        .query_filtered::<(Entity, &Node, &MaterialNode<MinimapMaterial>), With<MinimapPictureNode>>()
        .single(world)
        .map(|(entity, node, material)| (entity, node.clone(), material.0.clone()))
        .expect("小地圖有一個顯示底圖的節點");
    // 鋪滿內容區
    assert_eq!(node.position_type, PositionType::Absolute);
    assert_eq!((node.left, node.top), (Val::Px(0.0), Val::Px(0.0)));
    assert_eq!(
        (node.width, node.height),
        (Val::Percent(100.0), Val::Percent(100.0))
    );
    // 底圖不透明：要是內容區的第一個、沒有另外指定疊放順序，其他東西才會畫在它上面
    let container = world
        .query_filtered::<Entity, With<MinimapContainer>>()
        .single(world)
        .expect("小地圖有內容區");
    let children = world.get::<Children>(container).expect("內容區有東西");
    assert_eq!(children.first(), Some(&entity));
    assert_eq!(world.get::<ZIndex>(entity).map_or(0, |z| z.0), 0);
    assert_eq!(world.get::<GlobalZIndex>(entity).map_or(0, |z| z.0), 0);
    // 和大地圖同一張圖
    let full_map_picture = world
        .query_filtered::<&ImageNode, With<MapPictureNode>>()
        .single(world)
        .expect("大地圖有底圖")
        .image
        .clone();
    let materials = world.resource::<Assets<MinimapMaterial>>();
    assert_eq!(
        materials.get(&material).expect("小地圖的材質").picture,
        full_map_picture
    );
}

#[test]
fn the_view_follows_the_player_and_what_the_camera_looks_at() {
    let mut app = minimap_hud();
    stand(&mut app, Vec2::new(-20.0, 88.0), Vec3::NEG_Z);
    look(&mut app, Vec3::X);
    app.update();
    let view = *app.world().resource::<MinimapView>();
    // 玩家在正中間；鏡頭朝東：畫面往右是往南、往下是往西；預設比例整個畫面寬 200 m
    assert!(close(view.center, Vec2::new(-20.0, 88.0)), "{view:?}");
    assert!(close(view.right, Vec2::new(0.0, 200.0)), "{view:?}");
    assert!(close(view.down, Vec2::new(-200.0, 0.0)), "{view:?}");

    // 材質拿到同一個視野，加上底圖涵蓋的範圍
    let window = window_of(&mut app);
    let bounds = layout_of(&app).bounds;
    assert_eq!(
        (window.center, window.right, window.down),
        (view.center, view.right, view.down)
    );
    assert_eq!(window.map_min, Vec2::new(bounds.min_x, bounds.min_z));
    assert_eq!(
        window.map_size,
        Vec2::new(bounds.max_x - bounds.min_x, bounds.max_z - bounds.min_z)
    );
}

#[test]
fn the_view_is_worked_out_after_the_follow_camera_is_placed() {
    // 視野讀的是鏡頭這一幀的朝向：加上遊戲的小地圖外掛和鏡頭外掛，每幀的排程裡
    // 兩個之間要有排序（不在「會互相影響卻沒排序」的清單裡），而且鏡頭在前
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, AssetPlugin::default(), StatesPlugin))
        .init_asset::<Shader>()
        .add_plugins((MinimapPlugin, crate::camera::CameraPlugin));
    let mut update = app
        .world_mut()
        .resource_mut::<Schedules>()
        .remove(Update)
        .expect("有每幀的排程");
    update.initialize(app.world_mut()).expect("排得出來");
    let order: Vec<(SystemKey, String)> = update
        .systems()
        .expect("已經初始化")
        .map(|(key, system)| (key, system.name().to_string()))
        .collect();
    let find = |name: &str| {
        order
            .iter()
            .position(|(_, system)| system.ends_with(name))
            .unwrap_or_else(|| panic!("排程裡沒有 {name}"))
    };
    let (camera, view) = (find("camera_follow"), find("update_minimap_view"));
    let unordered = update
        .graph()
        .conflicting_systems()
        .iter()
        .any(|(a, b, _)| {
            let pair = [*a, *b];
            pair.contains(&order[camera].0) && pair.contains(&order[view].0)
        });
    assert!(!unordered, "跟隨鏡頭和小地圖的視野之間沒有排序");
    assert!(camera < view, "小地圖的視野排在跟隨鏡頭之前");
}

#[test]
fn plus_and_minus_change_how_far_the_minimap_sees() {
    let mut app = minimap_hud();
    let across = |app: &App| app.world().resource::<MinimapView>().right.length();
    let expect = |app: &App, meters: f32| {
        assert!((across(app) - meters).abs() < 1e-3, "{}", across(app));
    };
    expect(&app, 200.0);
    for (zoom_in, zoom_out) in [
        (KeyCode::Equal, KeyCode::Minus),
        (KeyCode::NumpadAdd, KeyCode::NumpadSubtract),
    ] {
        tap(&mut app, zoom_in);
        expect(&app, 120.0);
        // 到頭就停
        tap(&mut app, zoom_in);
        expect(&app, 120.0);
        tap(&mut app, zoom_out);
        expect(&app, 200.0);
        tap(&mut app, zoom_out);
        expect(&app, 300.0);
        tap(&mut app, zoom_out);
        expect(&app, 300.0);
        tap(&mut app, zoom_in);
        expect(&app, 200.0);
    }
    // 沒按的時候不變
    app.update();
    expect(&app, 200.0);
    // + 和 − 同時按也不變
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::Minus);
    tap(&mut app, KeyCode::Equal);
    expect(&app, 200.0);
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .release(KeyCode::Minus);

    // 換的是看得到的範圍，框的大小不變
    tap(&mut app, KeyCode::Equal);
    let world = app.world_mut();
    let content = world
        .query_filtered::<&Node, With<MinimapContainer>>()
        .single(world)
        .expect("小地圖有內容區");
    assert_eq!(
        (content.width, content.height),
        (Val::Px(300.0), Val::Px(300.0))
    );
    let frame = world
        .query_filtered::<&Node, With<MinimapFrame>>()
        .single(world)
        .expect("小地圖有外框");
    assert_eq!(
        (frame.width, frame.height),
        (Val::Px(316.0), Val::Px(316.0))
    );
}

#[test]
fn the_picture_is_sampled_where_the_markers_are_placed() {
    // 標記的位置（世界 → 畫面，Rust 算）和底圖的取樣（畫面 → 世界 → 底圖，shader 算）是同一組換算的兩個方向：
    // 世界上的一點擺到畫面上，shader 在那裡取到的要是底圖上的同一點
    let bounds = crate::world::ximending_layout().bounds;
    let map_min = Vec2::new(bounds.min_x, bounds.min_z);
    let map_size = Vec2::new(bounds.max_x, bounds.max_z) - map_min;
    let points = [
        Vec2::new(-289.7, 76.0),
        Vec2::new(95.0, -140.0),
        Vec2::new(-20.0, 88.0),
        Vec2::new(150.3, -160.2),
    ];
    for angle in [0.0, 0.4, FRAC_PI_2, 2.5, -1.2] {
        for px_per_m in MINIMAP_SCALES {
            let view = MinimapView::new(Vec2::new(-20.0, 88.0), Rot2::radians(angle), px_per_m);
            let window = MinimapWindow::new(view, &bounds);
            for point in points {
                let sampled = shader_picture_uv(window, view.place(point) / MINIMAP_SIZE)
                    .expect("這幾個點都在地圖裡");
                let expected = (point - map_min) / map_size;
                assert!(
                    sampled.distance(expected) < 1e-4,
                    "{angle} {px_per_m} {point}: {sampled} ≠ {expected}"
                );
            }
        }
    }
    // 地圖外面不取樣
    let view = MinimapView::new(Vec2::new(bounds.max_x, 0.0), Rot2::IDENTITY, 1.0);
    let window = MinimapWindow::new(view, &bounds);
    assert!(shader_picture_uv(window, Vec2::new(0.25, 0.5)).is_some());
    assert!(shader_picture_uv(window, Vec2::new(0.75, 0.5)).is_none());
}

#[test]
fn the_shader_still_does_the_conversion_the_tests_copy() {
    for line in [
        "let offset = in.uv - vec2<f32>(0.5);",
        "let world = minimap.center + offset.x * minimap.right + offset.y * minimap.down;",
        "let map_uv = (world - minimap.map_min) / minimap.map_size;",
        "let colour = textureSample(picture, picture_sampler, map_uv);",
        "let inside = all(map_uv >= vec2<f32>(0.0)) && all(map_uv <= vec2<f32>(1.0));",
        "return select(vec4<f32>(0.0), colour, inside && in_round_corners);",
    ] {
        assert!(
            SHADER.contains(line),
            "shader 的換算改了，這個檔案的 shader_picture_uv 要跟著改：{line}"
        );
    }
}

#[test]
fn the_material_uses_the_shader_file_these_tests_read() {
    // SHADER 是從 assets/shaders/minimap.wgsl 讀進來的；材質要指向同一個檔
    let ShaderRef::Path(path) = MinimapMaterial::fragment_shader() else {
        panic!("小地圖的 shader 是 assets 底下的一個檔");
    };
    assert_eq!(path.path(), Path::new("shaders/minimap.wgsl"));
}

#[test]
fn the_shader_and_rust_lay_out_the_window_the_same_way() {
    // shader 那邊的欄位順序
    let body = SHADER
        .split("struct MinimapWindow {")
        .nth(1)
        .and_then(|rest| rest.split('}').next())
        .expect("shader 裡有 MinimapWindow");
    let fields: Vec<&str> = body
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with("//"))
        .map(|line| line.split(':').next().unwrap_or(line))
        .collect();
    assert_eq!(fields, ["center", "right", "down", "map_min", "map_size"]);
    assert_eq!(body.matches("vec2<f32>").count(), 5, "五個欄位都是 vec2");

    // Rust 這邊照同一個順序寫成位元組：每個 vec2<f32> 兩個 f32
    let window = MinimapWindow {
        center: Vec2::new(1.0, 2.0),
        right: Vec2::new(3.0, 4.0),
        down: Vec2::new(5.0, 6.0),
        map_min: Vec2::new(7.0, 8.0),
        map_size: Vec2::new(9.0, 10.0),
    };
    let mut buffer = UniformBuffer::new(Vec::<u8>::new());
    buffer.write(&window).expect("寫得進去");
    let floats: Vec<f32> = buffer
        .into_inner()
        .as_chunks::<4>()
        .0
        .iter()
        .map(|bytes| f32::from_le_bytes(*bytes))
        .collect();
    // 後面可能補齊到對齊的大小，只看前十個
    assert_eq!(
        floats[..10],
        [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0, 10.0]
    );
}

// ============================================================================
// 玩家箭頭與指北
// ============================================================================

#[test]
fn the_player_arrow_stays_in_the_middle() {
    let mut app = minimap_hud();
    for at in [Vec2::new(-20.0, 88.0), Vec2::new(150.0, -120.0)] {
        stand(&mut app, at, Vec3::X);
        look(&mut app, Vec3::new(1.0, 0.0, 1.0));
        app.update();
        let centres = centres_of::<MinimapPlayerMarker>(&mut app);
        assert_eq!(centres, [Vec2::new(150.0, 150.0)], "玩家在 {at}");
    }
}

#[test]
fn the_player_arrow_points_where_the_player_faces_on_screen() {
    // (玩家面向, 鏡頭朝向, 箭頭順時針轉多少)
    let cases = [
        // 同一個方向：朝上
        (Vec3::X, Vec3::X, 0.0),
        (Vec3::new(-3.0, 0.0, 4.0), Vec3::new(-3.0, 0.0, 4.0), 0.0),
        // 鏡頭朝東、玩家朝北：北在畫面左邊
        (Vec3::NEG_Z, Vec3::X, -FRAC_PI_2),
        // 鏡頭朝北、玩家朝東：朝右
        (Vec3::X, Vec3::NEG_Z, FRAC_PI_2),
        // 玩家面對鏡頭：朝下
        (Vec3::Z, Vec3::NEG_Z, PI),
    ];
    let mut app = minimap_hud();
    for (facing, camera, expected) in cases {
        stand(&mut app, Vec2::new(-20.0, 88.0), facing);
        look(&mut app, camera);
        app.update();
        let world = app.world_mut();
        let rotation = world
            .query_filtered::<&UiTransform, With<MinimapPlayerMarker>>()
            .single(world)
            .expect("小地圖有玩家箭頭")
            .rotation;
        let off = (rotation * Rot2::radians(expected).inverse()).as_radians();
        assert!(
            off.abs() < 1e-3,
            "面向 {facing}、鏡頭 {camera}：{} ≠ {expected}",
            rotation.as_radians()
        );
    }
}

#[test]
fn before_the_view_is_known_only_north_shows_and_it_is_at_the_top() {
    // 只建 HUD、不跑小地圖每幀的系統（遊戲進到 InGame 之前就是這樣）：
    // 要照視野擺的地標名和 GPS 標記先藏著，「N」在上邊中間
    let mut app = built_world_with(|_| {});
    assert_eq!(
        centres_of::<MinimapNorthMarker>(&mut app),
        [Vec2::new(150.0, 16.0)]
    );
    let world = app.world_mut();
    let hidden: Vec<Visibility> = world
        .query_filtered::<&Visibility, Or<(With<MinimapLandmarkName>, With<MinimapGpsMarker>)>>()
        .iter(world)
        .copied()
        .collect();
    assert_eq!(hidden.len(), 8 + 2, "8 個地標名、GPS 的外圈與核心");
    assert!(
        hidden.iter().all(|v| *v == Visibility::Hidden),
        "{hidden:?}"
    );
}

#[test]
fn the_north_marker_slides_along_the_rim() {
    // 「N」的圓直徑 20 px，圓心離邊 16 px。(鏡頭朝向, 圓心)
    let cases = [
        (Vec3::NEG_Z, Vec2::new(150.0, 16.0)),
        // 鏡頭朝東：北在左邊
        (Vec3::X, Vec2::new(16.0, 150.0)),
        (Vec3::Z, Vec2::new(150.0, 284.0)),
        (Vec3::NEG_X, Vec2::new(284.0, 150.0)),
        // 鏡頭朝東北：北在左上角
        (Vec3::new(1.0, 0.0, -1.0), Vec2::new(16.0, 16.0)),
    ];
    let mut app = minimap_hud();
    for (camera, expected) in cases {
        look(&mut app, camera);
        app.update();
        let centres = centres_of::<MinimapNorthMarker>(&mut app);
        assert_eq!(centres.len(), 1);
        assert!(close(centres[0], expected), "鏡頭 {camera}：{}", centres[0]);
    }
}

#[test]
fn the_only_words_on_the_minimap_are_north_and_the_landmark_names() {
    let mut app = minimap_hud();
    let mut expected: Vec<String> = layout_of(&app)
        .buildings
        .iter()
        .map(|landmark| landmark.name.clone())
        .chain(["N".to_string()])
        .collect();
    expected.sort();
    let world = app.world_mut();
    let frame = world
        .query_filtered::<Entity, With<MinimapFrame>>()
        .single(world)
        .expect("小地圖有外框");
    let all: Vec<(Entity, String)> = world
        .query::<(Entity, &Text)>()
        .iter(world)
        .map(|(entity, text)| (entity, text.as_str().to_string()))
        .collect();
    let mut on_minimap: Vec<String> = all
        .into_iter()
        .filter(|(entity, _)| is_under(world, *entity, frame))
        .map(|(_, text)| text)
        .collect();
    on_minimap.sort();
    assert_eq!(on_minimap, expected);
}

// ============================================================================
// 地標名
// ============================================================================

/// 小地圖上的每個地標名：(名字, 看得到的話它的框)
fn landmark_names(app: &mut App) -> Vec<(String, Option<Rect>)> {
    let world = app.world_mut();
    let found: Vec<(Entity, Option<Rect>)> = world
        .query::<(Entity, &Node, &Visibility, &MinimapLandmarkName)>()
        .iter(world)
        .map(|(entity, node, visibility, _)| {
            let shown = *visibility != Visibility::Hidden;
            let size = Vec2::new(px(node.width), px(node.height));
            // 藏著的名字還沒擺過位置
            let rect = shown.then(|| Rect::from_center_size(centre_of(node), size));
            (entity, rect)
        })
        .collect();
    found
        .into_iter()
        .map(|(entity, rect)| {
            let children = world.get::<Children>(entity).expect("名字的框裡有字");
            let (text, layout) = children
                .iter()
                .find_map(|child| world.get::<Text>(child).zip(world.get::<TextLayout>(child)))
                .expect("名字的框裡有字");
            // 框是照字數估的，字比框寬一點也不能折成兩行
            assert_eq!(layout.linebreak, LineBreak::NoWrap, "{}", text.as_str());
            (text.as_str().to_string(), rect)
        })
        .collect()
}

/// 某一棟地標的名字的框；沒顯示是 None
fn name_box(app: &mut App, landmark: &str) -> Option<Rect> {
    landmark_names(app)
        .into_iter()
        .find(|(name, _)| name == landmark)
        .expect("每棟地標都有名字")
        .1
}

#[test]
fn each_landmark_name_sits_on_its_landmark_in_the_picture() {
    let mut app = minimap_hud();
    let layout = layout_of(&app);
    let picture = map_picture(&layout);
    assert_eq!(landmark_names(&mut app).len(), layout.buildings.len());
    for landmark in &layout.buildings {
        let at = Vec2::new(landmark.pos.x, landmark.pos.z);
        // 站在地標旁邊（比任何別的地標都近），鏡頭斜著看
        stand(&mut app, at + Vec2::new(9.0, -5.0), Vec3::X);
        look(&mut app, Vec3::new(0.8, 0.0, -0.6));
        app.update();
        let rect = name_box(&mut app, &landmark.name)
            .unwrap_or_else(|| panic!("{} 就在旁邊，名字要看得到", landmark.name));
        // 框的大小跟著字數：每個字 10 px 寬、一行 12 px 高
        #[allow(clippy::cast_precision_loss)]
        let width = landmark.name.chars().count() as f32 * 10.0;
        assert_eq!(rect.size(), Vec2::new(width, 12.0), "{}", landmark.name);
        // 名字的中心經 shader 的換算回到底圖：是這棟地標的中心，顏色是地標的顏色
        let window = window_of(&mut app);
        let uv = shader_picture_uv(window, rect.center() / MINIMAP_SIZE).expect("在底圖裡");
        let on_map = window.map_min + uv * window.map_size;
        assert!(close(on_map, at), "{}：{on_map} ≠ {at}", landmark.name);
        let pixel = (uv * picture.size.as_vec2()).as_uvec2();
        assert_eq!(picture.at(pixel.x, pixel.y), LANDMARK, "{}", landmark.name);
    }
}

#[test]
fn landmarks_out_of_sight_have_no_name_on_the_minimap() {
    let mut app = minimap_hud();
    let layout = layout_of(&app);
    let here = &layout.buildings[0];
    let at = Vec2::new(here.pos.x, here.pos.z);
    stand(&mut app, at, Vec3::X);
    look(&mut app, Vec3::new(0.3, 0.0, 1.0));
    app.update();
    // 預設比例看得到 200 m 寬：離正中間最遠的角落 141 m，名字的框最多再伸出去 26 px（17 m）
    let mut far = Vec::new();
    for (name, rect) in landmark_names(&mut app) {
        let landmark = layout
            .buildings
            .iter()
            .find(|landmark| landmark.name == name)
            .expect("名字都是地標的");
        let distance = Vec2::new(landmark.pos.x, landmark.pos.z).distance(at);
        if distance > 160.0 {
            assert_eq!(rect, None, "{name} 離 {distance:.0} m，不該看得到");
            far.push(landmark);
        }
    }
    // 走到其中一棟旁邊，它的名字會回來
    let there = far.first().expect("要有夠遠的地標，這條才有驗到東西");
    stand(&mut app, Vec2::new(there.pos.x, there.pos.z), Vec3::X);
    app.update();
    assert!(
        name_box(&mut app, &there.name).is_some(),
        "{} 走到旁邊了",
        there.name
    );
}

#[test]
fn the_nearer_of_two_overlapping_names_stays() {
    let name = |x: f32, y: f32| Rect::from_center_size(Vec2::new(x, y), Vec2::new(40.0, 12.0));
    // 離正中間 (150, 150) 近的留下，和傳進來的順序無關
    let near = name(160.0, 150.0);
    let far = name(190.0, 155.0);
    assert_eq!(names_to_show(&[far, near]), [false, true]);
    assert_eq!(names_to_show(&[near, far]), [true, false]);
    // 沒疊到的都留；邊貼著邊不算疊到
    assert_eq!(names_to_show(&[near, name(60.0, 40.0)]), [true, true]);
    assert_eq!(names_to_show(&[near, name(200.0, 150.0)]), [true, true]);
    assert_eq!(names_to_show(&[near, name(160.0, 162.0)]), [true, true]);
    // 被擠掉的名字不再擠掉別人：third 疊到 far、沒疊到 near
    let third = name(225.0, 158.0);
    assert_eq!(names_to_show(&[near, far, third]), [true, false, true]);
    assert_eq!(names_to_show(&[third, far, near]), [true, false, true]);
}

#[test]
fn names_outside_the_frame_are_not_shown() {
    let name = |x: f32, y: f32| Rect::from_center_size(Vec2::new(x, y), Vec2::new(40.0, 12.0));
    // 框有一部分在小地圖裡就顯示（超出去的由內容區裁掉）
    assert_eq!(
        names_to_show(&[
            name(-19.0, 150.0),
            name(319.0, 150.0),
            name(150.0, -5.0),
            name(150.0, 305.0)
        ]),
        [true; 4]
    );
    // 整個在外面的不顯示（剛好貼著邊也算外面）
    assert_eq!(
        names_to_show(&[
            name(-20.0, 150.0),
            name(320.0, 150.0),
            name(150.0, -6.0),
            name(150.0, 306.0)
        ]),
        [false; 4]
    );
    // 在外面的名字不擠掉裡面的
    assert_eq!(
        names_to_show(&[name(-25.0, 150.0), name(5.0, 152.0)]),
        [false, true]
    );
}

// ============================================================================
// GPS 目的地
// ============================================================================

/// 兩個 GPS 標記（外圈和核心）的中心；有一個沒顯示就 panic
fn gps_marker_centres(app: &mut App) -> Vec<Vec2> {
    let world = app.world_mut();
    let markers: Vec<(Vec2, Visibility)> = world
        .query_filtered::<(&Node, &Visibility), With<MinimapGpsMarker>>()
        .iter(world)
        .map(|(node, visibility)| (centre_of(node), *visibility))
        .collect();
    assert_eq!(markers.len(), 2, "外圈和核心各一個");
    for (_, visibility) in &markers {
        assert_eq!(*visibility, Visibility::Inherited);
    }
    markers.into_iter().map(|(centre, _)| centre).collect()
}

fn expect_gps_at(app: &mut App, expected: Vec2) {
    for centre in gps_marker_centres(app) {
        assert!(close(centre, expected), "{centre} ≠ {expected}");
    }
}

#[test]
fn a_gps_destination_in_view_is_drawn_where_it_is() {
    let mut app = minimap_hud();
    stand(&mut app, Vec2::new(-20.0, 88.0), Vec3::X);
    look(&mut app, Vec3::NEG_Z);
    // 往東 20 m、往北 7 m；每公尺 1.5 px：右 30 px、上 10.5 px
    navigate_to(&mut app, Vec3::new(0.0, 3.0, 81.0));
    expect_gps_at(&mut app, Vec2::new(180.0, 139.5));
    // 鏡頭轉向東：東在上、北在左
    look(&mut app, Vec3::X);
    app.update();
    expect_gps_at(&mut app, Vec2::new(139.5, 120.0));
    // 拉近到每公尺 2.5 px：離正中間的距離跟著放大
    tap(&mut app, KeyCode::Equal);
    expect_gps_at(&mut app, Vec2::new(132.5, 100.0));
}

#[test]
fn a_gps_destination_out_of_view_sits_on_the_rim_in_its_direction() {
    // 標記的外圈直徑 16 px：中心離邊 8 px
    let mut app = minimap_hud();
    stand(&mut app, Vec2::new(-20.0, 88.0), Vec3::X);
    look(&mut app, Vec3::NEG_Z);
    // 正北很遠：上邊中間
    navigate_to(&mut app, Vec3::new(-20.0, 0.0, -400.0));
    expect_gps_at(&mut app, Vec2::new(150.0, 8.0));
    // 正東很遠：右邊中間
    navigate_to(&mut app, Vec3::new(480.0, 0.0, 88.0));
    expect_gps_at(&mut app, Vec2::new(292.0, 150.0));
    // 往東 300、往北 600（往右 1、往上 2 的方向）：先碰到上邊，在中間往右 71 px
    navigate_to(&mut app, Vec3::new(280.0, 0.0, -512.0));
    expect_gps_at(&mut app, Vec2::new(221.0, 8.0));
    // 鏡頭轉向東：正北的目的地在左邊
    look(&mut app, Vec3::X);
    navigate_to(&mut app, Vec3::new(-20.0, 0.0, -400.0));
    expect_gps_at(&mut app, Vec2::new(8.0, 150.0));
}
