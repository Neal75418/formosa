//! 地標的門面跟著正面轉：碰撞體外框還是地圖資料的外框，裝飾跟著轉到正面

use super::*;
use crate::world::{Door, InteriorSpace, Side};
use bevy::camera::primitives::MeshAabb;

/// 角度、位置的容許誤差
const EPS: f32 = 1e-3;

/// 每種造型各一個會派發到它的名字；通用建築三種外型各一個
fn style_names() -> Vec<String> {
    let mut names: Vec<String> = [
        "萬年大樓",
        "Don Don Donki",
        "成品生活",
        "H&M",
        "in87 影城",
        "Just Sleep",
        "湯姆熊",
        "TATTOO",
        "麥當勞",
        "全家便利商店",
        "潮牌",
        "夾娃娃機",
        "大創",
        "峨嵋停車場",
    ]
    .map(String::from)
    .to_vec();
    for shape in 0..3 {
        let name = (0..1000)
            .map(|i| format!("一般樓{i}"))
            .find(|n| generic_shape_for(n) == shape)
            .expect("找得到這種外型的名字");
        names.push(name);
    }
    let styles: Vec<_> = names
        .iter()
        .map(|n| std::mem::discriminant(&match_building_type(n)))
        .collect();
    for (i, style) in styles.iter().enumerate() {
        let repeats = styles[..i].contains(style);
        assert!(
            !repeats || matches!(match_building_type(&names[i]), BuildingStyle::Generic),
            "{} 和前面的名字是同一種造型",
            names[i]
        );
    }
    names
}

/// 面寬 16、進深 12、高 21 的地標，正面朝 facing（朝東西時世界 X、Z 對調）
fn placed(name: &str, facing: Side) -> PlacedBuilding {
    let (width, depth) = (16.0, 12.0);
    let size = match facing {
        Side::East | Side::West => Vec3::new(depth, 21.0, width),
        Side::North | Side::South => Vec3::new(width, 21.0, depth),
    };
    PlacedBuilding {
        name: name.to_string(),
        pos: Vec3::new(30.0, 10.5, -40.0),
        size,
        facing,
        front_road: None,
    }
}

/// 不開視窗蓋一棟地標（`GlobalTransform` 已經傳好）
fn built(building: PlacedBuilding) -> App {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, AssetPlugin::default(), TransformPlugin))
        .init_asset::<Mesh>()
        .init_asset::<StandardMaterial>()
        .init_asset::<Image>()
        .add_systems(
            Startup,
            move |mut commands: Commands,
                  mut meshes: ResMut<Assets<Mesh>>,
                  mut materials: ResMut<Assets<StandardMaterial>>| {
                spawn_rich_building(&mut commands, &mut meshes, &mut materials, &building);
            },
        );
    app.update();
    app
}

/// 地標本體：位置、旋轉與碰撞體
fn root(app: &mut App) -> (GlobalTransform, Collider) {
    let world = app.world_mut();
    let roots: Vec<_> = world
        .query_filtered::<(&GlobalTransform, &Collider), With<Building>>()
        .iter(world)
        .map(|(global, collider)| (*global, collider.clone()))
        .collect();
    assert_eq!(roots.len(), 1, "一棟地標只有一個本體");
    roots.into_iter().next().unwrap()
}

/// 一個子實體相對本體中心的世界位移、世界旋轉與 mesh 的半邊長
#[derive(Debug, Clone, Copy)]
struct Part {
    offset: Vec3,
    rotation: Quat,
    half_extents: Vec3,
}

fn parts(app: &mut App) -> Vec<Part> {
    let center = root(app).0.translation();
    let world = app.world_mut();
    let found: Vec<(GlobalTransform, Handle<Mesh>)> = world
        .query_filtered::<(&GlobalTransform, &Mesh3d), With<ChildOf>>()
        .iter(world)
        .map(|(global, mesh)| (*global, mesh.0.clone()))
        .collect();
    let meshes = world.resource::<Assets<Mesh>>();
    found
        .into_iter()
        .map(|(global, mesh)| Part {
            offset: global.translation() - center,
            rotation: global.rotation(),
            half_extents: meshes
                .get(&mesh)
                .and_then(MeshAabb::compute_aabb)
                .map(|aabb| Vec3::from(aabb.half_extents))
                .expect("子實體有 mesh"),
        })
        .collect()
}

fn same_place(a: &Part, b: &Part) -> bool {
    a.offset.distance(b.offset) < EPS
        && a.rotation.angle_between(b.rotation) < EPS
        && a.half_extents.distance(b.half_extents) < EPS
}

fn turn(facing: Side) -> Quat {
    Quat::from_rotation_y(facing.yaw())
}

#[test]
fn every_landmark_style_fills_exactly_its_rect_whichever_way_it_faces() {
    for name in style_names() {
        for facing in Side::ALL {
            let building = placed(&name, facing);
            let mut app = built(building.clone());
            let (global, collider) = root(&mut app);
            let got = collider_footprint(&collider, &global);
            let want = building.rect();
            assert!(
                got.min.distance(want.min) < EPS && got.max.distance(want.max) < EPS,
                "{name} 朝 {facing:?}：碰撞體外框 {got:?}，地圖資料 {want:?}"
            );
        }
    }
}

#[test]
fn every_landmark_style_turns_as_one_piece_towards_its_front() {
    // 朝南的樣子轉 yaw 之後，就是朝那一面的樣子：本體轉、每個子實體跟著轉
    for name in style_names() {
        let south = parts(&mut built(placed(&name, Side::South)));
        let plain_box = matches!(match_building_type(&name), BuildingStyle::Generic)
            && generic_shape_for(&name) == 0;
        assert!(plain_box || !south.is_empty(), "{name} 沒有子實體");
        for facing in Side::ALL {
            let mut app = built(placed(&name, facing));
            let rotation = root(&mut app).0.rotation();
            assert!(
                rotation.angle_between(turn(facing)) < EPS,
                "{name} 朝 {facing:?}：本體旋轉 {rotation:?}"
            );
            let mut got = parts(&mut app);
            assert_eq!(got.len(), south.len(), "{name} 朝 {facing:?}");
            for part in &south {
                let want = Part {
                    offset: turn(facing) * part.offset,
                    rotation: turn(facing) * part.rotation,
                    ..*part
                };
                let index = got.iter().position(|p| same_place(p, &want));
                assert!(
                    index.is_some(),
                    "{name} 朝 {facing:?}：找不到轉過去的 {want:?}"
                );
                got.swap_remove(index.unwrap());
            }
        }
    }
}

#[test]
fn wannien_corner_tower_and_billboard_stand_on_its_front() {
    for facing in Side::ALL {
        let building = placed("萬年大樓", facing);
        let size = building.front_size();
        let outward = turn(facing) * Vec3::Z;
        let right = turn(facing) * Vec3::X;
        let all = parts(&mut built(building));
        let radius = size.x.min(size.z) * 0.4;
        let tower = all
            .iter()
            .find(|p| (p.half_extents.y - size.y * 1.1 / 2.0).abs() < EPS)
            .expect("有轉角圓柱");
        assert!(
            (tower.offset.dot(outward) - (size.z / 2.0 - radius)).abs() < EPS
                && (tower.offset.dot(right) - (size.x / 2.0 - radius)).abs() < EPS,
            "朝 {facing:?}：圓柱在 {}",
            tower.offset
        );
        let billboard = all
            .iter()
            .find(|p| (p.half_extents.y - size.y * 0.3).abs() < EPS)
            .expect("有大型看板");
        assert!(
            (billboard.offset.dot(outward) - (size.z / 2.0 * 0.9 + 0.3)).abs() < EPS,
            "朝 {facing:?}：看板在 {}",
            billboard.offset
        );
    }
}

#[test]
fn cinema_posters_hang_side_by_side_on_its_front() {
    for facing in Side::ALL {
        let building = placed("in87 影城", facing);
        let size = building.front_size();
        let outward = turn(facing) * Vec3::Z;
        let right = turn(facing) * Vec3::X;
        let posters: Vec<Part> = parts(&mut built(building))
            .into_iter()
            .filter(|p| (p.half_extents.z - 0.1).abs() < EPS)
            .collect();
        assert_eq!(posters.len(), 3, "朝 {facing:?}：三張海報");
        let mut across: Vec<f32> = posters.iter().map(|p| p.offset.dot(right)).collect();
        across.sort_by(f32::total_cmp);
        for (got, want) in across.iter().zip([-size.x / 3.0, 0.0, size.x / 3.0]) {
            assert!(
                (got - want).abs() < EPS,
                "朝 {facing:?}：海報沿正面在 {across:?}"
            );
        }
        for poster in &posters {
            assert!(
                (poster.offset.dot(outward) - (size.z / 2.0 + 0.2)).abs() < EPS,
                "朝 {facing:?}：海報在 {}",
                poster.offset
            );
        }
    }
}

#[test]
fn twin_towers_stand_side_by_side_along_the_front() {
    let twin = style_names()
        .into_iter()
        .find(|n| {
            matches!(match_building_type(n), BuildingStyle::Generic) && generic_shape_for(n) == 2
        })
        .unwrap();
    for facing in Side::ALL {
        let building = placed(&twin, facing);
        let width = building.front_size().x;
        let outward = turn(facing) * Vec3::Z;
        let right = turn(facing) * Vec3::X;
        let towers = parts(&mut built(building));
        assert_eq!(towers.len(), 2, "朝 {facing:?}：兩座塔");
        let mut across: Vec<f32> = towers.iter().map(|t| t.offset.dot(right)).collect();
        across.sort_by(f32::total_cmp);
        assert!(
            (across[0] + width * 0.25).abs() < EPS && (across[1] - width * 0.25).abs() < EPS,
            "朝 {facing:?}：塔沿正面在 {across:?}"
        );
        for tower in &towers {
            assert!(
                tower.offset.dot(outward).abs() < EPS,
                "朝 {facing:?}：塔前後不置中 {}",
                tower.offset
            );
        }
    }
}

#[test]
fn the_convenience_store_door_and_entrance_are_on_its_front() {
    for facing in Side::ALL {
        let building = placed("全家便利商店", facing);
        let size = building.front_size();
        let mut app = built(building.clone());
        let world = app.world_mut();
        let doors: Vec<(Transform, f32)> = world
            .query::<(&Transform, &Door)>()
            .iter(world)
            .map(|(t, door)| (*t, door.closed_yaw))
            .collect();
        assert_eq!(doors.len(), 1);
        let (door, closed_yaw) = doors[0];
        // 只比水平位置：這條管門跟著正面轉，門離地多高不歸它管
        let want = building.pos + turn(facing) * Vec3::new(0.0, 0.0, size.z / 2.0 + 0.3);
        assert!(
            door.translation.xz().distance(want.xz()) < EPS,
            "朝 {facing:?}：門在 {}，應在 {want} 的正上下方",
            door.translation
        );
        assert!(
            door.rotation.angle_between(turn(facing)) < EPS,
            "朝 {facing:?}：門的旋轉 {:?}",
            door.rotation
        );
        assert!(
            Quat::from_rotation_y(closed_yaw).angle_between(turn(facing)) < EPS,
            "朝 {facing:?}：門記得的關門角度 {closed_yaw}"
        );
        let entrances: Vec<Vec3> = world
            .query::<&InteriorSpace>()
            .iter(world)
            .map(|interior| interior.entrance_position)
            .collect();
        assert_eq!(entrances.len(), 1);
        let outward = turn(facing) * Vec3::Z;
        assert!(
            ((entrances[0] - building.pos).dot(outward) - (size.z / 2.0 + 0.8)).abs() < EPS,
            "朝 {facing:?}：入口在 {}",
            entrances[0]
        );
    }
}

#[test]
fn the_full_front_wall_reaches_the_top_of_the_part_spanning_the_whole_front() {
    // 本體（底座）的 mesh 頂就是整面牆的頂：通用造型的階梯、雙塔，上半部比外框窄
    for name in style_names() {
        let building = placed(&name, Side::South);
        let ground = building.pos.y - building.size.y / 2.0;
        let mut app = built(building.clone());
        let world = app.world_mut();
        let (global, mesh) = world
            .query_filtered::<(&GlobalTransform, &Mesh3d), With<Building>>()
            .single(world)
            .map(|(global, mesh)| (*global, mesh.0.clone()))
            .unwrap();
        let aabb = world
            .resource::<Assets<Mesh>>()
            .get(&mesh)
            .and_then(MeshAabb::compute_aabb)
            .unwrap();
        let top = global.translation().y + aabb.center.y + aabb.half_extents.y - ground;
        let want = full_front_wall_height(&building);
        assert!(
            (top - want).abs() < EPS,
            "{name}：本體頂離地 {top}，整面牆高 {want}"
        );
    }
}

#[test]
fn the_upper_parts_of_stepped_and_twin_buildings_sit_on_the_base_and_reach_the_full_height() {
    for name in style_names()
        .into_iter()
        .filter(|n| matches!(match_building_type(n), BuildingStyle::Generic))
        .filter(|n| generic_shape_for(n) != 0)
    {
        let building = placed(&name, Side::South);
        let ground = building.pos.y - building.size.y / 2.0;
        let base_top = ground + full_front_wall_height(&building);
        let full_top = ground + building.size.y;
        let mut app = built(building);
        let center = root(&mut app).0.translation().y;
        let upper = parts(&mut app);
        assert!(!upper.is_empty(), "{name} 沒有上半部");
        for part in upper {
            let bottom = center + part.offset.y - part.half_extents.y;
            let top = center + part.offset.y + part.half_extents.y;
            assert!(
                (bottom - base_top).abs() < EPS && (top - full_top).abs() < EPS,
                "{name}：上半部 {bottom}～{top}，應從底座頂 {base_top} 到 {full_top}"
            );
        }
    }
}
