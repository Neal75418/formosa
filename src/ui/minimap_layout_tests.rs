//! 小地圖的版面：真的排一次版面再量。內容區與底圖的大小，以及排在小地圖左邊的通緝星、任務文字、GPS 讀數

use std::time::Duration;

use bevy::camera::RenderTargetInfo;
use bevy::input::InputPlugin;
use bevy::picking::{InteractionPlugin, PickingPlugin};
use bevy::prelude::*;
use bevy::text::TextPlugin;
use bevy::time::TimeUpdateStrategy;
use bevy::ui::{UiGlobalTransform, UiPlugin as LayoutPlugin, UiSystems};

use super::components::{
    GpsDirectionArrow, GpsDistanceDisplay, GpsNavigationState, GpsTurnIndicator, MinimapContainer,
    MinimapFrame, MinimapPictureNode, MinimapPlayerMarker, MissionInfo, UiState,
};
use super::gps_navigation::setup_gps_ui;
use super::map_rules::built_world_with;
use super::minimap::MinimapPlugin;
use super::minimap_tests::minimap_hud;
use super::minimap_view::MINIMAP_SIZE;
use crate::wanted::{update_wanted_hud, WantedHud, WantedLevel, WantedStar};

const SCREEN: UVec2 = UVec2::new(1920, 1080);
/// 測試裡每一幀走這麼久
const FRAME: Duration = Duration::from_millis(100);

/// 不開視窗時沒有人告訴鏡頭畫面多大，版面排不出來：直接給每個鏡頭一個 [`SCREEN`] 大的畫面
fn give_cameras_a_screen(mut cameras: Query<&mut Camera>) {
    for mut camera in &mut cameras {
        camera.computed.target_info = Some(RenderTargetInfo {
            physical_size: SCREEN,
            scale_factor: 1.0,
        });
    }
}

/// 建出整個 HUD（含 GPS 讀數、五顆通緝星、一行任務文字），真的排一次版面
fn laid_out_hud() -> App {
    let mut app = built_world_with(|app| {
        app.add_plugins((
            InputPlugin,
            PickingPlugin,
            InteractionPlugin,
            TextPlugin,
            LayoutPlugin,
        ))
        .init_asset::<Shader>()
        .init_asset::<TextureAtlasLayout>()
        .init_resource::<UiState>()
        .init_resource::<GpsNavigationState>()
        .insert_resource(TimeUpdateStrategy::ManualDuration(FRAME))
        .insert_resource(WantedLevel {
            stars: 5,
            ..default()
        })
        .add_plugins(MinimapPlugin)
        .add_systems(Startup, setup_gps_ui)
        .add_systems(Update, update_wanted_hud)
        .add_systems(PostUpdate, give_cameras_a_screen.before(UiSystems::Prepare));
    });
    let world = app.world_mut();
    let mut mission = world
        .query_filtered::<&mut Text, With<MissionInfo>>()
        .single_mut(world)
        .expect("有任務文字");
    **mission = "[任務] 西門町送貨 | 1234m | 300s".into();
    // 任務文字剛換過，再跑一幀版面才是新的；這時通緝星剛亮起來、還在長大
    app.update();
    app
}

/// 排好之後，帶著 T 的每個節點在畫面上佔的矩形（px，從畫面左上角量）
fn rects_of<T: Component>(app: &mut App) -> Vec<Rect> {
    let world = app.world_mut();
    world
        .query_filtered::<(&ComputedNode, &UiGlobalTransform), With<T>>()
        .iter(world)
        .map(|(node, placed)| Rect::from_center_size(placed.translation, node.size()))
        .collect()
}

/// 同 [`rects_of`]，這種節點只有一個
fn rect_of<T: Component>(app: &mut App) -> Rect {
    let rects = rects_of::<T>(app);
    assert_eq!(rects.len(), 1, "這種節點剛好一個");
    rects[0]
}

#[test]
fn the_content_area_is_laid_out_as_big_as_the_markers_assume() {
    // 標記照 MINIMAP_SIZE 擺，底圖鋪滿內容區：內容區排出來要真的是那麼大，底圖和它是同一塊，
    // 玩家標記在它的正中間。外框留的位置不夠，或內容區自己有邊框，內容都會被壓小
    let mut app = laid_out_hud();
    let content = rect_of::<MinimapContainer>(&mut app);
    assert_eq!(content.size(), MINIMAP_SIZE);
    assert_eq!(rect_of::<MinimapPictureNode>(&mut app), content);
    assert_eq!(
        rect_of::<MinimapPlayerMarker>(&mut app).center(),
        content.center()
    );
    // 內容區在外框裡面
    let frame = rect_of::<MinimapFrame>(&mut app);
    assert_eq!(frame.union(content), frame);
}

#[test]
fn the_picture_has_the_round_corners_of_the_content_area() {
    // 底圖不透明、鋪滿內容區：圓角要自己裁（半徑由節點交給 shader），不然四個角是直角
    let mut app = minimap_hud();
    let world = app.world_mut();
    let content = world
        .query_filtered::<&BorderRadius, With<MinimapContainer>>()
        .single(world)
        .copied()
        .expect("內容區有圓角");
    let picture = world
        .query_filtered::<&BorderRadius, With<MinimapPictureNode>>()
        .single(world)
        .copied()
        .expect("底圖的節點有圓角");
    assert_ne!(content.top_left, Val::Px(0.0));
    assert_eq!(picture, content);
}

#[test]
fn what_sits_left_of_the_minimap_overlaps_nothing() {
    // 小地圖下面依序是時間、金錢、天氣、電台，沒有空位：通緝星、任務文字、GPS 的三個讀數排在它左邊。
    // 通緝星那一列的寬度跟著星的大小變：從星還在長大時量起，每幀一次，量 4 秒
    let mut app = laid_out_hud();
    let screen = Rect::from_corners(Vec2::ZERO, SCREEN.as_vec2());
    for _ in 0..40 {
        let minimap = rect_of::<MinimapFrame>(&mut app);
        assert_eq!(
            screen.union(minimap),
            screen,
            "小地圖 {minimap:?} 不在畫面裡"
        );
        let beside = [
            ("通緝星", rect_of::<WantedHud>(&mut app)),
            ("任務文字", rect_of::<MissionInfo>(&mut app)),
            ("GPS 方向箭頭", rect_of::<GpsDirectionArrow>(&mut app)),
            ("GPS 轉彎提示", rect_of::<GpsTurnIndicator>(&mut app)),
            ("GPS 距離", rect_of::<GpsDistanceDisplay>(&mut app)),
        ];
        for (name, rect) in beside {
            assert!(rect.width() > 0.0 && rect.height() > 0.0, "{name} {rect:?}");
            assert_eq!(screen.union(rect), screen, "{name} {rect:?} 不在畫面裡");
            assert!(rect.max.x <= minimap.min.x, "{name} {rect:?}");
        }
        for (i, (name, rect)) in beside.iter().enumerate() {
            for (other_name, other) in &beside[i + 1..] {
                assert!(
                    rect.intersect(*other).is_empty(),
                    "{name} {rect:?} 和 {other_name} {other:?} 疊在一起"
                );
            }
        }
        app.update();
    }
}

#[test]
fn the_wanted_stars_stay_inside_a_row_that_keeps_its_room() {
    // 星剛亮起時從 0 長大，之後忽大忽小：這一列佔的高度不跟著變，星也不會長出這一列，上下的東西才能照它排。
    // 從星還在長大時量起，每幀一次，量 4 秒：長大的後半、閃爍（半秒）、一輪忽大忽小（約 3.1 秒）都在裡面
    let mut app = laid_out_hud();
    let mut rows = Vec::new();
    for _ in 0..40 {
        let row = rect_of::<WantedHud>(&mut app);
        let stars = rects_of::<WantedStar>(&mut app);
        assert_eq!(stars.len(), 5);
        for star in stars {
            assert!(
                row.min.y <= star.min.y && star.max.y <= row.max.y,
                "星 {star:?} 長出這一列 {row:?}"
            );
        }
        rows.push((row.min.y, row.max.y));
        app.update();
    }
    rows.dedup();
    assert_eq!(rows.len(), 1, "{rows:?}");
}
