//! 新西門町的規則檢查：不開視窗、照遊戲的順序跑真的啟動系統，檢查生成出來的世界有沒有擺錯
//!
//! 位置都是從地圖資料推算的，這裡不釘死任何座標，只檢查「不該發生的事」：
//! 建築互相重疊或壓到路、東西生在建築裡或邊界外、招牌沒貼在牆上、行人走不到的路徑點

use bevy::prelude::*;
use bevy_rapier3d::prelude::Collider;

use super::components::{FullMapContainer, MinimapContainer};
use crate::ai::CoverPoint;
use crate::environment::DestructibleId;
use crate::pedestrian::{PathfindingGrid, PedestrianPaths, PointsOfInterest};
use crate::world::{
    lamppost_points, rects_overlap, segment_rect, Building, MapLayout, StreetFurniture, StreetLight,
};

/// 東西「在建築裡」的判定留一點餘裕：貼著牆面的（招牌、櫥窗玻璃）不算
const INSIDE_MARGIN: f32 = 0.05;

/// UI 用的一次性系統：直接呼叫小地圖、大地圖的建立函式（字型給預設 handle 就好）
fn spawn_map_huds(mut commands: Commands, layout: Res<MapLayout>) {
    let font = Handle::<Font>::default();
    super::setup_map::setup_minimap_hud(&mut commands, &font, &layout);
    super::setup_map::setup_full_map(&mut commands, &font, &layout);
}

/// 不開視窗的 App：照遊戲的順序跑地圖相關的啟動系統一次
pub(super) fn built_world() -> App {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, AssetPlugin::default(), TransformPlugin));
    crate::world::install_map(&mut app);
    app.init_asset::<Mesh>()
        .init_asset::<StandardMaterial>()
        .init_asset::<Image>()
        .init_resource::<crate::world::FacadeTextures>()
        .add_systems(
            Startup,
            (
                crate::world::setup_world,
                crate::vehicle::setup_traffic_lights,
                crate::vehicle::spawn_world_traffic_lights
                    .after(crate::vehicle::setup_traffic_lights),
                crate::vehicle::spawn_initial_traffic.after(crate::world::setup_world),
                crate::pedestrian::setup_pathfinding_grid,
                crate::pedestrian::setup_pedestrian_paths,
                crate::environment::setup_world_destructibles,
                spawn_map_huds,
            ),
        );
    app.update();
    app
}

pub(super) fn layout_of(app: &App) -> MapLayout {
    app.world().resource::<MapLayout>().clone()
}

pub(super) fn xz(v: Vec3) -> Vec2 {
    Vec2::new(v.x, v.z)
}

/// 蓋出來的建築與它們的 XZ 外框，用建築實體的碰撞體算（不經地圖資料另外蓋的建築也會算進來）
fn building_rects(app: &mut App) -> Vec<(String, Rect)> {
    let world = app.world_mut();
    world
        .query::<(&Building, &GlobalTransform, &Collider)>()
        .iter(world)
        .map(|(building, global, collider)| {
            let half = collider
                .as_cuboid()
                .unwrap_or_else(|| panic!("{} 的碰撞體不是方塊", building.name))
                .half_extents();
            let center = xz(global.translation());
            (
                building.name.clone(),
                Rect::from_center_half_size(center, Vec2::new(half.x, half.z)),
            )
        })
        .collect()
}

/// 點在哪一棟建築裡面（離牆超過 `INSIDE_MARGIN`）
fn building_containing(buildings: &[(String, Rect)], point: Vec2) -> Option<&str> {
    buildings
        .iter()
        .find(|(_, rect)| rect.inflate(-INSIDE_MARGIN).contains(point))
        .map(|(name, _)| name.as_str())
}

pub(super) fn on_a_road(layout: &MapLayout, point: Vec2) -> bool {
    layout
        .segments
        .iter()
        .any(|seg| segment_rect(seg).contains(point))
}

/// 帶著元件 T 的實體的世界位置
pub(super) fn positions_of<T: Component>(app: &mut App) -> Vec<Vec3> {
    let world = app.world_mut();
    world
        .query_filtered::<&GlobalTransform, With<T>>()
        .iter(world)
        .map(GlobalTransform::translation)
        .collect()
}

#[test]
fn every_landmark_in_the_data_is_built() {
    let mut app = built_world();
    let layout = layout_of(&app);
    let built = building_rects(&mut app);
    for landmark in &layout.buildings {
        assert!(
            built.iter().any(|(name, _)| *name == landmark.name),
            "{} 沒蓋出來",
            landmark.name
        );
    }
}

#[test]
fn every_street_building_in_the_data_is_built() {
    let mut app = built_world();
    let layout = layout_of(&app);
    let world = app.world_mut();
    // 一般建築不掛名字；每一棟的位置和碰撞體大小要和地圖資料一樣
    let built: Vec<(Vec3, Vec3)> = world
        .query::<(&Building, &GlobalTransform, &Collider)>()
        .iter(world)
        .filter(|(building, ..)| building.name.is_empty())
        .map(|(_, transform, collider)| {
            let half = collider.as_cuboid().expect("要是方塊").half_extents();
            (transform.translation(), half * 2.0)
        })
        .collect();
    assert_eq!(built.len(), layout.street_buildings.len());
    assert!(built.len() > 300, "只有 {} 棟", built.len());
    for building in &layout.street_buildings {
        assert!(
            built
                .iter()
                .any(|(pos, size)| pos.distance(building.pos) < 1e-3
                    && size.distance(building.size) < 1e-3),
            "{} 沒有蓋出來",
            building.name
        );
    }
}

#[test]
fn buildings_do_not_overlap_each_other() {
    let mut app = built_world();
    let built = building_rects(&mut app);
    assert!(built.len() >= 2);
    for (i, (a, rect_a)) in built.iter().enumerate() {
        for (b, rect_b) in &built[i + 1..] {
            assert!(!rects_overlap(*rect_a, *rect_b), "{a} 和 {b} 重疊");
        }
    }
}

#[test]
fn buildings_stay_off_the_roads_and_inside_the_bounds() {
    let mut app = built_world();
    let layout = layout_of(&app);
    let area = layout.pedestrian_area();
    for (name, rect) in building_rects(&mut app) {
        for seg in &layout.segments {
            assert!(
                !rects_overlap(rect, segment_rect(seg)),
                "{name} 壓到 {}",
                seg.street
            );
        }
        assert!(
            area.contains(rect.min) && area.contains(rect.max),
            "{name} 超出邊界"
        );
    }
}

#[test]
fn solid_things_stay_inside_the_bounds() {
    // 地面和四面邊界牆以外，有碰撞體的東西都要生在可活動範圍裡
    let mut app = built_world();
    let layout = layout_of(&app);
    let area = layout.pedestrian_area();
    let skip: Vec<Vec3> = layout
        .walls
        .iter()
        .map(|wall| wall.center)
        .chain([layout.ground_center])
        .collect();
    let world = app.world_mut();
    let mut checked = 0;
    for (global, name) in world
        .query_filtered::<(&GlobalTransform, Option<&Name>), With<Collider>>()
        .iter(world)
    {
        let pos = global.translation();
        if skip.iter().any(|s| s.distance(pos) < 0.01) {
            continue;
        }
        checked += 1;
        assert!(area.contains(xz(pos)), "{name:?} 在邊界外：{pos}");
    }
    assert!(checked > 100, "只檢查到 {checked} 個");
}

#[test]
fn neon_signs_hang_on_a_wall() {
    // 招牌中心要在某棟建築的牆外 0.5 m 以內：不懸空、也不埋在牆裡
    let mut app = built_world();
    let buildings = building_rects(&mut app);
    let world = app.world_mut();
    let signs: Vec<(String, Vec2)> = world
        .query::<(&Name, &GlobalTransform)>()
        .iter(world)
        .filter(|(name, _)| name.as_str().starts_with("NeonSign_"))
        .map(|(name, global)| (name.as_str().to_string(), xz(global.translation())))
        .collect();
    assert_eq!(signs.len(), 5);
    for (name, pos) in signs {
        let gap = buildings
            .iter()
            .map(|(_, rect)| signed_distance(*rect, pos))
            .fold(f32::INFINITY, f32::min);
        assert!(gap > 0.0 && gap <= 0.5, "{name} 離最近的牆 {gap} m");
    }
}

#[test]
fn neon_sign_lights_are_outside_the_wall() {
    // 招牌貼著牆掛：它的光源要在牆外（街上那一側），不能落在建築裡
    let mut app = built_world();
    let buildings = building_rects(&mut app);
    let world = app.world_mut();
    let signs: Vec<Entity> = world
        .query::<(Entity, &Name)>()
        .iter(world)
        .filter(|(_, name)| name.as_str().starts_with("NeonSign_"))
        .map(|(entity, _)| entity)
        .collect();
    let lights: Vec<Vec3> = world
        .query_filtered::<(&GlobalTransform, &ChildOf), With<PointLight>>()
        .iter(world)
        .filter(|(_, parent)| signs.contains(&parent.parent()))
        .map(|(global, _)| global.translation())
        .collect();
    assert_eq!(lights.len(), signs.len());
    for pos in lights {
        let gap = buildings
            .iter()
            .map(|(_, rect)| signed_distance(*rect, xz(pos)))
            .fold(f32::INFINITY, f32::min);
        assert!(gap > 0.5, "招牌的燈 {pos} 離牆 {gap} m");
    }
}

#[test]
fn the_police_release_point_is_in_the_open() {
    // 被逮捕後放人的地方：在邊界內、不在任何建築裡
    let mut app = built_world();
    let layout = layout_of(&app);
    let buildings = building_rects(&mut app);
    let pos = crate::world::police_release_position(&layout);
    assert_eq!(building_containing(&buildings, xz(pos)), None);
    assert!(layout.pedestrian_area().contains(xz(pos)));
}

/// 點到外框的有號距離：在外面是正的（到外框的距離），在裡面是負的（到最近一面牆的距離）
fn signed_distance(r: Rect, p: Vec2) -> f32 {
    let gap = (r.min - p).max(p - r.max);
    gap.max(Vec2::ZERO).length() + gap.x.max(gap.y).min(0.0)
}

#[test]
fn signed_distance_is_negative_inside_and_euclidean_outside() {
    let r = Rect::new(0.0, 0.0, 10.0, 10.0);
    assert_eq!(signed_distance(r, Vec2::new(5.0, 2.0)), -2.0);
    assert_eq!(signed_distance(r, Vec2::new(5.0, -3.0)), 3.0);
    assert_eq!(signed_distance(r, Vec2::new(13.0, 14.0)), 5.0);
}

#[test]
fn street_furniture_stands_on_a_street_clear_of_buildings() {
    // 路燈、販賣機、垃圾桶（有碰撞體的街道家具）要在路面上、不在建築裡
    let mut app = built_world();
    let layout = layout_of(&app);
    let buildings = building_rects(&mut app);
    let world = app.world_mut();
    let furniture: Vec<Vec3> = world
        .query_filtered::<&GlobalTransform, (With<StreetFurniture>, With<Collider>)>()
        .iter(world)
        .map(GlobalTransform::translation)
        .collect();
    assert!(furniture.len() > 50, "只有 {} 個", furniture.len());
    for pos in furniture {
        assert!(on_a_road(&layout, xz(pos)), "{pos} 不在路面上");
        assert_eq!(building_containing(&buildings, xz(pos)), None, "{pos}");
    }
}

#[test]
fn one_street_light_per_lamppost_point() {
    let mut app = built_world();
    let layout = layout_of(&app);
    assert_eq!(
        positions_of::<StreetLight>(&mut app).len(),
        lamppost_points(&layout).len()
    );
}

#[test]
fn destructibles_and_cover_points_are_not_inside_buildings() {
    let mut app = built_world();
    let layout = layout_of(&app);
    let area = layout.pedestrian_area();
    let buildings = building_rects(&mut app);
    let destructibles = positions_of::<DestructibleId>(&mut app);
    let covers = positions_of::<CoverPoint>(&mut app);
    assert_eq!(destructibles.len(), 15);
    assert!(covers.len() > 20, "只有 {} 個掩體點", covers.len());
    for pos in destructibles.into_iter().chain(covers) {
        assert_eq!(building_containing(&buildings, xz(pos)), None, "{pos}");
        assert!(area.contains(xz(pos)), "{pos} 在邊界外");
    }
}

#[test]
fn back_alley_clutter_is_off_the_roads() {
    // 後巷的木箱、棧板、金屬桶（不貼牆的可破壞物件）不能擺到路面上擋路；櫥窗玻璃貼在臨街的牆上，不算
    let mut app = built_world();
    let layout = layout_of(&app);
    let glass = crate::world::shop_glass_placements(&layout);
    let park = layout.footprint("電影公園");
    for pos in positions_of::<DestructibleId>(&mut app) {
        let is_glass = glass.iter().any(|(p, _)| xz(*p).distance(xz(pos)) < 0.01);
        if is_glass || park.contains(xz(pos)) {
            continue;
        }
        assert!(!on_a_road(&layout, xz(pos)), "{pos} 在路面上");
    }
}

/// 點所在的那一格可不可以走
fn walkable(grid: &PathfindingGrid, pos: Vec3) -> bool {
    grid.world_to_grid(pos)
        .is_some_and(|(x, z)| grid.is_walkable(x, z))
}

#[test]
fn pedestrian_waypoints_are_walkable() {
    let app = built_world();
    let grid = app.world().resource::<PathfindingGrid>();
    let paths = app.world().resource::<PedestrianPaths>();
    let waypoints: Vec<Vec3> = paths
        .sidewalk_paths
        .iter()
        .flat_map(|path| path.waypoints.iter().copied())
        .collect();
    assert!(waypoints.len() > 200, "只有 {} 個路徑點", waypoints.len());
    for pos in waypoints {
        assert!(walkable(grid, pos), "{pos} 走不到");
    }
}

#[test]
fn points_of_interest_are_walkable() {
    let app = built_world();
    let grid = app.world().resource::<PathfindingGrid>();
    let pois = app.world().resource::<PointsOfInterest>();
    let groups = [
        ("櫥窗", pois.shop_windows.clone()),
        ("長椅", pois.benches.clone()),
        ("拍照點", pois.photo_spots.clone()),
        (
            "庇護點",
            pois.shelters
                .iter()
                .map(|shelter| shelter.position)
                .collect(),
        ),
    ];
    for (kind, points) in groups {
        assert!(!points.is_empty(), "沒有{kind}");
        for pos in points {
            assert!(walkable(grid, pos), "{kind} {pos} 走不到");
        }
    }
}

/// 格子和矩形重疊的部分兩個方向都超過 1 mm
fn cell_overlaps(cell: Rect, rect: Rect) -> bool {
    let overlap = rect.intersect(cell);
    overlap.width() > 1e-3 && overlap.height() > 1e-3
}

#[test]
fn walkable_cells_overlap_a_road_or_plaza_and_are_not_centred_inside_a_building() {
    // 一格只要和某段路面或某塊廣場有重疊就可走；例外是中心落在建築裡的格子（只碰到一點路面、其餘都在緊貼立面線的
    // 建築裡），行人走那一格會走進牆裡，所以不可走。路面和廣場都不碰的格子也不可走
    let app = built_world();
    let layout = layout_of(&app);
    let grid = app.world().resource::<PathfindingGrid>();
    let mut walkable_count = 0;
    let mut blocked_by_building = 0;
    for gz in 0..grid.height {
        for gx in 0..grid.width {
            let center = xz(grid.grid_to_world(gx, gz));
            let cell = Rect::from_center_size(center, Vec2::splat(grid.cell_size));
            let on_road = layout
                .segments
                .iter()
                .any(|seg| cell_overlaps(cell, segment_rect(seg)))
                || layout.plazas.iter().any(|p| cell_overlaps(cell, p.rect));
            let mut solid = layout.buildings.iter().chain(&layout.street_buildings);
            let in_building = solid.any(|building| {
                let rect = building.rect();
                center.cmpgt(rect.min).all() && center.cmplt(rect.max).all()
            });
            assert_eq!(
                grid.is_walkable(gx, gz),
                on_road && !in_building,
                "格子 ({gx}, {gz})（{cell:?}）"
            );
            walkable_count += usize::from(on_road && !in_building);
            blocked_by_building += usize::from(on_road && in_building);
        }
    }
    assert!(
        walkable_count > 10_000,
        "可走的格子只有 {walkable_count} 個"
    );
    // 真的有這種格子（峨嵋停車場西牆貼著昆明街那一排），這條規則才不是空的
    assert!(blocked_by_building > 0);
}

/// 從 start 那一格出發，只走相鄰（上下左右）的可走格子，到得了的所有格子
fn reachable_cells(
    grid: &PathfindingGrid,
    start: Vec3,
) -> std::collections::HashSet<(usize, usize)> {
    reachable_cells_where(grid, start, |_, _| true)
}

/// 同 [`reachable_cells`]，但只走 allowed 也允許的格子
fn reachable_cells_where(
    grid: &PathfindingGrid,
    start: Vec3,
    allowed: impl Fn(usize, usize) -> bool,
) -> std::collections::HashSet<(usize, usize)> {
    let mut seen = std::collections::HashSet::new();
    let Some(first) = grid.world_to_grid(start) else {
        return seen;
    };
    let mut queue = vec![first];
    seen.insert(first);
    while let Some((x, z)) = queue.pop() {
        let neighbours = [
            (x.wrapping_sub(1), z),
            (x + 1, z),
            (x, z.wrapping_sub(1)),
            (x, z + 1),
        ];
        for next in neighbours {
            if grid.is_walkable(next.0, next.1) && allowed(next.0, next.1) && seen.insert(next) {
                queue.push(next);
            }
        }
    }
    seen
}

#[test]
fn the_hanzhong_diagonal_is_walkable_from_emei_to_chengdu_on_plaza_cells_only() {
    // 漢中街過了峨嵋街斜著接到成都路的那一段是一串廣場矩形：只走碰到廣場的格子，從峨嵋街南緣走得到成都路北緣
    let app = built_world();
    let layout = layout_of(&app);
    let grid = app.world().resource::<PathfindingGrid>();
    let edge = |street: &str, pick: fn(Rect) -> f32| -> Vec<f32> {
        let segs = layout.segments.iter().filter(|seg| seg.street == street);
        segs.map(|seg| pick(segment_rect(seg))).collect()
    };
    let steps: Vec<Rect> = layout
        .plazas
        .iter()
        .filter(|p| p.owner == "漢中街斜段" && p.fill == 0)
        .map(|p| p.rect)
        .collect();
    let first = steps
        .iter()
        .min_by(|a, b| a.min.y.total_cmp(&b.min.y))
        .expect("有斜段");
    let last = steps
        .iter()
        .max_by(|a, b| a.max.y.total_cmp(&b.max.y))
        .expect("有斜段");
    let near = |values: &[f32], z: f32| values.iter().any(|v| (v - z).abs() < 0.01);
    assert!(
        near(&edge("峨嵋街", |r| r.max.y), first.min.y),
        "{first:?} 沒接到峨嵋街"
    );
    assert!(
        near(&edge("成都路", |r| r.min.y), last.max.y),
        "{last:?} 沒接到成都路"
    );
    let start = Vec3::new(first.center().x, 0.0, first.min.y + 0.25);
    let goal = Vec3::new(last.center().x, 0.0, last.max.y - 0.25);
    let on_plaza = |gx: usize, gz: usize| {
        let cell =
            Rect::from_center_size(xz(grid.grid_to_world(gx, gz)), Vec2::splat(grid.cell_size));
        layout.plazas.iter().any(|p| cell_overlaps(cell, p.rect))
    };
    let reachable = reachable_cells_where(grid, start, on_plaza);
    let goal_cell = grid.world_to_grid(goal).expect("在網格裡");
    assert!(
        reachable.contains(&goal_cell),
        "走得到 {} 格，沒到成都路",
        reachable.len()
    );
}

#[test]
fn every_waypoint_and_point_of_interest_can_be_walked_to_from_the_spawn() {
    // 可走的格子連成一片：從出生點走得到每一個行人路徑點和興趣點（不只是那一格本身可走）
    let app = built_world();
    let layout = layout_of(&app);
    let grid = app.world().resource::<PathfindingGrid>();
    let paths = app.world().resource::<PedestrianPaths>();
    let pois = app.world().resource::<PointsOfInterest>();
    let spawn = Vec3::new(layout.spawn.x, 0.0, layout.spawn.y);
    let reachable = reachable_cells(grid, spawn);
    assert!(reachable.len() > 10_000, "只走得到 {} 格", reachable.len());
    let targets = paths
        .sidewalk_paths
        .iter()
        .flat_map(|path| path.waypoints.iter().copied())
        .chain(pois.shop_windows.iter().copied())
        .chain(pois.benches.iter().copied())
        .chain(pois.photo_spots.iter().copied())
        .chain(pois.shelters.iter().map(|shelter| shelter.position));
    for pos in targets {
        let cell = grid.world_to_grid(pos).expect("在網格裡");
        assert!(reachable.contains(&cell), "從出生點走不到 {pos}");
    }
}

#[test]
fn both_maps_are_built() {
    let mut app = built_world();
    assert_eq!(positions_of::<MinimapContainer>(&mut app).len(), 1);
    assert_eq!(positions_of::<FullMapContainer>(&mut app).len(), 1);
}

#[test]
fn the_full_map_credits_openstreetmap() {
    // 街道與地標輪廓換算自 OpenStreetMap，授權要求在用到它的地方標示來源
    let mut app = built_world();
    let world = app.world_mut();
    let credits = world
        .query::<&Text>()
        .iter(world)
        .filter(|text| text.as_str() == super::setup_map::MAP_DATA_CREDIT)
        .count();
    assert_eq!(credits, 1);
    assert!(super::setup_map::MAP_DATA_CREDIT.contains("© OpenStreetMap contributors"));
}

#[test]
fn the_world_is_the_same_every_time_it_is_built() {
    // 位置都由資料推算，沒有亂數：建兩次，每一個有碰撞體的東西位置都一樣
    let positions = |app: &mut App| {
        let world = app.world_mut();
        let mut all: Vec<[i64; 3]> = world
            .query_filtered::<&GlobalTransform, With<Collider>>()
            .iter(world)
            .map(|global| {
                global
                    .translation()
                    .to_array()
                    .map(|v| (v * 1000.0).round() as i64)
            })
            .collect();
        all.sort_unstable();
        all
    };
    assert_eq!(positions(&mut built_world()), positions(&mut built_world()));
}

#[test]
fn ground_and_road_surfaces_lie_where_things_stand() {
    // 角色、行人、車輪站在物理地面的頂面上。看得到的地面與路面（大片的水平平面）都要貼著那個高度：
    // 低不超過 2 cm、高不超過 3 cm，不然站在上面的東西看起來會浮著或陷進去
    let mut app = built_world();
    let layout = layout_of(&app);
    let top = layout.ground_center.y + layout.ground_collider_half_extents.y;
    let world = app.world_mut();
    let mut surfaces = world.query::<(&Mesh3d, &GlobalTransform)>();
    let meshes = world.resource::<Assets<Mesh>>();
    let mut count = 0;
    let mut off: Vec<i32> = Vec::new();
    for (mesh, transform) in surfaces.iter(world) {
        let Some(positions) = meshes
            .get(&mesh.0)
            .and_then(|m| m.attribute(Mesh::ATTRIBUTE_POSITION))
            .and_then(bevy::mesh::VertexAttributeValues::as_float3)
        else {
            continue;
        };
        let (mut min, mut max) = (Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY));
        for p in positions {
            min = min.min(Vec3::from(*p));
            max = max.max(Vec3::from(*p));
        }
        let size = max - min;
        // 大片的水平平面：沒有厚度、兩邊都至少 2 m
        if size.y.abs() > 1e-4 || size.x < 2.0 || size.z < 2.0 {
            continue;
        }
        count += 1;
        let y = transform.translation().y;
        if !(top - 0.02 - 1e-4..=top + 0.03 + 1e-4).contains(&y) {
            #[allow(clippy::cast_possible_truncation)]
            let centimetres = (y * 100.0).round() as i32;
            if !off.contains(&centimetres) {
                off.push(centimetres);
            }
        }
    }
    assert!(count >= 30, "只找到 {count} 片");
    off.sort_unstable();
    assert_eq!(
        off,
        Vec::<i32>::new(),
        "這些高度（公分）的地面沒有貼著物理地面的頂面（{top} m）"
    );
}

#[test]
fn road_layers_stack_in_a_fixed_order() {
    use crate::world::{MARKING_THICKNESS, PAVING_LIFT, ROAD_Y, SIDEWALK_LIFT, ZEBRA_TOP};
    // 由下往上：地面平板、柏油、車道標線、斑馬線、人行道、徒步區鋪面。上面的蓋住下面的，
    // 順序錯了會整片被蓋掉（例如斑馬線畫到人行道上、地面蓋住柏油）
    let mut app = built_world();
    let world = app.world_mut();
    let mut meshes_query = world.query::<(&Mesh3d, &GlobalTransform)>();
    let meshes = world.resource::<Assets<Mesh>>();
    // 大片水平平面出現過的高度、窄條（路緣石、分隔島的綠帶這種有一邊不到 2 m 的水平面）出現過的高度、
    // 薄薄一片的標線頂面（都取到 0.1 mm）
    let mut planes: Vec<i32> = Vec::new();
    let mut strips: Vec<i32> = Vec::new();
    let (mut lowest_marking, mut highest_marking) = (f32::INFINITY, f32::NEG_INFINITY);
    for (mesh, transform) in meshes_query.iter(world) {
        let Some(positions) = meshes
            .get(&mesh.0)
            .and_then(|m| m.attribute(Mesh::ATTRIBUTE_POSITION))
            .and_then(bevy::mesh::VertexAttributeValues::as_float3)
        else {
            continue;
        };
        let (mut min, mut max) = (Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY));
        for p in positions {
            min = min.min(Vec3::from(*p));
            max = max.max(Vec3::from(*p));
        }
        let size = max - min;
        let y = transform.translation().y;
        #[allow(clippy::cast_possible_truncation)]
        let tenth_mm = (y * 10_000.0).round() as i32;
        if size.y.abs() < 1e-4 && size.x >= 2.0 && size.z >= 2.0 {
            if !planes.contains(&tenth_mm) {
                planes.push(tenth_mm);
            }
        } else if size.y.abs() < 1e-4 && size.x > 0.0 && size.z > 0.0 {
            if !strips.contains(&tenth_mm) {
                strips.push(tenth_mm);
            }
        } else if (size.y - MARKING_THICKNESS).abs() < 1e-4 && size.x.max(size.z) >= 2.0 {
            lowest_marking = lowest_marking.min(y - size.y / 2.0);
            highest_marking = highest_marking.max(y + size.y / 2.0);
        }
    }
    planes.sort_unstable();
    #[allow(clippy::cast_possible_truncation)]
    let expected: Vec<i32> = [
        ROAD_Y - 0.01,
        ROAD_Y,
        ROAD_Y + SIDEWALK_LIFT,
        ROAD_Y + PAVING_LIFT,
    ]
    .map(|y| (y * 10_000.0).round() as i32)
    .to_vec();
    assert_eq!(
        planes, expected,
        "地面平板、柏油、人行道、鋪面的高度（0.1 mm）"
    );
    assert!(
        expected.windows(2).all(|pair| pair[0] < pair[1]),
        "{expected:?}"
    );
    // 窄條只出現在人行道與鋪面兩層：路緣石、分隔島和人行道同高，蓋過斑馬線與積水；
    // 鋪面那一層的是徒步廣場的補縫（只補到 6 m，最窄 0.05 m），已經扣掉路，不會蓋到路上的東西
    strips.sort_unstable();
    assert_eq!(strips, [expected[2], expected[3]], "窄條的高度（0.1 mm）");
    // 標線都在柏油上面、人行道下面；斑馬線蓋在車道標線上面
    assert!(
        lowest_marking > ROAD_Y + 0.002,
        "最低的標線底在 {lowest_marking}"
    );
    assert!(
        highest_marking < ROAD_Y + SIDEWALK_LIFT - 0.002,
        "最高的標線頂在 {highest_marking}"
    );
    assert!((highest_marking - (ROAD_Y + ZEBRA_TOP)).abs() < 1e-4);
}

#[test]
fn every_road_surface_and_marking_is_built_where_the_layout_puts_it() {
    use crate::world::{
        SurfaceKind, LANE_LINE_TOP, MARKING_THICKNESS, PAVING_LIFT, ROAD_Y, SIDEWALK_LIFT,
    };
    use std::collections::HashMap;
    // 拼出來的每塊路面、每條標線、每塊徒步廣場都要生成一片 mesh：水平範圍一樣（取到 mm），頂面在它那一種的高度
    // （取到 0.1 mm）：柏油、人行道與路緣石與分隔島、鋪面（徒步街與廣場）；標線頂面在柏油上 LANE_LINE_TOP
    #[allow(clippy::cast_possible_truncation)]
    let key = |rect: Rect, top: f32| {
        let mm = |v: f32| (f64::from(v) * 1000.0).round() as i64;
        let tenth_mm = (f64::from(top) * 10_000.0).round() as i64;
        (
            mm(rect.min.x),
            mm(rect.min.y),
            mm(rect.max.x),
            mm(rect.max.y),
            tenth_mm,
        )
    };
    let mut app = built_world();
    let layout = layout_of(&app);
    let mut expected: HashMap<_, usize> = HashMap::new();
    for surface in layout.road_surfaces() {
        let lift = match surface.kind {
            SurfaceKind::Carriageway => 0.0,
            SurfaceKind::Sidewalk | SurfaceKind::Curb | SurfaceKind::Island => SIDEWALK_LIFT,
            SurfaceKind::Paving => PAVING_LIFT,
        };
        *expected
            .entry(key(surface.rect, ROAD_Y + lift))
            .or_default() += 1;
    }
    for marking in layout.lane_markings() {
        *expected
            .entry(key(marking.rect, ROAD_Y + LANE_LINE_TOP))
            .or_default() += 1;
    }
    assert!(
        layout.plazas.len() > 8,
        "只有 {} 塊廣場",
        layout.plazas.len()
    );
    for plaza in &layout.plazas {
        *expected
            .entry(key(plaza.rect, ROAD_Y + PAVING_LIFT))
            .or_default() += 1;
    }
    let world = app.world_mut();
    let mut meshes_query = world.query::<(&Mesh3d, &GlobalTransform)>();
    let meshes = world.resource::<Assets<Mesh>>();
    let mut built: HashMap<_, usize> = HashMap::new();
    for (mesh, transform) in meshes_query.iter(world) {
        let Some(positions) = meshes
            .get(&mesh.0)
            .and_then(|m| m.attribute(Mesh::ATTRIBUTE_POSITION))
            .and_then(bevy::mesh::VertexAttributeValues::as_float3)
        else {
            continue;
        };
        let (mut min, mut max) = (Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY));
        for p in positions {
            min = min.min(Vec3::from(*p));
            max = max.max(Vec3::from(*p));
        }
        // 路面是平面、標線是 MARKING_THICKNESS 厚的薄片，都沒有旋轉
        if (max.y - min.y) > MARKING_THICKNESS + 1e-4 {
            continue;
        }
        let at = transform.translation();
        let rect = Rect::new(at.x + min.x, at.z + min.z, at.x + max.x, at.z + max.z);
        *built.entry(key(rect, at.y + max.y)).or_default() += 1;
    }
    let missing: Vec<_> = expected
        .iter()
        .filter(|(k, n)| built.get(*k).copied().unwrap_or(0) < **n)
        .map(|(k, n)| format!("{k:?} 要 {n} 片"))
        .collect();
    assert!(
        missing.is_empty(),
        "沒生成在該在的位置、高度（{} 種）：{:#?}",
        missing.len(),
        &missing[..missing.len().min(10)]
    );
}

#[test]
fn the_player_stands_on_the_ground_at_spawn_respawn_and_exit() {
    use crate::player::{Player, PlayerConfig};
    use crate::world::{PLAYER_RESPAWN_Y, ROAD_Y};
    // 玩家碰撞體的底要貼著物理地面的頂面：生成時插在地面裡的話，角色控制器不會把它推出來，
    // 腳就一直埋在路面下
    let mut app = built_world();
    let world = app.world_mut();
    let (y, bottom) = world
        .query_filtered::<(&Transform, &Collider), With<Player>>()
        .iter(world)
        .map(|(transform, collider)| {
            let y = transform.translation.y;
            (y, y + collider.raw.compute_local_aabb().mins.y)
        })
        .next()
        .expect("有玩家");
    assert!((bottom - ROAD_Y).abs() < 0.03, "碰撞體底在 {bottom}");
    // 重生、下車時放回同一個高度
    assert!(
        (PLAYER_RESPAWN_Y - y).abs() < 1e-3,
        "重生在 {PLAYER_RESPAWN_Y}"
    );
    let exit = PlayerConfig::default().interaction.exit_ground_offset;
    assert!((exit - y).abs() < 1e-3, "下車在 {exit}");
}
