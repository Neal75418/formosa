//! 地圖底圖的測試：畫像素用合成的矩形驗方向與邊界，真實資料驗每一類東西都畫成它的顏色

use bevy::asset::RenderAssetUsages;
use bevy::image::{ImageAddressMode, ImageFilterMode, ImageSampler};
use bevy::prelude::*;
use bevy::render::render_resource::TextureFormat;

use super::map_picture::{
    map_picture, map_shapes, MapPicture, Shape, BUILDING, CARRIAGEWAY, GROUND, ISLAND, LANDMARK,
    PAVING, PICTURE_PX_PER_M, WALKWAY,
};
use super::minimap_view::MINIMAP_SCALES;
use crate::world::{segment_rect, ximending_layout, MapBounds, MapLayout, SurfaceKind};

const RED: [u8; 3] = [255, 0, 0];
const BLUE: [u8; 3] = [0, 0, 255];

/// 8 × 3 m 的小地圖：32 × 12 px，原點不在角落、長寬不同
fn small_bounds() -> MapBounds {
    MapBounds {
        min_x: -3.0,
        max_x: 5.0,
        min_z: -1.0,
        max_z: 2.0,
    }
}

fn shape(min: (f32, f32), max: (f32, f32), color: [u8; 3]) -> Shape {
    Shape {
        rect: Rect::new(min.0, min.1, max.0, max.1),
        color,
    }
}

/// 圖上是 color 的像素：(欄, 列)
fn pixels_of(picture: &MapPicture, color: [u8; 3]) -> Vec<(u32, u32)> {
    let mut found = Vec::new();
    for row in 0..picture.size.y {
        for col in 0..picture.size.x {
            if picture.at(col, row) == color {
                found.push((col, row));
            }
        }
    }
    found
}

/// 欄 from.0..to.0、列 from.1..to.1 的每一個像素
fn block(from: (u32, u32), to: (u32, u32)) -> Vec<(u32, u32)> {
    let mut all = Vec::new();
    for row in from.1..to.1 {
        for col in from.0..to.0 {
            all.push((col, row));
        }
    }
    all
}

#[test]
fn an_empty_map_is_all_ground_at_four_pixels_a_metre() {
    let picture = MapPicture::paint(&small_bounds(), &[]);
    assert_eq!(picture.size, UVec2::new(32, 12));
    assert_eq!(picture.pixels.len(), 32 * 12 * 4);
    assert_eq!(pixels_of(&picture, GROUND).len(), 32 * 12);
    // 不透明
    assert!(picture.pixels.chunks(4).all(|px| px[3] == 255));
}

#[test]
fn west_is_left_and_north_is_up() {
    // 西南角附近的一塊：x −2〜−1（離西邊 1 m）、z 1〜2（貼著南邊）
    let picture = MapPicture::paint(&small_bounds(), &[shape((-2.0, 1.0), (-1.0, 2.0), RED)]);
    // 欄 4〜7（左邊）、列 8〜11（最下面四列）
    assert_eq!(pixels_of(&picture, RED), block((4, 8), (8, 12)));
}

#[test]
fn a_long_shape_keeps_its_x_and_z_sizes() {
    // 東西向 6 m、南北向 1 m 的一條
    let picture = MapPicture::paint(&small_bounds(), &[shape((-2.0, 0.0), (4.0, 1.0), RED)]);
    assert_eq!(pixels_of(&picture, RED), block((4, 4), (28, 8)));
}

#[test]
fn later_shapes_cover_earlier_ones() {
    let picture = MapPicture::paint(
        &small_bounds(),
        &[
            shape((-3.0, -1.0), (1.0, 2.0), RED),
            shape((0.0, 0.0), (5.0, 1.0), BLUE),
        ],
    );
    assert_eq!(pixels_of(&picture, BLUE), block((12, 4), (32, 8)));
    assert_eq!(pixels_of(&picture, RED).len(), 16 * 12 - 4 * 4);
}

#[test]
fn shapes_sharing_an_edge_leave_no_gap_and_do_not_overlap() {
    // 共用的邊都不在像素格線上，四捨五入到最近的那一條：
    // x = 0.4 是欄 13.6 → 14（往上），z = 0.1 是列 4.4 → 4（往下）
    let picture = MapPicture::paint(
        &small_bounds(),
        &[
            shape((-3.0, -1.0), (0.4, 0.1), RED),
            shape((0.4, -1.0), (5.0, 0.1), BLUE),
            shape((-3.0, 0.1), (5.0, 2.0), BLUE),
        ],
    );
    assert_eq!(pixels_of(&picture, RED), block((0, 0), (14, 4)));
    assert_eq!(pixels_of(&picture, GROUND), vec![]);
}

#[test]
fn shapes_reaching_past_the_bounds_are_cut_off() {
    let picture = MapPicture::paint(
        &small_bounds(),
        &[
            shape((-9.0, -9.0), (-2.5, -0.5), RED),
            shape((4.0, 1.5), (40.0, 40.0), BLUE),
            shape((6.0, -5.0), (7.0, 9.0), RED),
        ],
    );
    assert_eq!(pixels_of(&picture, RED), block((0, 0), (2, 2)));
    assert_eq!(pixels_of(&picture, BLUE), block((28, 10), (32, 12)));
}

#[test]
fn a_shape_with_its_sides_swapped_draws_nothing() {
    // 東邊在西邊的西側（資料不該有，有的話不畫、也不當掉）
    let swapped = Shape {
        rect: Rect {
            min: Vec2::new(1.0, 0.0),
            max: Vec2::new(-1.0, 1.0),
        },
        color: RED,
    };
    let picture = MapPicture::paint(&small_bounds(), &[swapped]);
    assert_eq!(pixels_of(&picture, RED), vec![]);
}

// ============================================================================
// 真實資料
// ============================================================================

/// 世界座標落在圖上的哪個像素（測試自己算，不經過畫圖用的換算）
fn pixel_at(layout: &MapLayout, x: f32, z: f32) -> (u32, u32) {
    let col = (x - layout.bounds.min_x) * 4.0;
    let row = (z - layout.bounds.min_z) * 4.0;
    (col as u32, row as u32)
}

fn color_at(picture: &MapPicture, layout: &MapLayout, point: Vec2) -> [u8; 3] {
    let (col, row) = pixel_at(layout, point.x, point.y);
    picture.at(col, row)
}

/// 兩邊都至少兩個像素寬：中心那個像素一定整個在矩形裡
fn wide_enough(rect: Rect) -> bool {
    rect.width().min(rect.height()) * 4.0 >= 2.0
}

/// 建築的外框，測試自己算
fn footprint(building: &crate::world::PlacedBuilding) -> Rect {
    Rect::from_center_size(
        Vec2::new(building.pos.x, building.pos.z),
        Vec2::new(building.size.x, building.size.z),
    )
}

#[test]
fn the_whole_map_is_drawn_at_four_pixels_a_metre() {
    let layout = ximending_layout();
    let picture = map_picture(&layout);
    // 490.6 × 313.5 m
    assert_eq!(picture.size, UVec2::new(1962, 1254));
}

#[test]
fn every_road_surface_shows_in_the_colour_of_its_kind() {
    let layout = ximending_layout();
    let picture = map_picture(&layout);
    let mut checked = 0;
    for surface in layout.road_surfaces() {
        if !wide_enough(surface.rect) {
            // 畫不滿一個像素的只有路緣石（0.2 m），它和人行道同色
            assert_eq!(surface.kind, SurfaceKind::Curb, "{surface:?}");
            continue;
        }
        let expected = match surface.kind {
            SurfaceKind::Carriageway => CARRIAGEWAY,
            SurfaceKind::Sidewalk | SurfaceKind::Curb => WALKWAY,
            SurfaceKind::Island => ISLAND,
            SurfaceKind::Paving => PAVING,
        };
        assert_eq!(
            color_at(&picture, &layout, surface.rect.center()),
            expected,
            "{surface:?}"
        );
        checked += 1;
    }
    assert!(checked > 100, "只驗到 {checked} 塊");
}

#[test]
fn plazas_buildings_and_landmarks_show_in_their_colours() {
    let layout = ximending_layout();
    let picture = map_picture(&layout);
    let mut plazas = 0;
    for piece in &layout.plazas {
        if !wide_enough(piece.rect) {
            // 不到兩個像素寬的只有補縫補出來的細條
            assert!(piece.fill > 0, "{piece:?}");
            continue;
        }
        assert_eq!(
            color_at(&picture, &layout, piece.rect.center()),
            PAVING,
            "{piece:?}"
        );
        plazas += 1;
    }
    assert!(plazas > 50, "只驗到 {plazas} 塊廣場");
    assert!(layout.street_buildings.len() > 300);
    for building in &layout.street_buildings {
        assert_eq!(
            color_at(&picture, &layout, footprint(building).center()),
            BUILDING,
            "{}",
            building.name
        );
    }
    assert_eq!(layout.buildings.len(), 8);
    for landmark in &layout.buildings {
        assert_eq!(
            color_at(&picture, &layout, footprint(landmark).center()),
            LANDMARK,
            "{}",
            landmark.name
        );
    }
}

#[test]
fn buildings_are_drawn_edge_to_edge() {
    // 每一棟的四個角（往裡縮一個像素）都是它的顏色：畫的是整個範圍，不只中心
    let layout = ximending_layout();
    let picture = map_picture(&layout);
    let inset = 1.0 / 4.0;
    for (building, color) in layout
        .street_buildings
        .iter()
        .map(|b| (b, BUILDING))
        .chain(layout.buildings.iter().map(|b| (b, LANDMARK)))
    {
        let rect = footprint(building);
        for corner in [
            Vec2::new(rect.min.x + inset, rect.min.y + inset),
            Vec2::new(rect.max.x - inset, rect.min.y + inset),
            Vec2::new(rect.min.x + inset, rect.max.y - inset),
            Vec2::new(rect.max.x - inset, rect.max.y - inset),
        ] {
            assert_eq!(
                color_at(&picture, &layout, corner),
                color,
                "{} 的角 {corner}",
                building.name
            );
        }
    }
}

#[test]
fn roads_are_drawn_without_gaps() {
    // 路段的範圍裡（往裡縮一個像素）沒有露出底色：路面一塊接一塊，中間不留縫
    let layout = ximending_layout();
    let picture = map_picture(&layout);
    let inset = 1.0 / 4.0;
    let mut bare = Vec::new();
    for seg in &layout.segments {
        let rect = segment_rect(seg);
        let (col0, row0) = pixel_at(&layout, rect.min.x + inset, rect.min.y + inset);
        let (col1, row1) = pixel_at(&layout, rect.max.x - inset, rect.max.y - inset);
        for row in row0..=row1.min(picture.size.y - 1) {
            for col in col0..=col1.min(picture.size.x - 1) {
                if picture.at(col, row) == GROUND {
                    bare.push((seg.street.clone(), col, row));
                }
            }
        }
    }
    assert!(
        bare.is_empty(),
        "{} 個像素露出底色，例如 {:?}",
        bare.len(),
        &bare[..bare.len().min(5)]
    );
}

#[test]
fn every_colour_differs_from_the_others() {
    let colours = [
        GROUND,
        CARRIAGEWAY,
        WALKWAY,
        ISLAND,
        PAVING,
        BUILDING,
        LANDMARK,
    ];
    for (i, a) in colours.iter().enumerate() {
        for b in &colours[i + 1..] {
            assert_ne!(a, b);
        }
    }
}

#[test]
fn the_real_map_uses_every_colour() {
    let layout = ximending_layout();
    let picture = map_picture(&layout);
    for (name, color) in [
        ("底色", GROUND),
        ("車行道", CARRIAGEWAY),
        ("人行道", WALKWAY),
        ("分隔島", ISLAND),
        ("徒步區", PAVING),
        ("建築", BUILDING),
        ("地標", LANDMARK),
    ] {
        assert!(
            picture.pixels.chunks(4).any(|px| px[..3] == color),
            "圖上沒有{name}"
        );
    }
}

#[test]
fn shapes_are_listed_bottom_to_top() {
    // 廣場 → 路面 → 一般建築 → 地標，每一件的範圍就是資料裡的範圍
    let layout = ximending_layout();
    let shapes = map_shapes(&layout);
    let surfaces = layout.road_surfaces();
    let expected: Vec<Shape> = layout
        .plazas
        .iter()
        .map(|piece| Shape {
            rect: piece.rect,
            color: PAVING,
        })
        .chain(surfaces.iter().map(|surface| Shape {
            rect: surface.rect,
            color: match surface.kind {
                SurfaceKind::Carriageway => CARRIAGEWAY,
                // 路緣石窄到畫不滿一個像素，跟人行道同色才不會在路邊留一條雜色
                SurfaceKind::Sidewalk | SurfaceKind::Curb => WALKWAY,
                SurfaceKind::Island => ISLAND,
                SurfaceKind::Paving => PAVING,
            },
        }))
        .chain(layout.street_buildings.iter().map(|building| Shape {
            rect: footprint(building),
            color: BUILDING,
        }))
        .chain(layout.buildings.iter().map(|building| Shape {
            rect: footprint(building),
            color: LANDMARK,
        }))
        .collect();
    assert_eq!(shapes.len(), expected.len());
    for (i, (shape, expected)) in shapes.iter().zip(&expected).enumerate() {
        assert_eq!(shape, expected, "第 {i} 件");
    }
    // 每一類都有東西，上面的比對才不是空的
    assert!(surfaces.iter().any(|s| s.kind == SurfaceKind::Curb));
    assert_eq!(layout.plazas.len(), 75);
    assert_eq!(surfaces.len(), 255);
}

#[test]
fn the_image_is_the_picture_followed_by_two_smaller_copies() {
    let layout = ximending_layout();
    let picture = map_picture(&layout);
    let expected = picture.pixels.clone();
    let image = picture.into_image();
    assert_eq!(image.width(), 1962);
    assert_eq!(image.height(), 1254);
    // 原圖後面接縮到一半、再一半的兩層：981 × 627、490 × 313
    assert_eq!(image.texture_descriptor.mip_level_count, 3);
    let data = image.data.as_deref().expect("有像素");
    assert_eq!(data.len(), (1962 * 1254 + 981 * 627 + 490 * 313) * 4);
    assert_eq!(&data[..expected.len()], expected.as_slice());
    // 顏色是 sRGB 的值：格式標錯的話整張圖會偏亮
    assert_eq!(
        image.texture_descriptor.format,
        TextureFormat::Rgba8UnormSrgb
    );
    // 畫一次就不再改：只留在顯示卡上
    assert_eq!(image.asset_usage, RenderAssetUsages::RENDER_WORLD);
    // 縮小時在像素之間、兩層之間都內插；圖的邊緣不接到另一邊
    let ImageSampler::Descriptor(sampler) = &image.sampler else {
        panic!("底圖要自己指定取樣方式");
    };
    assert_eq!(sampler.mag_filter, ImageFilterMode::Linear);
    assert_eq!(sampler.min_filter, ImageFilterMode::Linear);
    assert_eq!(sampler.mipmap_filter, ImageFilterMode::Linear);
    assert_eq!(sampler.address_mode_u, ImageAddressMode::ClampToEdge);
    assert_eq!(sampler.address_mode_v, ImageAddressMode::ClampToEdge);
}

#[test]
fn the_smaller_copies_are_the_picture_halved_twice() {
    // 8 × 4 px 的圖：左半紅、右半藍，各 4 × 4
    let bounds = MapBounds {
        min_x: 0.0,
        max_x: 2.0,
        min_z: 0.0,
        max_z: 1.0,
    };
    let shapes = [
        Shape {
            rect: Rect::new(0.0, 0.0, 1.0, 1.0),
            color: RED,
        },
        Shape {
            rect: Rect::new(1.0, 0.0, 2.0, 1.0),
            color: BLUE,
        },
    ];
    let image = MapPicture::paint(&bounds, &shapes).into_image();
    let data = image.data.as_deref().expect("有像素");
    let (red, blue) = ([255_u8, 0, 0, 255], [0_u8, 0, 255, 255]);
    // 第一層 4 × 2：每列兩紅兩藍；第二層 2 × 1：一紅一藍
    let half = [red, red, blue, blue, red, red, blue, blue].concat();
    let quarter = [red, blue].concat();
    assert_eq!(&data[8 * 4 * 4..], [half, quarter].concat().as_slice());
}

#[test]
fn the_smallest_copy_covers_the_farthest_minimap_scale() {
    // 小地圖拉到最遠時，一個 UI px 橫跨幾個底圖像素；最小的那層要縮到那麼小，轉動時才不會閃
    let picture_px_per_ui_px = PICTURE_PX_PER_M / MINIMAP_SCALES[0];
    let image = map_picture(&ximending_layout()).into_image();
    let smallest = 2.0_f32.powi(image.texture_descriptor.mip_level_count as i32 - 1);
    assert_eq!(picture_px_per_ui_px, 4.0);
    assert_eq!(smallest, picture_px_per_ui_px);
}
