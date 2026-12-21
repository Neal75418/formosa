//! 新西門町的規則檢查（車與號誌）：生成出來的車停在哪裡、貼不貼地，號誌數量，
//! NPC 車的避障射線看得到什麼。共用的啟動流程與工具在 `map_rules`

use bevy::prelude::*;
use bevy_rapier3d::prelude::Collider;

use super::map_rules::{built_world, layout_of, on_a_road, positions_of, xz};
use crate::vehicle::{NpcVehicle, TrafficLight, Vehicle, INITIAL_TRAFFIC};
use crate::world::{StreetFurniture, SurfaceKind};

#[test]
fn vehicles_start_on_a_road() {
    let mut app = built_world();
    let layout = layout_of(&app);
    let vehicles = positions_of::<Vehicle>(&mut app);
    // 出生點旁的機車、汽車，加上每條 NPC 路線一台
    assert_eq!(vehicles.len(), 2 + layout.routes.len());
    for pos in vehicles {
        assert!(on_a_road(&layout, xz(pos)), "{pos} 不在路面上");
    }
    // NPC 車生在車行道上，不在人行道、路緣石或分隔島上（出生點旁停著的兩台在徒步街）
    let surfaces = layout.road_surfaces();
    let npc_cars = positions_of::<NpcVehicle>(&mut app);
    assert_eq!(npc_cars.len(), layout.routes.len());
    for pos in npc_cars {
        let kinds: Vec<SurfaceKind> = surfaces
            .iter()
            .filter(|s| s.rect.contains(xz(pos)))
            .map(|s| s.kind)
            .collect();
        assert_eq!(kinds, [SurfaceKind::Carriageway], "NPC 車 {pos}");
    }
}

#[test]
fn every_npc_car_waits_on_the_first_corner_of_its_route_facing_the_next() {
    let mut app = built_world();
    let layout = layout_of(&app);
    let world = app.world_mut();
    // (位置, 車頭方向, 車種, 路線的點, 正要去第幾個點)
    let cars: Vec<_> = world
        .query::<(&Transform, &Vehicle, &NpcVehicle)>()
        .iter(world)
        .map(|(transform, vehicle, npc)| {
            (
                transform.translation,
                transform.forward().as_vec3(),
                vehicle.vehicle_type,
                npc.waypoints.to_vec(),
                npc.current_wp_index,
            )
        })
        .collect();
    assert_eq!(cars.len(), INITIAL_TRAFFIC.len());
    for (name, vehicle_type, _) in INITIAL_TRAFFIC {
        let points = &layout.route(name).points;
        let (pos, forward, spawned_type, _, target) = cars
            .iter()
            .find(|(.., waypoints, _)| waypoints == points)
            .unwrap_or_else(|| panic!("{name} 沒有車"));
        assert_eq!(*spawned_type, vehicle_type, "{name} 的車種");
        assert!(
            xz(*pos).distance(xz(points[0])) < 0.01,
            "{name} 的車在 {pos}，不在第一個轉角 {}",
            points[0]
        );
        assert_eq!(*target, 1, "{name} 的車要先開往第二個轉角");
        let to_next = (points[1] - points[0]).normalize();
        assert!(
            forward.dot(to_next) > 0.999,
            "{name} 的車頭朝 {forward}，第二個轉角在 {to_next} 的方向"
        );
    }
}

#[test]
fn four_traffic_lights_per_signal_junction() {
    let mut app = built_world();
    let layout = layout_of(&app);
    assert_eq!(
        positions_of::<TrafficLight>(&mut app).len(),
        layout.signals.len() * 4
    );
}

/// root 與它底下所有 mesh 的頂點裡，世界座標最低的高度
fn lowest_visible_point(world: &World, root: Entity) -> f32 {
    let meshes = world.resource::<Assets<Mesh>>();
    let mut lowest = f32::INFINITY;
    let mut stack = vec![root];
    while let Some(entity) = stack.pop() {
        if let Some(children) = world.get::<Children>(entity) {
            stack.extend(children.iter());
        }
        let (Some(mesh), Some(global)) = (
            world.get::<Mesh3d>(entity),
            world.get::<GlobalTransform>(entity),
        ) else {
            continue;
        };
        let Some(positions) = meshes
            .get(&mesh.0)
            .and_then(|m| m.attribute(Mesh::ATTRIBUTE_POSITION))
            .and_then(bevy::mesh::VertexAttributeValues::as_float3)
        else {
            continue;
        };
        for p in positions {
            lowest = lowest.min(global.transform_point(Vec3::from(*p)).y);
        }
    }
    lowest
}

#[test]
fn vehicles_sit_on_the_ground_wheels_and_collider() {
    // 每台車看得到的最低點（輪底）要貼著物理地面的頂面，不陷進去也不浮著（±3 cm）。
    // 碰撞體的底也要在同一個高度：玩家上車後車子改由物理接手，會落在碰撞體的底上
    let mut app = built_world();
    let layout = layout_of(&app);
    let top = layout.ground_center.y + layout.ground_collider_half_extents.y;
    let world = app.world_mut();
    let vehicles: Vec<(Entity, String, f32)> = world
        .query::<(Entity, &Vehicle, &GlobalTransform, &Collider)>()
        .iter(world)
        .map(|(entity, vehicle, global, collider)| {
            let half = collider.as_cuboid().expect("要是方塊").half_extents();
            (
                entity,
                format!("{:?}", vehicle.vehicle_type),
                global.translation().y - half.y,
            )
        })
        .collect();
    assert!(
        vehicles.len() > INITIAL_TRAFFIC.len(),
        "{} 台",
        vehicles.len()
    );
    let mut wrong: Vec<String> = Vec::new();
    for (entity, kind, collider_bottom) in vehicles {
        let lowest = lowest_visible_point(world, entity);
        if (collider_bottom - top).abs() > 0.03 || (lowest - top).abs() > 0.03 {
            let line = format!("{kind}：最低點 {lowest:.2}、碰撞體底 {collider_bottom:.2}");
            if !wrong.contains(&line) {
                wrong.push(line);
            }
        }
    }
    wrong.sort();
    assert_eq!(wrong, Vec::<String>::new(), "物理地面的頂面在 {top}");
}

#[test]
fn npc_obstacle_rays_see_only_cars_and_people_in_the_built_world() {
    use crate::vehicle::{IgnoredByObstacleRays, OBSTACLE_RAY_GROUPS};
    use bevy_rapier3d::prelude::{CollisionGroups, KinematicCharacterController};
    // NPC 車的避障射線只該看到車和人：煞車狀態不會自己解除，打到路邊的東西就永遠停在那裡。
    // 用射線同一組群組、同一個排除條件判斷；沒設群組的碰撞體預設屬於所有群組。
    // 人都是角色控制器帶著走的。地面也沒設群組（屍體靠它擋住），但射線是水平的、打不到它
    let mut app = built_world();
    let layout = layout_of(&app);
    let world = app.world_mut();
    let ignored: std::collections::HashSet<Entity> = world
        .query_filtered::<Entity, IgnoredByObstacleRays>()
        .iter(world)
        .collect();
    let mut colliders = world.query_filtered::<(
        Entity,
        &GlobalTransform,
        Option<&CollisionGroups>,
        Has<Vehicle>,
        Has<KinematicCharacterController>,
        Has<StreetFurniture>,
        Option<&Name>,
    ), With<Collider>>();
    let ray = OBSTACLE_RAY_GROUPS;
    let mut grounds = 0;
    let mut wrong = Vec::new();
    for (entity, transform, groups, vehicle, person, furniture, name) in colliders.iter(world) {
        if ignored.contains(&entity) {
            continue;
        }
        let groups = groups.copied().unwrap_or_default();
        // rapier 的群組判斷：雙方的成員都要在對方的過濾裡
        let seen = ray.memberships.intersects(groups.filters)
            && groups.memberships.intersects(ray.filters);
        if !seen || vehicle || person {
            continue;
        }
        let pos = transform.translation();
        if pos.distance(layout.ground_center) < 1e-4 {
            grounds += 1;
            continue;
        }
        wrong.push(format!(
            "{} {name:?} 在 {pos:.1}",
            if furniture { "街道家具" } else { "" }
        ));
    }
    assert_eq!(grounds, 1, "地面");
    assert!(
        wrong.is_empty(),
        "NPC 車的避障射線看得到這些不是車也不是人的東西（{} 個）：{wrong:#?}",
        wrong.len()
    );
}
